"""Build a local resource-name index from the validated H&V domain AST."""
import argparse
import json
from pathlib import Path


def catalog(ast):
    if not ast['success'] or ast['diagnostics']:
        raise ValueError('Expected a successfully parsed rule corpus')
    result = {}
    for rule in ast['rules']:
        for node in rule['body']:
            if node.get('scope') != 'local' or node.get('kind') != 'resourceOperation':
                continue
            key = node['resourceId']
            origin = node['origin']
            if origin['calls']:
                origin = origin['calls'][0]['body']
            if key in result:
                if result[key]['name'].lower() != node['resource'].lower():
                    raise ValueError(f'Ambiguous resource name: {key}')
                continue
            result[key] = dict(name=node['resource'], rule=rule['name'],
                               file=Path(origin['file']).name, line=origin['line'])
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ast', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--rule-index', type=Path, help='Write rule locations and configured successors for the log analysis card')
    args = parser.parse_args()
    ast = json.loads(args.ast.read_text(encoding='utf-8'))
    result = catalog(ast)
    args.output.write_text(json.dumps(result, sort_keys=True, indent=2) + '\n', encoding='utf-8')
    if args.rule_index:
        index = {}
        for rule in ast['rules']:
            origin = rule['origin']
            if origin['calls']:
                origin = origin['calls'][0]['body']
            key = '0x' + rule['ruleIdHex'].upper()
            if key in index:
                raise ValueError(f'Ambiguous rule ID: {key}')
            edges = dict.fromkeys((node['command'], node['syntax']['arguments']['main'][1]['value'])
                                  for node in rule['body'] if node.get('kind') == 'edge'
                                  and len(node['syntax']['arguments']['main']) == 2)
            index[key] = dict(name=rule['name'], file=Path(origin['file']).name, line=origin['line'], edges=list(edges))
        lines = [f'  {json.dumps(key)}: {json.dumps(value, separators=(",", ":"))}' for key, value in sorted(index.items())]
        args.rule_index.write_bytes(('{\n' + ',\n'.join(lines) + '\n}\n').encode())

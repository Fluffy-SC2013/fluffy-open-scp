"""Reproduce H&V frontend artifacts and compare typed resource AST to AEB.

The known AEC/AEB version differences are reported, not silently patched.
"""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path

from argscript_syntax import scan
from hero_villain_expand import Expander
from hero_villain_field_compare import compare
from unit_rule_frontend import parse_expanded
from unit_rule_resource_bridge import decode
from unit_rule_domain import render
from unit_rule_domain_compare import compare_domain


def render_resource(node):
    value = node['quantity']
    if value['kind'] == 'integer':
        amount = str(value['value'])
    elif value['kind'] == 'binRead':
        amount = ('!' if value['remainingCapacity'] else '') + value['resource'] + '@' + value['scope']
    elif value['kind'] == 'externalVariable':
        amount = value['text']
    else:
        raise ValueError('unsupported_resource_ast')
    return ' '.join([node['scope'], node['resource'], node['verb'], amount])


def compare_typed(frontend, data):
    if frontend['diagnostics']:
        raise ValueError('cannot_audit_invalid_frontend')
    selected = [r for r in frontend['rules'] if r['kind'] == 'unitrule']
    decoded = decode(data, {int(r['ruleIdHex'], 16) for r in selected})
    records = {r['ruleId']: r for r in decoded['matches']}
    if len(records) != len(selected):
        raise ValueError('frontend_binary_identity_missing')
    results = []
    domain_results = []
    pool = data[decoded['poolOffset']:decoded['poolOffset'] + decoded['poolSize']]
    for rule in selected:
        if any(n['kind'] != 'resourceOperation' and 'domain' not in n for n in rule['body']):
            raise ValueError('typed_domain_node_missing:' + rule['name'])
        lines = [dict(text=render_resource(n) if n['kind'] == 'resourceOperation' else render(n))
                 for n in rule['body']]
        results.append(compare(dict(rule, lines=lines), records[int(rule['ruleIdHex'], 16)], data))
        domain_results.append(dict(rule=rule['name'], **compare_domain(rule, records[int(rule['ruleIdHex'], 16)], data, pool)))
    checks = [c for r in results for c in r['checks']]
    domain_checks = [c for r in domain_results for c in r['checks']]
    return dict(rules=len(selected), checks=len(checks), equal=sum(c['equal'] for c in checks),
                differences=[dict(rule=r['name'], field=c) for r in results for c in r['checks'] if not c['equal']],
                unsupportedRules=sum(bool(r['unsupported'] or r['transportUnsupported']) for r in results),
                binarySha256=decoded['sha256'],
                domainComparison=dict(checks=len(domain_checks), equal=sum(c['equal'] for c in domain_checks),
                    differences=[dict(rule=r['rule'], field=c) for r in domain_results for c in r['checks'] if not c['equal']],
                    skipped=[dict(rule=r['rule'], **s) for r in domain_results for s in r['skipped']]),
                limitations=['Resource, counts, edges and transport operations are reconstructed from typed AST',
                             'Control/schedule/event headers and creation actions have additional direct binary checks',
                             'Only supported fields compared; three GlobalRules are parsed but not binary-compared'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source-dir', type=Path, required=True)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    source_reports = []
    for path in sorted(args.source_dir.glob('HeroesAndVillains-Scripts_257365692_*.aec')):
        document = scan(path.read_text(encoding='utf-8-sig'), str(path))
        source_reports.append(dict(file=str(path), sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                                   lines=len(document['lines']), diagnostics=document['diagnostics']))
    if not source_reports:
        raise ValueError('source_corpus_absent')
    expander = Expander(args.source_dir)
    for root in ['8F06F716', 'F6ED959D']:
        expander.file(root)
    frontend = parse_expanded(expander.output)
    (args.out / 'expanded-ast.json').write_text(json.dumps(frontend, indent=2), encoding='utf-8')
    comparison = compare_typed(frontend, args.binary.read_bytes())
    report = dict(schema='openscp.unit-rule.frontend-audit/0', rawSources=source_reports,
                  expandedKinds=dict(Counter(r['kind'] for r in frontend['rules'])),
                  expandedDiagnostics=frontend['diagnostics'], binaryComparison=comparison,
                  retainedExternalVariables=frontend['unresolvedVariables'],
                  packageCompilationAllowed=False)
    (args.out / 'audit.json').write_text(json.dumps(report, indent=2), encoding='utf-8')
    print(json.dumps(dict(rawFiles=len(source_reports), rawDiagnostics=sum(len(r['diagnostics']) for r in source_reports),
                         expandedRules=len(frontend['rules']), expandedDiagnostics=len(frontend['diagnostics']),
                         binaryChecks=comparison['checks'], binaryEqual=comparison['equal'],
                         binaryDifferences=len(comparison['differences']),
                         domainChecks=comparison['domainComparison']['checks'],
                         domainEqual=comparison['domainComparison']['equal'],
                         domainSkipped=len(comparison['domainComparison']['skipped']))))


if __name__ == '__main__':
    main()

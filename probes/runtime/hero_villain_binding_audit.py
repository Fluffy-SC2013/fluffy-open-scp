"""Read-only link evidence from existing package_dump_all property dumps.

Explicit corpus only. Does not emulate package precedence or the full loader.
Bundle providers are a multimap by instance, unlike ordinary property TGIs.
"""
import argparse
import hashlib
import json
import re
from pathlib import Path


def read_dump(path):
    result = []
    raw = path.read_bytes()
    for block in re.split(r'(?=--- \[)', raw.decode('utf-8-sig')):
        match = re.search(r'type=0x(\w+) group=0x(\w+) instance=0x(\w+)', block)
        if not match or match[1] != '00B1B104':
            continue
        fields = dict(re.findall(r'^\s+0x(\w+) \w+ = (.*)$', block, re.M))
        result.append(dict(tgi=':'.join(match.groups()), group=match[2],
                           instance=match[3], fields=fields, dump=str(path)))
    return result


def keys(text):
    return re.findall(r'key\(T(\w+),G(\w+),I(\w+)\)', text)


def ancestry(index, group, instance):
    chain, seen = [], set()
    while True:
        tgi = f'00B1B104:{group}:{instance}'
        if tgi in seen:
            raise ValueError(f'parent cycle {tgi}')
        seen.add(tgi)
        row = index.get(tgi)
        if row is None:
            return dict(chain=chain, missing=tgi)
        chain.append(row)
        parent = keys(row['fields'].get('00B2CCCB', ''))
        if not parent:
            return dict(chain=chain, missing=None)
        _, parent_group, instance = parent[0]
        if parent_group != '00000000':
            group = parent_group


def audit(paths):
    rows = [row for path in paths for row in read_dump(path)]
    index = {row['tgi']: row for row in rows}
    providers = {}
    for row in rows:
        if row['group'].endswith('C700'):
            providers.setdefault(row['instance'], []).append(row)
    selected = ['639A8B27', 'CC2A40B4', 'CC2A40B5', 'CC2A40B6', '234B6693', '2EC2F2F2']
    references = []
    for row in rows:
        for field, text in row['fields'].items():
            if field not in ['0A0209A2', '0A0209A3', '0A0209A4', '0A0209A5', '0A0209B2']:
                continue
            for _, _, target in keys(text):
                if target in selected:
                    references.append(dict(tgi=row['tgi'], field=field, target=target))
    chains = {name: ancestry(index, group, instance) for name, group, instance in [
        ('heroHQ', '41EFC000', 'F9CF2544'),
        ('highTechTemplate', '48E0C000', 'A609EF17'),
        ('residentialTemplate', '48E0C000', '2C506C96'),
        ('heroCar', '41EFC600', 'D73BA0EC'),
        ('drVuCar', '41EFC600', '40E257E5'),
    ]}
    endpoints = [row for row in rows if row['group'] in ['41EFC500', '41F0C900']
                 and row['instance'] in ['DACC2A94', '3E0BB037', 'F4DF4A46', 'C7B1BFC6']]
    checks = {}
    for instance in ['639A8B27', 'CC2A40B4', 'CC2A40B5', 'CC2A40B6', '234B6693']:
        checks[f'two-provider-{instance}'] = {
            row['group'] for row in providers.get(instance, [])
        } == {'40E0C700', '41EFC700'}
    checks['hero-menu-unit'] = 'IF9CF2544)' in index['00B1B104:41F0C900:C7B1BFC6']['fields']['0975695F']
    checks['factory-sink-rule'] = 'I3FB7CBED)' in index['00B1B104:41EFC700:639A8B27']['fields']['0A2725CF']
    checks['medical-residential-rule'] = 'I913B5BE0)' in index['00B1B104:41EFC700:CC2A40B4']['fields']['0A2725CF']
    checks['medical-work-rule'] = 'I51AC1DFD)' in index['00B1B104:41EFC700:234B6693']['fields']['0A2725CF']
    checks['hero-return-sink'] = 'IF4DF4A46)' in index['00B1B104:41EFC700:2EC2F2F2']['fields']['0A2725CE']
    checks['hero-return-rule'] = 'I534D2AE1)' in index['00B1B104:41EFC700:2EC2F2F2']['fields']['0A2725CF']
    if not all(checks.values()):
        raise ValueError(f'link contract failed: {checks}')
    return dict(inputs=[dict(path=str(p), sha256=hashlib.sha256(p.read_bytes()).hexdigest()) for p in paths],
                bundleProviders={key: providers.get(key, []) for key in selected},
                references=references, ancestry=chains, endpoints=endpoints, checks=checks,
                limitations=['Explicit three-package dump corpus; not winning live load order',
                             'Parent chain fields retained; not complete Unit/bundle specialization',
                             'No runtime attachment, routing, event or delivery observation'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--dump', type=Path, action='append', required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    result = audit(args.dump)
    args.out.write_text(json.dumps(result, indent=2) + '\n', encoding='utf-8')
    print(json.dumps(dict(checks=len(result['checks']), passed=all(result['checks'].values()),
                          chainGaps={k: v['missing'] for k, v in result['ancestry'].items()})))

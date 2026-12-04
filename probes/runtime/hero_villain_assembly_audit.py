"""Explicit H&V+base corpus assembly evidence; no package/game mutations.

Parent/property provenance and all same-ID provider declarations are retained.
This records declarations and specialization dependencies, not final runtime bins.
"""
import argparse
import json
import re
import struct
from pathlib import Path
from hero_villain_binding_audit import read_dump, keys, ancestry


def audit(paths, binary):
    rows = [r for p in paths for r in read_dump(p)]
    index = {r['tgi']: r for r in rows}
    providers = {}
    player_columns = sorted({f'{int(n):08X}' for r in rows
                             if r['group'] in ['40800200', '40800201']
                             for n in re.findall(r'u:(\d+)', r['fields'].get('0C613085', ''))})
    entry_columns = ['08080D58', '08080D59', '08080D5A', '0A2725CF'] + [f'{x:08X}' for x in range(0x08327D48, 0x08327D5D)] + player_columns
    for r in rows:
        if r['group'] in ['40E0C700', '41EFC700']:
            providers.setdefault(r['instance'], []).append(r)

    def effective(row):
        a = ancestry(index, row['group'], row['instance'])
        if a['missing']:
            raise ValueError(a['missing'])
        f = {}
        for parent in reversed(a['chain']):
            f.update({k: dict(value=v.strip(), owner=parent['tgi']) for k, v in parent['fields'].items()})
        return a, f

    def ids(f, h):
        return [k[2] for k in keys(f.get(h, {}).get('value', ''))]

    selected = [('heroHQ', '41EFC000', 'F9CF2544'), ('heroGarage', '41EFC000', 'EEE2131C'),
                ('heroReticulator', '41EFC000', '72DEA62B'), ('villainHQ', '41EFC000', 'AFA6EB12'),
                ('villainGarage', '41EFC000', 'BB488695'), ('villainLab', '41EFC000', '8741CA5F'),
                ('factory', '40E0C000', '6B809EF1'), ('residence', '40E0C000', '10DAF7BF')]
    snapshots = {}
    for name, group, instance in selected:
        row = index[f'00B1B104:{group}:{instance}']
        chain, f = effective(row)
        excluded = ids(f, '0A0209B2')
        requests, records, missing = [], [row], []
        for h in ['0A0209A2', '0A0209A3', '0A0209A4', '0A0209A5']:
            for rid in ids(f, h):
                found = [] if rid in excluded else providers.get(rid, [])
                requests.append(dict(column=h, id=rid, excluded=rid in excluded,
                                     providers=[r['tgi'] for r in found], owner=f[h]['owner']))
                records.extend(found)
                if rid not in excluded and not found:
                    missing.append(rid)
        ingress, dependencies = [], []
        for record in records:
            _, rf = effective(record)
            fields = {h: v for h, v in rf.items() if h in entry_columns or h.startswith('08327D') or h in [
                '08080D58', '08080D59', '08080D5A', '07E0AD23', '07E0AD24', '08635E12',
                '0A2725CE', '0A2725CF', '0AF38802', '0A6FE749', '0A6FE74A', '0A6FE74B',
                '0A6FE74C', '0A6FE74D', '0A6FE74E']}
            dependencies.append(dict(provider=record['tgi'], fields=fields))
            for h in entry_columns:
                for rid in ids(rf, h):
                    ingress.append(dict(rule=rid, field=h, provider=record['tgi'], fieldOwner=rf[h]['owner']))
        snapshots[name] = dict(unit=row['tgi'], parentChain=[r['tgi'] for r in chain['chain']],
                               effectiveFields=f, excluded=excluded, bundleRequests=requests,
                               providerDependencies=dependencies, entryPoints=ingress, missingBundles=missing)

    data = binary.read_bytes()
    if data[:13] != struct.pack('>III', 5, 2, 14) + b'\0':
        raise ValueError('unsupported AEB')
    offset, graph = 17, {}
    for _ in range(struct.unpack_from('>I', data, 13)[0]):
        w = struct.unpack_from('>33I', data, offset)
        count = struct.unpack_from('>I', data, offset + 132)[0]
        graph[f'{w[0]:08X}'] = [f'{w[i]:08X}' for i in [19, 23] if w[i] not in [0, 0xffffffff]]
        offset += 144 + count * 12
    provider_ingress = []
    for r in rows:
        if r['group'] != '41EFC700':
            continue
        _, fields = effective(r)
        roots = {rid for h in entry_columns for rid in ids(fields, h)}
        provider_ingress.append(dict(provider=r['tgi'], roots=sorted(roots)))
    seen, todo = set(), [rid for p in provider_ingress for rid in p['roots']]
    while todo:
        rid = todo.pop()
        if rid in seen:
            continue
        seen.add(rid)
        todo.extend(graph.get(rid, []))
    return dict(snapshots=snapshots, registeredPlayerColumns=player_columns, hvProviderIngress=provider_ingress,
                hvUnitRuleCount=len(graph), reachableHVRuleCount=len(seen & graph.keys()),
                noProviderOrChainIngress=sorted(graph.keys() - seen),
                limitations=['Explicit base+HV+DLC0 corpus, not actual live add-on load order',
                             'All bin declarations/PropOverride dependencies retained; final specialized capacities not emulated',
                             'No-provider-ingress excludes Unit core, global rules, external events/handlers and direct player calls',
                             'Every static graph edge is a candidate; not proof of runtime reachability'])


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--dump', type=Path, action='append', required=True)
    p.add_argument('--binary', type=Path, required=True)
    p.add_argument('--out', type=Path, required=True)
    a = p.parse_args()
    r = audit(a.dump, a.binary)
    a.out.write_text(json.dumps(r, indent=2) + '\n', encoding='utf-8')
    print(json.dumps(dict(units=len(r['snapshots']), hvRules=r['hvUnitRuleCount'],
                          reached=r['reachableHVRuleCount'], noIngress=len(r['noProviderOrChainIngress']),
                          missing={k: v['missingBundles'] for k, v in r['snapshots'].items()})))

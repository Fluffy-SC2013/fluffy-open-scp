"""Offline DBPF inventory of GlassBox transport entries, sinks and unit-rule routes."""
import argparse
import csv
import hashlib
import json
import mmap
from collections import Counter, defaultdict
from pathlib import Path

from behavior_closure_slicer import (
    AEB_TYPE_ID, PROP_TYPE_ID, PROP_PARENT, PROP_SINK_IDS, PROP_SINK_RULES,
    PROP_SINK_KEY_RESOURCES, PROP_FIXED_BIN_IDS, PROP_FIXED_BIN_CAPS,
    PROP_FIXED_BIN_INITS, extract_dbpf_payload, iter_dbpf_entries, parse_aeb_5_2_14,
    parse_property_file, unwrap_id,
)
from garbage_network import columns, hx, ids, name_id

HANDLERS = {name_id(s): s for s in (
    'Direct Airplane Pipe Helicopter Signal Radial Venue PedestrianTraffic '
    'CarTraffic Boat LightRail HeavyRail DroneTraffic').split()}
SIM = {0xE0, 0xEF}
TEMPLATE = 0x48E0
KINDS = {0xC500, 0xC600, 0xC000, 0xC700, 0xC400, 0xC800}
GROUPS = {0x40800200, 0x40800201}


def label(key):
    return ':'.join(map(hx, key))


def packages(root):
    scripts = {}
    for p in (root / 'SimCityUserData/EcoGame').glob('*-Scripts_*.package'):
        prefix, version = p.stem.rsplit('-Scripts_', 1)
        if int(version) > scripts.get(prefix, (-1,))[0]:
            scripts[prefix] = int(version), p
    if 'SimCity' not in scripts:
        raise ValueError('base scripts missing')
    return [p for _, p in sorted(scripts.values())] + sorted((root / 'SimCityData').glob('SimCity*.package'))


class Mapped:
    # Reuse the index reader without allocating entire audio/graphics packages.
    def __init__(self, data):
        self.data = data

    def read_bytes(self):
        return self.data


def scan(root):
    records, libraries, manifest, skipped = defaultdict(list), [], [], []
    for p in packages(root):
        counts = Counter()
        with p.open('rb') as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as data:
            if data[:4] != b'DBPF':
                raise ValueError(p.name)
            for t, g, i, *entry in iter_dbpf_entries(Mapped(data)):
                counts['index'] += 1
                kind = g & 0xffff
                if t != AEB_TYPE_ID and (t != PROP_TYPE_ID or (kind not in KINDS and g not in GROUPS)):
                    continue
                if t == PROP_TYPE_ID and kind in (0xC000, 0xC700) and (g >> 16 & 255) not in SIM:
                    continue
                raw = extract_dbpf_payload(*entry)
                digest = hashlib.sha256(raw).hexdigest()
                key = g, i
                if t == AEB_TYPE_ID:
                    rules = parse_aeb_5_2_14(raw)
                    if rules is None or len(rules) != int.from_bytes(raw[13:17], 'big'):
                        raise ValueError(f'unhandled or duplicate rules in {p.name} {label(key)}')
                    libraries.append((p.name, label(key), digest, rules))
                    counts['rules'] += len(rules)
                    continue
                counts[hx(g)] += 1
                props = parse_property_file(raw)
                expected = int.from_bytes(raw[:4], 'big')
                if len(props) != expected:
                    skipped.append([p.name, label(key), len(props), expected])
                records[key].append((p.name, digest, props))
        manifest.append(dict(file=p.name, counts=counts))
    return records, libraries, manifest, skipped


def lineage(records, key):
    seen, chain, result = set(), [], {}
    while key in records:
        if key in seen:
            raise ValueError(f'cyclic parent {label(key)}')
        seen.add(key)
        chain.append(key)
        b = records[key][-1][2]
        if PROP_PARENT not in b:
            key = None
            break
        _, t, g, i = b[PROP_PARENT][2]
        if t not in (0, PROP_TYPE_ID):
            raise ValueError(f'foreign parent type {hx(t)}')
        key = (g or key[0], i)
    for k in reversed(chain):
        result.update(records[k][-1][2])
    return result, list(map(label, chain)), label(key) if key else None


def stages(ops):
    # GB/GetNextDestinations.c treats +4/+8 as time bounds for a stage change.
    result = []
    for op in ops:
        sid, lo, hi = op['sink'], op['life'], op['speed']
        if not result or lo >= 0:
            result.append(dict(bounds=[lo, hi], targets=[]))
        result[-1]['targets'].append({0: 'destroy', 1: 'revert', 2: 'repeat'}.get(sid, hx(sid)))
    return result


def scalar(bag, k):
    if k not in bag:
        return None
    v = bag[k][2]
    return hx(unwrap_id(v)) if isinstance(v, tuple) else v


def route_summary(actions, carriers, sinks):
    stats = Counter()
    for v in actions.values():
        if not v['stages']:
            continue
        carrier = carriers.get(v['transport'], {})
        default = carrier.get('handler')
        explicit = v['handler'] if v['handler'] != '00000000' else None
        handler = explicit or default
        v['handlerCandidate'] = handler
        v['overridesDefault'] = bool(default and explicit and default != explicit)
        v['reviewTargets'] = sorted({t for stage in v['stages'] for t in stage['targets']
                                     if len(t) == 8 and (t not in sinks or
                                         handler and handler not in sinks[t]['handlers'])})
        stats['routes'] += 1
        stats['send' if 'creates_transport' in v['tags'] else 'redirect'] += 1
        stats['multiStage'] += len(v['stages']) > 1
        stats['overridesDefault'] += v['overridesDefault']
        stats['review'] += bool(v['reviewTargets'])
        stats['noLocalTransport'] += not carrier
        stats['noLocalHandler'] += handler is None
    return stats


def census(root):
    records, libs, manifest, skipped = scan(root)
    carriers, sinks, templates, mirrors, bindings = {}, {}, {}, {}, defaultdict(list)
    registry, filters, non_sim = {}, defaultdict(list), {}
    for key in sorted(records):
        g, i = key
        if g & 0xffff == 0xC400 and (g >> 16 & 255) in SIM:
            for fid in ids(lineage(records, key)[0], 0x0D6498E8):
                filters[hx(fid)].append(label(key))
        if g not in GROUPS and g & 0xffff != 0xC800:
            continue
        b = lineage(records, key)[0]
        groups = {hx(p): [hx(x[2]) for x in b.get(p, (None, None, []))[2]]
                  for p in (0x0A30A558, 0x0A30A557, 0x09138114)}
        if any(groups.values()):
            registry[label(key)] = groups
            if g not in GROUPS:
                non_sim[i] = groups
    pairs = {}
    for key, groups in registry.items():
        if int(key[:8], 16) in GROUPS:
            for p, values in groups.items():
                others = non_sim.get(int(key[-8:], 16), {}).get(p, [])
                for j, group in enumerate(values):
                    pairs[group] = others[j] if j < len(others) else None
    for key in sorted(records):
        g, i = key
        kind = g & 0xffff
        if g in GROUPS or kind in (0xC800, 0xC400):
            continue
        b, chain, missing = lineage(records, key)
        if kind in (0xC000, 0xC700):
            rules, keys = ids(b, PROP_SINK_RULES), ids(b, PROP_SINK_KEY_RESOURCES)
            for j, sid in enumerate(ids(b, PROP_SINK_IDS)):
                bindings[hx(sid)].append(dict(owner=label(key), row=j,
                    rule=hx(rules[j]) if j < len(rules) else None, key=hx(keys[j]) if j < len(keys) else None))
            continue
        meta = dict(id=hx(i), key=label(key), chain=chain, missing=missing,
                    sources=[dict(file=p, sha256=d) for p, d, _ in records[key]], columns=columns(b))
        if (g >> 16 & 255) not in SIM:
            meta['filter'] = scalar(b, 0x0EB22775)
            mirrors[label(key)] = meta
        elif g >> 16 == TEMPLATE:
            templates[label(key)] = meta
        elif hx(g) not in pairs:
            raise ValueError(f'undeclared simulation group {hx(g)}')
        elif kind == 0xC600:
            if hx(i) in carriers:
                raise ValueError('duplicate transport instance')
            handler = scalar(b, 0x0A31A734)
            meta.update(handler=handler, name=HANDLERS.get(int(handler or '0', 16), handler or 'unspecified'),
                        aliases=list(map(hx, ids(b, 0x0E61772E))),
                        speed=scalar(b, 0x0A2F86E4), variation=scalar(b, 0x0A2F86E5),
                        auto=scalar(b, 0x0ADDB13F), bins=list(map(hx, ids(b, PROP_FIXED_BIN_IDS))),
                        caps=ids(b, PROP_FIXED_BIN_CAPS), initial=ids(b, PROP_FIXED_BIN_INITS))
            carriers[hx(i)] = meta
        else:
            if hx(i) in sinks:
                raise ValueError('duplicate sink instance')
            meta.update(handlers=list(map(hx, ids(b, 0x0C7CB094))), keyResource=scalar(b, 0x0A810F28),
                        invert=scalar(b, 0x0B555629), connected=scalar(b, 0x0DA7921B),
                        modifier=scalar(b, 0x0E7A94FF))
            sinks[hx(i)] = meta

    explicit, targets = defaultdict(list), defaultdict(list)
    actions, all_ids = {}, set()
    for file, lib, _, rules in libs:
        for rid, r in rules.items():
            all_ids.add(hx(rid))
            tid, hid = r['transportId'], r['handlerId']
            ops = r['transportOps']
            if not (tid or hid or ops or r['ruleFlags'] & 0x3800000):
                continue
            key = file + '/' + lib + '/' + hx(rid)
            if tid:
                explicit[hx(tid)].append(key)
            for sid in sorted({op['sink'] for op in ops if op['sink'] > 2}):
                targets[hx(sid)].append(key)
            actions[key] = dict(transport=hx(tid), handler=hx(hid), tags=r['ruleFlagTags'],
                                stages=stages(ops), next=[hx(r['successRuleId']), hx(r['failRuleId'])],
                                carrierOps=r['resOpsByScope'][1] if r['ruleFlags'] & 0x2000000 else [],
                                fromBin=r['fromBinOps'])
    for rows, index in ((carriers, explicit), (sinks, targets)):
        for i, v in rows.items():
            ns = v['columns'].get('08E17ED7')
            mirror = ns[9:] if ns else (pairs[v['key'][:8]] or '') + ':' + i
            v['mirror'] = mirror if mirror in mirrors else None
            v['references'] = index.get(i, [])
    for v in carriers.values():
        v['aliasReferences'] = {a: explicit.get(a, []) for a in v['aliases']}
        v['filter'] = mirrors.get(v['mirror'], {}).get('filter') if v['mirror'] else v['columns'].get('0EB22775')
    for i, v in sinks.items():
        v['bindings'] = bindings.get(i, [])
    return dict(packages=manifest, registry=registry, pairs=pairs, pathFilters=filters,
                routeSummary=route_summary(actions, carriers, sinks),
                libraries=[dict(file=p, key=k, sha256=d, count=len(r)) for p,k,d,r in libs],
                partial=skipped, carriers=carriers, templates=templates, mirrors=mirrors,
                sinks=sinks, actions=actions, unmatchedTransports=sorted(explicit.keys()-carriers.keys()),
                unmatchedTargets=sorted(targets.keys()-sinks.keys()), unmatchedBindings=sorted(bindings.keys()-sinks.keys()),
                unmatchedReceivers=sorted({x['rule'] for rows in bindings.values() for x in rows
                                           if x['rule'] and int(x['rule'], 16)} - all_ids),
                handlers=Counter(v['name'] for v in carriers.values()))


def write(report, out):
    out.mkdir(parents=True, exist_ok=True)
    names = json.loads((Path(__file__).resolve().parents[2] /
                        'src-tauri/resources/sc5/behavior-bin-catalog.json').read_text(encoding='utf-8'))['names']
    def resource(i):
        return names.get(str(int(i, 16)), i) if i else ''

    with (out / 'routes.csv').open('w', newline='', encoding='utf-8-sig') as f:
        writer = csv.writer(f)
        writer.writerow(['source', 'transport', 'explicitHandler', 'handlerCandidate', 'overridesDefault',
                         'mode', 'stages', 'reviewTargets'])
        for key, v in report['actions'].items():
            if v['stages']:
                handler = v['handlerCandidate']
                writer.writerow([key, v['transport'], v['handler'],
                                 HANDLERS.get(int(handler or '0', 16), handler), v['overridesDefault'],
                                 'send' if 'creates_transport' in v['tags'] else 'redirect',
                                 json.dumps(v['stages']), ' '.join(v['reviewTargets'])])
    (out / 'agents.json').write_text(json.dumps(report, indent=2, allow_nan=False), encoding='utf-8')
    for index in ('carriers', 'sinks'):
        with (out / (index + '.csv')).open('w', newline='', encoding='utf-8-sig') as f:
            writer = csv.writer(f)
            fields = (['name', 'handler', 'speed', 'variation', 'auto', 'aliases', 'bins', 'caps', 'initial']
                      if index == 'carriers' else ['handlers', 'keyResource', 'invert', 'connected', 'modifier'])
            writer.writerow(['key', 'resourceLabels', *fields, 'mirror', 'filter', 'chain', 'missing', 'references', 'bindings'])
            for v in report[index].values():
                mirror = report['mirrors'].get(v['mirror'], {})
                labels = ' | '.join(map(resource, v['bins'])) if index == 'carriers' else resource(v['keyResource'])
                writer.writerow([v['key'], labels, *[v[k] for k in fields], v['mirror'], mirror.get('filter'),
                                 ' > '.join(v['chain']), v['missing'], len(v['references']), len(v.get('bindings', []))])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--game-root', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    result = census(args.game_root)
    print({k: len(v) for k,v in result.items()}, result['handlers'])
    write(result, args.out)

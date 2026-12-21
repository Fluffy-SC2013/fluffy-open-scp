"""Offline, evidence-indexed comparison of four base game service networks."""
import argparse
import json
from collections import defaultdict, deque
from itertools import combinations
from pathlib import Path

from garbage_network import (
    BUNDLE, PROP_FIXED_BIN_IDS, PROP_TYPE_ID, SINK, TRANSPORT, UNIT,
    RetailBehaviorStore, active, collect_bag_roots, columns, definitions, hx,
    ids, name_id, trace, unwrap_id,
)

# A selector limits mixed bundles to the intended receiver. Empty means all
# roots recognised by collect_bag_roots, not every possible event in the game.
SYSTEMS = {
    'garbage': {0xD7C62954: [0xB53B3AB6], 0x863E2B94: [], 0xC2A99083: [],
                0x58A15110: [], 0x62E0088E: []},
    'recycling': {0xD7C62954: [0x82BB53DF], 0x749E9E45: [], 0xA0067CB2: [],
                  0xF87EE41B: [], 0x03D24B4B: [], 0xCE155C7A: []},
    'fire': {0x0D19711A: [], 0x8B7B1FC8: []},
    'freight': {0x52A37D88: [], 0x94480760: [], 0xBE47F5A2: [],
                0xD69DE372: [], 0xD69DE371: [], 0xD69DE370: [], 0x167E0AA3: [],
                0x22FDC806: [0xB551E034]},
}
PRODUCTION = {0x0059FA5C: [0xCE61EFBE], 0x268C8712: [0xBAFAA264], 0x54AB8B16: [0x9204F9AC]}
SYMBOLS = """GarbageProducer GarbageTruckGarage RecyclablesProducer RecyclingCenter
RecyclingTruckGarage RecyclingTruckTransport RecyclingTruckReturn Flammable FireAlarm
Firefighter FireTruckT1 FreightProducer FreightConsumer FreightTruck Freight
Garbage Recyclables ProfitToken HappinessFromShipments""".split()


def operations(r):
    """Observable constructs. These categories overlap, and are not opcodes."""
    tags = set(r['ruleFlagTags'])
    local, nearby, maps, glob = r['resOpsByScope']
    ops = local + nearby + maps + glob
    flags = r['flagsPayload'] or {}
    yes, no = r['successRuleId'], r['failRuleId']
    return {
        'guardEqual': any(op['input'] == op['output'] > 0 for op in ops),
        'consume': any(op['input'] > 0 and op['output'] == 0 for op in ops),
        'produce': any(op['output'] > 0 and op['input'] == 0 for op in ops),
        'readAmount': any(not op['readRemainingCapacity'] for op in r['fromBinOps']),
        'readSpace': any(op['readRemainingCapacity'] for op in r['fromBinOps']),
        'propertyParameter': bool(r['propOps']),
        'flagGuard': bool(flags.get('unitMask') or flags.get('globalMask')),
        'flagChange': any(flags.get(k) for k in ('unitSet', 'unitClear', 'globalSet', 'globalClear')),
        'branch': yes != no,
        'continue': yes == no != 0,
        'boundedApply': r['maxScale'] > 1,
        'carrierAccess': bool(nearby) and 'nearby_scope_uses_active_carrier' in tags,
        'connectedAccess': bool(nearby) and 'nearby_scope_uses_connected_units' in tags,
        'globalAccess': bool(glob) and 'global_scope_uses_module_parent' not in tags,
        'mapAccess': bool(maps),
        'createTransport': 'creates_transport' in tags,
        'requireCarrier': 'requires_active_carrier' in tags,
        'route': any(op['sink'] > 1 for op in r['transportOps']),
    }


def shape(r):
    """Resource-renaming invariant for ordered raw bin operations only."""
    labels = {}
    return tuple((scope, labels.setdefault(op['resource'], len(labels)), op['input'], op['output'])
                 for scope, ops in enumerate(r['resOpsByScope']) for op in ops)


def select(store, bundles):
    roots = []
    for i, keep in bundles.items():
        bag = store.effective_props((PROP_TYPE_ID, BUNDLE, i))
        rows = [x for x in collect_bag_roots(hx(i), bag) if not keep or x['ruleId'] in keep]
        if not rows or set(keep) - {x['ruleId'] for x in rows}:
            raise ValueError(f'missing selected roots in {hx(i)}')
        roots.extend(rows)
    reached = trace(store.rules, (x['ruleId'] for x in roots))
    missing = reached - store.rules.keys()
    if missing:
        raise ValueError(f'unresolved successors: {sorted(map(hx, missing))}')
    return roots, reached


# Each row identifies two separate control paths joined by one declared sink.
# Start at the transport provider when the send rule has no transport of its own.
EXAMPLES = {
    'garbage.pickup': 'D20AD617 116BBC8A D7C62954 D7C62954 C1F4C627',
    'garbage.unload': '71360149 71360149 C2A99083 C2A99083 9F4AE490',
    'recycling.pickup': '6930077D 57CEABFB A05DF7A4 D7C62954 0A3E269A',
    'recycling.unload': '51738891 51738891 CCE738E0 A0067CB2 A8211C6D',
    'fire.alarm': '957092E2 957092E2 6D1A2BC0 8B7B1FC8 8629BDEE',
    'fire.dispatch': '8629BDEE B7264056 230C0067 0D19711A 65165D67',
    'freight.deliver': '12AB4615 E5A9C2E4 91400DC1 94480760 CC81DEE2',
    'freight.return': '2ABA1F63 2ABA1F63 0F891A43 D69DE372 2CBB40ED',
}


def path(rules, start, end):
    pending = deque([[start]])
    seen = set()
    while pending:
        chain = pending.popleft()
        i = chain[-1]
        if i == end:
            return chain
        if i not in seen:
            seen.add(i)
            pending.extend(chain + [j] for j in rules[i]['next'] if j != '00000000')
    raise ValueError(f'no continuation {start} -> {end}')


def binding(report, example):
    provider, send, target, bundle, effect = example.split()
    rules = report['rules']
    sink = report['sinks'][target]
    if target not in rules[send]['targets']:
        raise ValueError(f'{send}: target not declared')
    incoming, = [rid for b, rid in sink['receivers'] if b == bundle]
    tid = rules[provider]['transport']
    vehicle = report['transports'][tid]
    handler = rules[send]['handler']
    if handler == '00000000':
        handler = vehicle['handler']
    if handler not in {key.split(':')[-1] for key in sink['columns']['0C7CB094']}:
        raise ValueError(f'{target}: incompatible handler')
    outbound = path(rules, provider, send)
    inbound = path(rules, incoming, effect)
    for i in [send, effect]:
        r = rules[i]['rawRule']
        if 'nearby_scope_uses_active_carrier' in r['ruleFlagTags']:
            needs = {hx(op['resource']) for op in r['resOpsByScope'][1]}
            needs.update(hx(op['sourceResource']) for op in r['fromBinOps'] if op['sourceScope'] == 1)
            if needs - set(vehicle['bins']):
                raise ValueError(f'{i}: missing carrier bins')
    return dict(outbound=outbound, transportCandidate=tid, handler=handler,
                sink=target, receiverBundle=bundle, inbound=inbound)


def compare(store):
    slices = {name: select(store, bundles) for name, bundles in SYSTEMS.items()}
    slices['sharedProduction'] = select(store, PRODUCTION)
    all_rules = set.union(*(rules for _, rules in slices.values()))
    sources, schedules, _ = definitions(store, all_rules, set())
    index = {}
    receivers, hosts = defaultdict(list), defaultdict(list)
    components = set(PRODUCTION).union(*SYSTEMS.values())
    for key in sorted(store.records):
        if key[1] == UNIT:
            for i in active(store.effective_props(key)) & components:
                hosts[hx(i)].append(hx(key[2]))
        elif key[1] == BUNDLE:
            for root in collect_bag_roots(hx(key[2]), store.effective_props(key)):
                if 'sinkId' in root:
                    receivers[root['sinkId']].append([hx(key[2]), hx(root['ruleId'])])

    for name, (roots, reached) in slices.items():
        evidence = defaultdict(list)
        for root in roots:
            if root['kind'] in ('periodic', 'sink_receiver') or root['kind'].startswith('lifecycle'):
                evidence[root['kind'].split('_')[0]].append([root['bag'], hx(root['ruleId'])])
        for rid in sorted(reached):
            for kind, present in operations(store.rules[rid][1]).items():
                if present:
                    evidence[kind].append(hx(rid))
        index[name] = dict(roots=roots, reached=sorted(map(hx, reached)), evidence=evidence)

    def groups(reached):
        result = defaultdict(list)
        for rid in sorted(reached):
            signature = shape(store.rules[rid][1])
            if len(signature) >= 3:
                result[signature].append(hx(rid))
        return result

    pairs = {}
    for a, b in combinations(SYSTEMS, 2):
        left, right = slices[a][1], slices[b][1]
        la, rb = groups(left - right), groups(right - left)
        pairs[a + '/' + b] = dict(sameIds=sorted(map(hx, left & right)),
            sameBinShapes=[dict(shape=k, left=la[k], right=rb[k]) for k in sorted(la.keys() & rb.keys())])

    rules, targets, vehicles = {}, set(), set()
    for rid in sorted(all_rules):
        owner, r = store.rules[rid]
        targets.update(op['sink'] for op in r['transportOps'] if op['sink'] > 1)
        if r['transportId']:
            vehicles.add(r['transportId'])
        rules[hx(rid)] = dict(owner=owner, schedule=schedules.get(rid),
                              next=[hx(r['successRuleId']), hx(r['failRuleId'])],
                              transport=hx(r['transportId']), handler=hx(r['handlerId']),
                              targets=[hx(op['sink']) for op in r['transportOps']], rawRule=r)
    targets.update(x['sinkId'] for roots, _ in slices.values() for x in roots if 'sinkId' in x)

    def props(group, i):
        return store.effective_props((PROP_TYPE_ID, group, i))

    def vehicle(i):
        b = props(TRANSPORT, i)
        return dict(bins=list(map(hx, ids(b, PROP_FIXED_BIN_IDS))),
                    handler=hx(unwrap_id(b[0x0A31A734][2])) if 0x0A31A734 in b else None,
                    columns=columns(b))

    result = dict(sources=sources, systems=index, pairs=pairs, rules=rules, hosts=hosts,
                symbols={n: dict(id=hx(name_id(n)), groups=sorted(
                    {hx(k[1]) for _, k, _ in store.by_instance.get(name_id(n), [])})) for n in SYMBOLS},
                bundles={hx(i): columns(props(BUNDLE, i)) for i in sorted(components)},
                transports={hx(i): vehicle(i) for i in sorted(vehicles)},
                sinks={hx(i): dict(receivers=receivers[i], columns=columns(props(SINK, i)))
                       for i in sorted(targets)})
    result['examples'] = {name: binding(result, row) for name, row in EXAMPLES.items()}
    result['common'] = sorted(set.intersection(*(set(index[k]['evidence']) for k in SYSTEMS)))
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--game-root', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    report = compare(RetailBehaviorStore(args.game_root))
    args.out.write_text(json.dumps(report, indent=2, allow_nan=False), encoding='utf-8')
    print({k: len(v['reached']) for k, v in report['systems'].items()})

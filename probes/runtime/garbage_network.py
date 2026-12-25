"""Offline typed dependency slice for the retail garbage system. Run as a script."""
import argparse
import json
from collections import defaultdict
from pathlib import Path

from behavior_closure_slicer import (
    AEB_TYPE_ID, PROP_TYPE_ID, PROP_BUNDLES, PROP_EXCLUDED_BUNDLES,
    PROP_FIXED_BIN_IDS, PROP_SINK_IDS, PROP_SINK_RULES, SCOPE_NAMES,
    RetailBehaviorStore, collect_bag_roots, extract_dbpf_payload, iter_dbpf_entries,
    unwrap_id,
)
from school_rule_schedule import sim_info
from resolve_ids import resolve

UNIT, RESOURCE, SINK, TRANSPORT, BUNDLE = (
    0x40E0C000, 0x40E0C100, 0x40E0C500, 0x40E0C600, 0x40E0C700)
NAMES = """
GarbageProducer GarbageConsumer GarbageProducer_R GarbageProducer_C GarbageProducer_I
GarbageTruckGarage GarbageDump GarbageIncinerator GarbageGlobals GarbageTruckTransport
GarbageTruckTransportR1 Garbage GarbageTruck GarbageInTruck GarbageInDump GarbagePickedUpToday
GarbagePickUpNeeded GarbageToBurn TotalGarbageToCreate SadnessFromGarbage RecyclingTruckGarage
""".split()
# These are observed bundle IDs, not claims about the original source spelling.
ROLES = dict(producer=0xD7C62954, residential=0x0059FA5C, commercial=0x268C8712,
             industrial=0x54AB8B16, garage=0x863E2B94, unload=0xC2A99083,
             dump=0x58A15110, burn=0x62E0088E, globals=0x903FFD26)


def hx(value):
    return f'{value:08X}'


def name_id(name):
    value = 2166136261
    for byte in name.lower().encode('ascii'):
        value = ((value * 16777619) & 0xffffffff) ^ byte
    return value


def ids(bag, field):
    return [unwrap_id(x) for x in bag.get(field, (None, None, []))[2]]


def active(bag):
    return {i for field in PROP_BUNDLES for i in ids(bag, field)} - set(ids(bag, PROP_EXCLUDED_BUNDLES))


def refs(rule):
    for scope, ops in zip(SCOPE_NAMES, rule['resOpsByScope']):
        for op in ops:
            yield scope, op['resource']
    for op in rule['fromBinOps']:
        yield 'fromBin', op['sourceResource']
    if rule['dynamicScaleSource']:
        yield 'scale', rule['dynamicScaleSource']


def trace(rules, seeds):
    pending = list(seeds)
    seen = set()
    while pending:
        rid = pending.pop()
        if not rid or rid in seen:
            continue
        seen.add(rid)
        if rid in rules:
            rule = rules[rid][1]
            pending.extend([rule['successRuleId'], rule['failRuleId']])
    return seen


def rewrite_plan(rules, private):
    """Least fixed point for an explicit rename set and unchanged control flow."""
    direct = {}
    for i, r in rules.items():
        hits = {'resource:' + v for scope, v in r['accesses']
                if scope != 'map' and v in private['resource']}
        hits.update('sink:' + v for v in r['targets'] if v in private['sink'])
        if r['transport'] in private['transport']:
            hits.add('transport:' + r['transport'])
        if hits:
            direct[i] = sorted(hits)
    affected = set(direct)
    while True:
        more = {i for i, r in rules.items() if affected.intersection(r['next'])} - affected
        if not more:
            break
        affected.update(more)
    return dict(private=private, direct=direct, relink=sorted(affected - direct.keys()),
                review=sorted(rules.keys() - affected))


def check_links(report):
    errors = []
    for i, r in report['rules'].items():
        for target in r['next']:
            if target != '00000000' and target not in report['rules']:
                errors.append(f'{i}: missing successor {target}')
        for target in r['targets']:
            if target == '00000000':
                continue
            if not report['sinks'].get(target, {}).get('sim') or not report['receivers'].get(target):
                errors.append(f'{i}: missing sink or receiver {target}')
        if r['transport'] != '00000000' and not report['transports'].get(r['transport'], {}).get('sim'):
            errors.append(f'{i}: missing transport {r["transport"]}')
    return errors


def check_carrier(report, transport, receiver):
    """Validate one explicit cargo binding; don't infer the carrier from rule order."""
    bins = report['transports'][transport]['sim']['07E0AD23']
    available = {key.split(':')[-1] for key in bins}
    r = report['rules'][receiver]
    if 'nearby_scope_uses_active_carrier' not in r['decoded']['ruleFlagTags']:
        return ['wrong nearby scope']
    needed = {v for scope, v in r['accesses'] if scope == 'nearby'}
    needed.update(hx(op['sourceResource']) for op in r['decoded']['fromBinOps']
                  if op['sourceScope'] == 1)
    return sorted(needed - available)


def columns(bag):
    def readable(x):
        if isinstance(x, tuple) and x[0] == 'Key':
            return ':'.join(map(hx, x[1:]))
        if isinstance(x, list):
            return list(map(readable, x))
        return x
    return {hx(k): readable(v[2]) for k, v in bag.items()}


def definitions(store, selected, global_ids):
    # Match the base scripts revision chosen by RetailBehaviorStore.
    path = max((store.game_root / 'SimCityUserData/EcoGame').glob('SimCity-Scripts_*.package'),
               key=lambda p: int(p.stem.split('_')[-1]))
    sources, schedule, globals_found = [], {}, {}
    for t, g, i, *entry in iter_dbpf_entries(path):
        if t != AEB_TYPE_ID:
            continue
        data = extract_dbpf_payload(*entry)
        result = resolve(data, selected | global_ids)
        pool = data[result['poolOffset']:][:result['poolSize']]
        sources.append(dict(package=path.name, group=hx(g), instance=hx(i),
                            sha256=result['sha256'], count=result['unitCount']))
        for match in result['matches']:
            rid = match['ruleId']
            if match['scope'] == 'global':
                if rid in global_ids:
                    d = match['definition']
                    globals_found[hx(rid)] = dict(**d, schedule=sim_info(pool, d['simInfoOffset']))
            elif rid in selected and store.rules[rid][0] == 'SimCity':
                phase = store.rules[rid][1]['phase']
                if phase != 0xffffffff:
                    schedule[rid] = sim_info(pool, phase)
    return sources, schedule, globals_found


def audit(store):
    def bag(group, i):
        return store.effective_props((PROP_TYPE_ID, group, i))

    hosts = defaultdict(list)
    receivers = defaultdict(list)
    for key in sorted(store.records):
        _, group, i = key
        if group == UNIT:
            for bundle in active(bag(group, i)):
                hosts[bundle].append(hx(i))
        elif group == BUNDLE:
            b = bag(group, i)
            for sid, rid in zip(ids(b, PROP_SINK_IDS), ids(b, PROP_SINK_RULES)):
                receivers[sid].append([hx(i), hx(rid)])

    selected, sinks, transports, resources = set(), set(), set(), set()
    modules = {}
    for role, i in ROLES.items():
        b = bag(BUNDLE, i)
        if not b or len(ids(b, PROP_SINK_IDS)) != len(ids(b, PROP_SINK_RULES)):
            raise ValueError(f'missing bundle or mismatched sink rows: {role}')
        roots = collect_bag_roots(role, b)
        # Preserve additional rule-valued columns without guessing event names.
        for field in (0x0C614161, 0x0E742BBD):
            roots.extend(dict(kind=hx(field), ruleId=r) for r in ids(b, field))
        reached = trace(store.rules, [r['ruleId'] for r in roots])
        selected.update(reached)
        sinks.update(ids(b, PROP_SINK_IDS))
        resources.update(ids(b, PROP_FIXED_BIN_IDS))
        modules[role] = dict(id=hx(i), hosts=hosts[i], columns=columns(b),
                             roots=roots, reached=sorted(map(hx, reached)))

    global_bag = bag(BUNDLE, ROLES['globals'])
    global_ids = set(ids(global_bag, 0x0A989AFA))
    global_bins = set(ids(global_bag, 0x0A8DF590))
    missing = selected - store.rules.keys()
    selected -= missing
    sources, schedule, globals_found = definitions(store, selected, global_ids)
    rules = {}
    for i in sorted(selected):
        owner, r = store.rules[i]
        sinks.update(op['sink'] for op in r['transportOps'] if op['sink'])
        if r['transportId']:
            transports.add(r['transportId'])
        resources.update(v for _, v in refs(r))
        rules[hx(i)] = dict(owner=owner, schedule=schedule.get(i),
                            next=[hx(r['successRuleId']), hx(r['failRuleId'])],
                            targets=[hx(op['sink']) for op in r['transportOps']],
                            transport=hx(r['transportId']), handler=hx(r['handlerId']),
                            accesses=[[a, hx(v)] for a, v in refs(r)], decoded=r)
    for i in transports:
        resources.update(ids(bag(TRANSPORT, i), PROP_FIXED_BIN_IDS))

    # Reverse search outside the continuation slice. Shared resources are not ownership.
    watch = global_bins | {name_id(n) for n in NAMES} | {0xDBF36F25, 0x41FA6F69, 0x2F207D6B}
    external = defaultdict(list)
    for i, (_, r) in sorted(store.rules.items()):
        if i not in selected:
            for v in sorted({v for _, v in refs(r)} & watch):
                external[hx(v)].append(hx(i))

    def entries(group, keys):
        return {hx(i): dict(sim=columns(bag(group, i)), nonSim=columns(bag(group+0x10000, i)))
                for i in sorted(keys)}

    result = dict(sources=sources, symbols={n: dict(id=hx(name_id(n)), groups=sorted(
        {hx(k[1]) for _, k, _ in store.by_instance.get(name_id(n), [])})) for n in NAMES},
        modules=modules, rules=rules, missingRules=sorted(map(hx, missing)),
        globalRules=globals_found, missingGlobals=sorted(map(hx, global_ids - {int(k, 16) for k in globals_found})),
        sinks=entries(SINK, sinks), receivers={hx(i): receivers[i] for i in sorted(sinks)},
        transports=entries(TRANSPORT, transports), resources=entries(RESOURCE, resources | global_bins),
        externalRuleRefs=external)
    result['linkErrors'] = check_links(result)
    result['carrierChecks'] = {i: check_carrier(result, '615B06D6', i)
                               for i in ('C1F4C627', '9F4AE490', '254127F6')}
    result['boundarySinks'] = {hx(i): receivers[i] for i in sorted(sinks)
                               if any(r not in rules for _, r in receivers[i])}
    # Lower bound only. No assumption that shared flags or unclassified IDs are safe.
    result['plan'] = rewrite_plan(rules, dict(
        resource='7CB23A4E EEE64A65 54CA89F0 2F207D6B F66950A5 35B2D890 6A3BEFD7 6A026388 DBF36F25 7751DB6D 77EF701C 4288C992 7C30B309'.split(),
        sink='D7C62954 E1A138AB E1A138BA E1A138B0 863E2B94 C2A99083 1DF67A75 747E1329'.split(),
        transport=['615B06D6', 'CF434881']))
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--game-root', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    report = audit(RetailBehaviorStore(args.game_root))
    args.out.write_text(json.dumps(report, indent=2, allow_nan=False), encoding='utf-8')
    print({k: len(v) for k, v in report.items()})

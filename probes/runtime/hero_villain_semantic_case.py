"""Build a typed, evidence-linked robber case from existing offline artifacts.

This is a compiler input/IR fixture, not an ER2 compiler or an ERZ writer.
Unknown rule names, flags and event fields stay raw; source is never fabricated.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct

from hero_villain_binding_audit import ancestry, keys, read_dump
from hero_villain_capture import RESOURCE_NAMES, rule_ids
from hero_villain_source_audit import fnv1
from unit_rule_resource_bridge import decode

ROOT = Path(__file__).resolve().parents[2]
BASE = ROOT / 'tmp/hero-villain-language-20261128'
MAIN_IDS = [0x9E8CD940, 0xDB127662, 0xC8D5531F, 0x7DC20A2A,
            0x74715929, 0xA954C57E, 0xD5EB7D4F, 0xAD312198, 0xC04AC4F5,
            0x0B8C88D0, 0x317A052B, 0x0AE369C0, 0x01A6CF13, 0x024E2E79,
            0xACBD628E, 0x74222EE8, 0x26480816, 0xA85404ED, 0xF69F363A]
HV_NAMES = ['VillainBase_SendHenchmen', 'VillainBase_CheckCriminalsForSend',
            'VillainBase_SendCriminalType_CriminalRobber', 'VillainBase_AbsorbCriminal',
            'VillainBase_AbsorbCriminal_RemoveCriminalHome', 'VillainBase_AbsorbCriminal_CheckAgent',
            'VillainBase_AbsorbCriminalXP', 'VillainBase_AbsorbCriminalXP_Apply',
            'VillainBase_AbsorbCriminalXP_ClearTemp', 'VillainBase_AbsorbCriminal_CriminalRobber']
SINK_NAMES = ['W1CriminalReturn', 'W2CriminalReturn', 'W3CriminalReturn',
              'CriminalReturnAbandoned', 'W2CriminalReturnBackup', 'MovingOutOfTheCity_Crime']


def reference(kind, value, names=None):
    return dict(kind=kind, id=f'{value:08X}', name=(names or {}).get(value))


def sink_pairs(row):
    sinks = keys(row['fields'].get('0A2725CE', ''))
    rules = keys(row['fields'].get('0A2725CF', ''))
    if len(sinks) != len(rules):
        raise ValueError('sink_rule_parallel_array_mismatch:' + row['tgi'])
    return [dict(sink=s[2], rule=r[2], index=i, provider=row['tgi'])
            for i, (s, r) in enumerate(zip(sinks, rules))]


def binary_rule(data, record, names, resource_names, sink_names, all_ids, selected_ids):
    offset = record['offset']
    words = struct.unpack_from('>33I', data, offset)
    second = 'agent' if words[1] & 0x02000000 else 'connected' if words[1] & 0x80000000 else 'nearby'
    operations = []
    for scope, prefix in record['resourcePrefix'].items():
        if prefix['truncated']:
            raise ValueError('case_resource_prefix_truncated')
        for index, op in enumerate(prefix['values']):
            resource = int(op['resourceId'], 16)
            operations.append(dict(scope=second if scope == 'nearby' else scope, operationIndex=index,
                                   resource=reference('resource', resource, resource_names),
                                   input=op['input'], output=op['output']))
    count = struct.unpack_from('>I', data, offset + 132)[0]
    transports = []
    for i in range(count):
        target, minimum, maximum = struct.unpack_from('>Iff', data, offset + 136 + i * 12)
        transports.append(dict(ordinal=i, rawId=f'{target:08X}', sinkName=sink_names.get(target),
                               life=[minimum, maximum],
                               interpretation='control-or-sink-depends-on-transport-phase' if target <= 2 else 'sink-reference'))
    transport_id, handler_id = struct.unpack_from('>II', data, offset + 136 + count * 12)
    edges = []
    for kind, count_word, target_word in [('success', 18, 19), ('fail', 22, 23)]:
        target = words[target_word]
        if target not in [0, 0xffffffff]:
            edges.append(dict(kind=kind, target=reference('unitRule', target, names),
                              dispatchCount=words[count_word], existsInBinary=target in all_ids,
                              includedInCase=target in selected_ids))
    return dict(rule=reference('unitRule', words[0], names), binaryOffset=offset,
                flagsRaw=f'{words[1]:08X}', secondScope=second,
                applyCountRaw=dict(minimum=words[15], maximum=words[16]),
                resourceOperations=operations, fromBinOps=record['fromBinOps'],
                edges=edges, transports=transports,
                transport=reference('transport', transport_id) if transport_id else None,
                handler=reference('handler', handler_id) if handler_id else None,
                unmodeledFields='Control, time/rate, events and other flags are not fully lowered')


def build():
    source_path = BASE / 'expanded/rules.json'
    source = json.loads(source_path.read_text(encoding='utf-8'))
    names = {int(r['ruleIdHex'], 16): r['name'] for r in source['rules']}
    resource_names = {fnv1(n): n for n in RESOURCE_NAMES + ['CarW1', 'CarW2', 'CarW3']}
    sink_names = {fnv1(n): n for n in SINK_NAMES}
    paths = [BASE / name for name in ['hv-properties.txt', 'main-properties.txt', 'dlc0-properties.txt']]
    rows = [row for path in paths for row in read_dump(path)]
    index = {row['tgi']: row for row in rows}
    main = ROOT / 'tmp/rule-main-287520926.bin'
    hv = ROOT / 'tmp/rosetta/hv_277156632.aeb'
    all_selected = set(MAIN_IDS) | {fnv1(n) for n in HV_NAMES}
    rules = []
    for path, wanted in [(main, set(MAIN_IDS)), (hv, {fnv1(n) for n in HV_NAMES})]:
        data = path.read_bytes()
        ids = set(rule_ids(data))
        found = decode(data, wanted)['matches']
        if {r['ruleId'] for r in found} != wanted:
            raise ValueError('case_rule_identity_missing')
        for record in found:
            rule = binary_rule(data, record, names, resource_names, sink_names, ids, all_selected)
            rule['binary'] = str(path.relative_to(ROOT)).replace('\\', '/')
            matching_source = next((r for r in source['rules'] if int(r['ruleIdHex'], 16) == record['ruleId']), None)
            rule['source'] = matching_source
            rules.append(rule)
    sink_id = f'{fnv1("W2CriminalReturn"):08X}'
    providers = [pair for row in rows if row['group'].endswith('C700')
                 for pair in sink_pairs(row) if pair['sink'] == sink_id]
    sink = index['00B1B104:40E0C500:' + sink_id]
    transports = ancestry(index, '40E0C600', 'F00C6425')
    if transports['missing']:
        raise ValueError('case_transport_parent_missing')
    report_path = ROOT / 'tmp/hero-villain-live-20261128-12516-vu-complete-01/return-report.json'
    observed = json.loads(report_path.read_text())['events']
    case_events = [e for e in observed if e['unit'][0] == 393 or e['transaction'] == [2015, 16]]
    inputs = [source_path, main, hv, report_path] + paths
    return dict(schema='openscp.unit-rule.semantic-case/0', case='drvu-robber-return',
                status='research-fixture-not-production-compiler',
                inputs=[dict(path=str(p.relative_to(ROOT)).replace('\\', '/'), sha256=hashlib.sha256(p.read_bytes()).hexdigest()) for p in inputs],
                rules=rules, route=dict(sink=sink, bindings=providers,
                    transportAncestry=transports['chain'],
                    baseResidentialTemplate='00B1B104:48E0C000:2C4E2E0F'),
                observations=case_events,
                limitations=['Raw resource encoding is retained; source syntax is only provided where original source exists',
                             'Scope specialization and Unit/bin availability are separate linker responsibilities',
                             'Shared sink and static capacity gates do not prove the full live candidate ranking',
                             'Unmodeled fields prohibit compiling or regenerating an equivalent package'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    result = build()
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(result, indent=2, ensure_ascii=False) + '\n', encoding='utf-8')
    print(json.dumps(dict(rules=len(result['rules']), bindings=result['route']['bindings'],
                          observations=len(result['observations']))))

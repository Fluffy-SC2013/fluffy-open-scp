"""Compare bounded expanded H&V source semantics to retail AEB fields.

A discrepancy is a source/binary difference, not automatically a game bug.
No ERZ writer; control masks/events/transport are outside this comparison.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import struct

from hero_villain_source_audit import fnv1
from unit_rule_resource_bridge import decode

SCOPES = {'local': 0, 'nearby': 1, 'agent': 1, 'connected': 1, 'map': 2, 'global': 3}
PHYSICAL = ['local', 'nearby', 'map', 'global']


def source_ops(rule):
    operations, dynamic, unsupported = {}, [], []
    scope_kinds = set()
    for row in rule['lines']:
        text = row['text']; tokens = text.split()
        if tokens[0].lower() not in SCOPES:
            continue
        if len(tokens) != 4 or tokens[2].lower() not in ['in', 'out', 'is', 'atleast', 'atmost']:
            unsupported.append(row); continue
        scope, name, verb, value = tokens
        scope = scope.lower(); verb = verb.lower()
        if SCOPES[scope] == 1:
            scope_kinds.add(scope)
        key = (SCOPES[scope], f'0x{fnv1(name):08x}')
        op = operations.setdefault(key, {'input': 0, 'output': 0, 'unknown': set()})
        dyn = re.fullmatch(r'(!?)(\w+)@(\w+)', value)
        if dyn:
            mode = {'in': 0, 'out': 2, 'atmost': 3, 'atleast': 4, 'is': 5}[verb]
            if dyn[3].lower() not in SCOPES:
                unsupported.append(row); continue
            dynamic.append((SCOPES[dyn[3].lower()], bool(dyn[1]), key[0], key[1], mode, f'0x{fnv1(dyn[2]):08x}'))
            if mode in [0, 4, 5]:
                op['unknown'].add('input')
            if mode in [2, 3, 4, 5]:
                op['unknown'].add('output')
            continue
        try:
            number = int(value, 0)
        except ValueError:
            unsupported.append(row); continue
        if verb == 'in': op['input'] = number
        elif verb == 'out': op['output'] = number
        elif verb == 'is': op.update(input=number, output=-1-number)
        elif verb == 'atleast': op.update(input=number, output=number)
        else: op.update(input=0, output=-1-number)
    return operations, dynamic, unsupported, scope_kinds


def compare(rule, record, data):
    words = struct.unpack_from('>33I', data, record['offset'])
    checks, unsupported = [], []
    def add(field, expected, actual):
        checks.append(dict(field=field, expected=expected, actual=actual, equal=expected == actual))
    source, dynamic, unsupported, kinds = source_ops(rule)
    actual = {(i, op['resourceId']): op for i, name in enumerate(PHYSICAL)
              for op in record['resourcePrefix'][name]['values']}
    truncated = any(v['truncated'] for v in record['resourcePrefix'].values())
    if not unsupported and not truncated:
        add('resource.keys', sorted(source), sorted(actual))
    for key, expected in source.items():
        found = actual.get(key)
        if found is None:
            add(f'resource.{key}.present', True, False); continue
        for part in ['input', 'output']:
            if part not in expected['unknown']:
                add(f'resource.{key}.{part}', expected[part], found[part])
    actual_dynamic = []
    for op in record['fromBinOps']['values']:
        targets = record['resourcePrefix'][PHYSICAL[op['targetScopeIndex']]]['values']
        if op['targetOperationIndex'] >= len(targets):
            unsupported.append({'reason': 'dynamic target outside decoded prefix'}); continue
        actual_dynamic.append((op['sourceScopeIndex'], op['readRemainingCapacity'], op['targetScopeIndex'],
                               targets[op['targetOperationIndex']]['resourceId'], op['writeMode'], op['sourceResourceId']))
    if not unsupported and not truncated and not record['fromBinOps']['truncated']:
        add('fromBinOps', sorted(dynamic), sorted(actual_dynamic))
    if len(kinds) <= 1 and kinds:
        kind = next(iter(kinds))
        mask = 0x82000000
        add('secondScope.flags', {'agent': 0x02000000, 'connected': 0x80000000, 'nearby': 0}[kind], words[1] & mask)
    edges = {'success': 0, 'fail': 0}
    application = None
    for row in rule['lines']:
        tokens = row['text'].split(); command = tokens[0].lower()
        if command in ['onsuccess', 'onfail', 'chain'] and len(tokens)>1 and not tokens[1].startswith('-'):
            value = fnv1(tokens[1])
            if command in ['onsuccess', 'chain']: edges['success'] = value
            if command in ['onfail', 'chain']: edges['fail'] = value
        if command == 'applycount':
            values = [int(x) for x in tokens[1:]]
            application = (values[0], values[-1])
        if command == 'maxapplycount' and len(tokens) == 1:
            application = (0, 0)
    if application is not None:
        add('minApply', application[0], words[15]); add('maxApply', application[1], words[16])
    add('successRule', edges['success'], words[19]); add('failRule', edges['fail'], words[23])
    transport_count = struct.unpack_from('>I', data, record['offset'] + 132)[0]
    transports = [struct.unpack_from('>Iff', data, record['offset'] + 136 + i * 12)
                  for i in range(transport_count)]
    option_text = ' '.join(row['text'] for row in rule['lines'] if row['text'].split()[0].lower() == 'options')
    transport_unsupported = bool(re.search(r'-repeatAfter\b', option_text, re.I))
    if not transport_unsupported:
        expected_transports = []
        for m in re.finditer(r'-(sendTo|or|resendTo|switchTo|dieAfter)\s+([\w.]+)(?:\s+([0-9.]+))?', option_text, re.I):
            if m[1].lower() == 'dieafter':
                delay = float(m[2])
                expected_transports.append((0, delay, delay))
                continue
            if m[1].lower() == 'switchto':
                if m[3] is None:
                    transport_unsupported = True; break
                delay = float(m[3])
            else:
                delay = -1.0
            expected_transports.append((fnv1(m[2]), delay, delay))
        if not transport_unsupported:
            add('transport.destinationsAndRawTimes', expected_transports, transports)
    return dict(name=rule['name'], ruleIdHex=rule['ruleIdHex'], origin=rule['origin'],
                checks=checks, unsupported=unsupported, binaryPrefixTruncated=truncated,
                transportUnsupported=transport_unsupported, rawTransports=transports)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rules', type=Path, required=True)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    source = json.loads(args.rules.read_text())
    rules = [r for r in source['rules'] if r['kind'] == 'unitrule']
    data = args.binary.read_bytes(); binary = decode(data, {int(r['ruleIdHex'], 16) for r in rules})
    records = {r['ruleId']: r for r in binary['matches'] if r['scope'] == 'unit'}
    results = [compare(r, records[int(r['ruleIdHex'], 16)], data) for r in rules]
    checks = [c for r in results for c in r['checks']]
    summary = dict(rules=len(results), checks=len(checks), equal=sum(c['equal'] for c in checks),
                   differences=sum(not c['equal'] for c in checks),
                   unsupportedRules=sum(bool(r['unsupported'] or r['binaryPrefixTruncated']) for r in results),
                   transportUnsupportedRules=sum(r['transportUnsupported'] for r in results))
    coverage = Counter(c['field'].split('.')[0] for c in checks)
    report = dict(summary=summary, coverage=dict(coverage), binarySha256=binary['sha256'], results=results,
                  limitations=['Field equality only, not runtime equivalence',
                               'Control masks, schedule timing, handler action semantics, events, specialization not compared',
                               'Different versions can explain differences; investigate before labeling bugs'])
    args.out.write_text(json.dumps(report, indent=2), encoding='utf-8')
    print(json.dumps(summary))
    for row in results:
        bad = [c for c in row['checks'] if not c['equal']]
        if bad: print(json.dumps(dict(name=row['name'], differences=bad)))


if __name__ == '__main__':
    main()

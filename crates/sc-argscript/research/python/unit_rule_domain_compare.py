"""Additional checked H&V command fields. Does not encode game packages."""
import struct

from hero_villain_source_audit import fnv1

# Source/AEB identity specimens and native control mask consumer documented in
# docs/re/unit-rule-domain-contracts-20261128.md; this is not a global flag enum.
LOCAL_BITS = {'openforbusiness': 19, 'activebuilding': 29, 'crimeinprogress': 28,
              'isonfire': 20, 'burning': 12, 'chance25percent': 4,
              'chance50percent': 5, 'chance75percent': 6}
GLOBAL_BITS = {'sandboxactive': 2, 'crimeenabled': 10, 'chance50percent': 30}
EVENT_TYPES = {'uievent': 0x84, 'telemetry': 6, 'vignette': 0x86, 'alert': 2, 'history': 0x8c}


def checked_slice(pool, offset, size):
    if offset < 0 or size < 0 or offset + size > len(pool):
        raise ValueError('domain_pool_bounds')
    return pool[offset:offset + size]


def control_masks(rule):
    masks = [0] * 8
    unresolved = []
    for node in rule['body']:
        domain = node.get('domain', {})
        if domain.get('kind') != 'controlFlags':
            continue
        scope = domain['scope']
        base, mapping = (0, LOCAL_BITS) if scope == 'local' else (4, GLOBAL_BITS)
        for op in domain['operations']:
            for reference in op['symbols']:
                name = reference['name'].lower()
                if name not in mapping:
                    unresolved.append(dict(scope=scope, symbol=reference['name']))
                    continue
                bit = 1 << mapping[name]
                if op['operation'] == 'test':
                    masks[base] |= bit; masks[base + 1] |= bit
                elif op['operation'] == 'testClear':
                    masks[base] |= bit
                else:
                    masks[base + 2] |= bit
                    if op['operation'] == 'set':
                        masks[base + 3] |= bit
    return masks, unresolved


def compare_domain(rule, record, data, pool):
    words = struct.unpack_from('>33i', data, record['offset'])
    checks, skipped = [], []

    def add(field, expected, actual):
        checks.append(dict(field=field, expected=expected, actual=actual, equal=expected == actual))

    def numeric(field, value, actual, floating=False):
        if value['kind'] == 'externalVariable':
            skipped.append(dict(field=field, reason='external-variable-unresolved', expression=value['text']))
        else:
            expected = value['value']
            if floating:
                expected = struct.unpack('<f', struct.pack('<f', expected))[0]
            add(field, expected, actual)

    expected_masks, unresolved = control_masks(rule)
    actual_masks = list(struct.unpack('<8Q', checked_slice(pool, words[13], 64))) if words[13] >= 0 else [0] * 8
    if unresolved:
        skipped.append(dict(field='controlMasks', reason='unresolved-control-symbols', symbols=unresolved))
    else:
        for i, (expected, actual) in enumerate(zip(expected_masks, actual_masks)):
            add('control.' + str(i), expected, actual)
    # Native cEcoSimInfo ctor defaults and observed 68-byte pool layout.
    sim = dict(priority=0, rate=16, triggerTime=-1.0, period=0, count=0, variance=0.0)
    if words[2] >= 0:
        raw = checked_slice(pool, words[2], 68)
        sim.update(priority=struct.unpack_from('<i', raw, 0)[0], rate=struct.unpack_from('<i', raw, 4)[0],
                   triggerTime=struct.unpack_from('<f', raw, 48)[0], period=struct.unpack_from('<I', raw, 52)[0],
                   count=struct.unpack_from('<i', raw, 56)[0], variance=struct.unpack_from('<f', raw, 60)[0])
    domains = [n['domain'] for n in rule['body'] if 'domain' in n]
    kinds = {d['kind'] for d in domains}
    # Missing declarations must be checked too: removing a whole typed command
    # must not make its binary contract disappear from the audit.
    for name, default in [('priority', 0), ('rate', 16)]:
        if name not in kinds:
            add('schedule.default.' + name, default, sim[name])
    if 'timeTrigger' not in kinds:
        for name, default in [('triggerTime', -1.0), ('period', 0), ('count', 0), ('variance', 0.0)]:
            add('schedule.default.' + name, default, sim[name])
        add('schedule.default.fromCreate', False, bool(words[1] & 1))
    if 'applicationCount' not in kinds:
        add('application.default.minimum', 0, words[15])
        # The native ctor is 0, but absent source commands compile to 1 in
        # 60 corpus rules and 0 in 14. The compiler's implicit policy is not
        # recovered; never substitute the ctor value as that policy.
        skipped.append(dict(field='application.implicitMaximum', reason='implicit-application-bound-not-recovered', actual=words[16]))
    add('application.resourceReference', 0, words[17])
    add('agentTests.count', sum(d['kind'] == 'agentTest' for d in domains), words[32])
    for domain in domains:
        kind = domain['kind']
        if kind in {'rate', 'priority'}:
            numeric('schedule.' + kind, domain['value'], sim[kind])
        elif kind == 'timeTrigger':
            add('schedule.period', int(domain['period']['id'], 16), sim['period'])
            numeric('schedule.time', domain['time'], sim['triggerTime'], True)
            modifiers = {m['operation']: m for m in domain['modifiers']}
            add('schedule.fromCreate', 'fromcreate' in modifiers, bool(words[1] & 1))
            numeric('schedule.count', modifiers.get('count', {}).get('value', dict(kind='integer', value=0)), sim['count'])
            numeric('schedule.variance', modifiers.get('variance', {}).get('value', dict(kind='number', value=0.0)), sim['variance'], True)
        elif kind == 'ruleEdge':
            for action in domain['actions']:
                add('createUnit.id', int(action['unit']['id'], 16), words[26] & 0xffffffff)
                actual = struct.unpack_from('>fff', data, record['offset'] + 108)
                for i, component in enumerate(action['offset']):
                    numeric('createUnit.offset.' + str(i), component, actual[i], True)
        elif kind == 'transportOptions':
            count = struct.unpack_from('>I', data, record['offset'] + 132)[0]
            transport, handler = struct.unpack_from('>II', data, record['offset'] + 136 + count * 12)
            for op in domain['operations']:
                if op['operation'] in {'createagent', 'via'}:
                    add('transport.id', int(op['reference']['id'], 16), transport)
                elif op['operation'] == 'using':
                    add('transport.handler', int(op['reference']['id'], 16), handler)
    option_names = {op['operation'] for d in domains if d['kind'] == 'transportOptions' for op in d['operations']}
    for label, names, mask in [('resend', {'resend', 'resendto'}, 0x1000000),
                               ('send', {'sendto'}, 0x800000),
                               ('perApplication', {'perapplication'}, 0x10000)]:
        add('transport.flag.' + label, bool(names & option_names), bool(words[1] & mask))
    add('action.flag.createUnit', any(d['kind'] == 'ruleEdge' and d['actions'] for d in domains), bool(words[1] & 0x100000))
    if 'ignorestability' in option_names:
        skipped.append(dict(field='transport.ignoreStability', reason='encoding-not-yet-isolated'))
    # cTriggerInfo header: uint16 event type, uint16 category-specific flags,
    # uint32 ID, int32 extra pool offset. Payload interpretation is category-specific.
    events = [d for d in domains if d['kind'] == 'successEvent']
    add('events.successCount', len(events), words[21])
    if len(events) == words[21] and events:
        raw = checked_slice(pool, words[20], words[21] * 12)
        for i, event in enumerate(events):
            event_type, flags, target, extra = struct.unpack_from('<HHIi', raw, i * 12)
            category = event['category']
            add(f'event.{i}.type', EVENT_TYPES[category], event_type)
            if category == 'telemetry':
                end = pool.find(b'\0', extra) if extra >= 0 else -1
                if end < 0:
                    raise ValueError('telemetry_name_bounds')
                add(f'event.{i}.name', event['target']['name'], checked_slice(pool, extra, end - extra).decode('utf-8'))
                resource = next((m for m in event['modifiers'] if m['operation'] == 'resource'), None)
                add(f'event.{i}.resourceFlag', (1 if resource['scope'] == 'global' else 2) if resource else 0, flags)
                add(f'event.{i}.resourceId', int(resource['reference']['id'], 16) if resource else 0, target)
            else:
                add(f'event.{i}.target', int(event['target']['id'], 16), target)
                expected = sum({'start': 1, 'stop': 2, 'clear': 4}.get(m['operation'], 0) for m in event['modifiers'])
                add(f'event.{i}.flags', expected, flags)
                if category == 'history' or event.get('arguments'):
                    skipped.append(dict(field=f'event.{i}.extra', reason='payload-not-lowered'))
    return dict(checks=checks, skipped=skipped)

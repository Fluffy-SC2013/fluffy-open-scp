"""Offline regression checks on the JSON emitted by garbage_network.py."""
import json
import sys
from pathlib import Path

from garbage_network import check_carrier, check_links, name_id, rewrite_plan


def verify(g):
    assert g['symbols']['GarbageProducer']['id'] == 'D7C62954'
    assert '40E0C700' in g['symbols']['GarbageProducer']['groups']
    assert name_id('day') == 0x12952639
    assert not (g['missingRules'] or g['missingGlobals'] or check_links(g))
    for role, rule in [('residential', 'CE61EFBE'), ('commercial', 'BAFAA264'),
                       ('industrial', '9204F9AC')]:
        assert {rule, '74A74AB3'} <= set(g['modules'][role]['reached'])
        schedule = g['rules'][rule]['schedule']
        assert int(schedule['triggerPeriodId'], 16) == name_id('day')
        assert schedule['triggerTime'] == 0.25
    assert g['receivers']['C2A99083'] == [['C2A99083', 'E4172C1C']]
    for rule in ('C1F4C627', '254127F6', '9F4AE490'):
        assert not check_carrier(g, '615B06D6', rule)
    assert check_carrier(g, '06D3A261', 'C1F4C627') == ['7CB23A4E']
    assert check_carrier(g, '615B06D6', '411748F1') == ['wrong nearby scope']
    assert check_links(dict(g, sinks={k: v for k, v in g['sinks'].items() if k != 'C2A99083'}))
    assert check_links(dict(g, rules={k: v for k, v in g['rules'].items() if k != 'C1F4C627'}))
    plan = rewrite_plan(g['rules'], g['plan']['private'])
    assert 'C1F4C627' in plan['direct'] and 'B53B3AB6' in plan['relink']
    assert set(plan['review']).isdisjoint(plan['relink'])
    assert '6F0E8180' in g['externalRuleRefs']['6A026388']


if __name__ == '__main__':
    verify(json.loads(Path(sys.argv[1]).read_text(encoding='utf-8')))
    print('PASS: retail roots, clock, carrier, wrong cargo/scope, broken links, relink and shared cache')

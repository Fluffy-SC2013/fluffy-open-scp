"""Replay the four static slices and reject broken typed edges. No game process."""
import json
import sys
from copy import deepcopy
from graphlib import TopologicalSorter
from pathlib import Path

from service_primitives import EXAMPLES, SYSTEMS, binding, shape


def reject(g, example, reason):
    try:
        binding(g, EXAMPLES[example])
    except ValueError as exc:
        assert reason in str(exc), exc
    else:
        raise AssertionError(f'accepted {example}: {reason}')


def verify(g):
    assert len(g['common']) == 18
    # Pure success/failure edges only. Transport may re-enter a sink later.
    TopologicalSorter({i: [n for n in r['next'] if n != '00000000']
                       for i, r in g['rules'].items()}).prepare()
    assert all(r['owner'] == 'SimCity' for r in g['rules'].values())
    for name, row in EXAMPLES.items():
        result = binding(g, row)
        ids = result['outbound'] + result['inbound']
        assert set(ids) <= set(g['systems'][name.split('.')[0]]['reached'])
        assert result == g['examples'][name]
    for name in SYSTEMS:
        reached = set(g['systems'][name]['reached'])
        for rid in reached:
            assert set(g['rules'][rid]['next']) <= reached | {'00000000'}

    def rule(i):
        return g['rules'][i]['rawRule']

    assert g['pairs']['garbage/recycling']['sameIds'] == ['47DAB179', 'D41276F2']
    for left, right in [('C1F4C627', '0A3E269A'), ('254127F6', '6F0E8180'),
                        ('E08882A3', '607A5050')]:
        assert shape(rule(left)) == shape(rule(right))
    assert rule('E08882A3')['flagsPayload'] != rule('607A5050')['flagsPayload']
    for rid in ('F60A9CAC', '8A1DC820', 'F71A02A9'):
        assert shape(rule(rid)) == shape(rule('F60A9CAC'))
        assert rule(rid)['maxScale'] == 250
        assert 'nearby_scope_uses_connected_units' in rule(rid)['ruleFlagTags']
    assert g['rules']['E144532B']['next'][1] == 'B7264056'
    assert g['rules']['0FC38C74']['next'] == ['ABB6EDAD', '2ABA1F63']
    assert 'nearby_scope_uses_connected_units' in rule('854F91AB')['ruleFlagTags']
    assert 'nearby_scope_uses_active_carrier' in rule('C57BC404')['ruleFlagTags']
    assert '0778AB59' in [f"{op['resource']:08X}" for op in rule('2CBB40ED')['resOpsByScope'][0]]

    bad = deepcopy(g)
    bad['rules']['6930077D']['transport'] = '615B06D6'
    reject(bad, 'recycling.pickup', 'missing carrier bins')
    bad['sinks']['6D1A2BC0']['columns']['0C7CB094'] = ['00000000:00000000:54ABDF8C']
    reject(bad, 'fire.alarm', 'incompatible handler')
    bad['rules']['E144532B']['next'][1] = '00000000'
    reject(bad, 'fire.dispatch', 'no continuation')
    bad['rules']['2ABA1F63']['targets'] = ['91400DC1']
    reject(bad, 'freight.return', 'target not declared')
    print('PASS: 4 slices, 8 bindings, bin signatures, scope checks and 4 rejected mutations')


if __name__ == '__main__':
    verify(json.loads(Path(sys.argv[1]).read_text(encoding='utf-8')))

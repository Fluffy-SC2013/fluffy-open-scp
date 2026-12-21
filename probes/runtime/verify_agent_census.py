"""Check the retail census, plus synthetic routing/capability counterexamples."""
import json
import sys
from collections import Counter
from pathlib import Path

from agent_census import HANDLERS, PROP_PARENT, lineage, route_summary, stages


def verify(g):
    assert not g['partial'] and not g['unmatchedTransports'] and not g['unmatchedBindings']
    assert len(g['packages']) == 37 and len(g['libraries']) == 26
    assert sum(x['count'] for x in g['libraries']) == 36268
    assert len(g['carriers']) == 437 and len(g['sinks']) == 1489
    assert len(g['templates']) == 34 and len(g['mirrors']) == 1786
    for group in ('carriers', 'sinks', 'templates', 'mirrors'):
        assert not any(x['missing'] for x in g[group].values())
    assert HANDLERS[0xCAD37BD0] == 'DroneTraffic'
    assert g['carriers']['F00C6425']['chain'][1] == '40E0C600:0EBF3FF5'
    assert g['templates']['48E0C500:54325F67']['columns'] == {}
    assert all(len(x['caps']) == len(x['bins']) for x in g['carriers'].values())
    assert sum(bool(x['references']) for x in g['carriers'].values()) == 264
    assert sum(bool(x['aliasReferences']) for x in g['carriers'].values()) == 46
    assert all(x['filter'] in g['pathFilters'] for x in g['carriers'].values() if x['filter'])
    assert g['unmatchedTargets'] == ['CA3E5AFF'] and len(g['unmatchedReceivers']) == 11
    assert route_summary(g['actions'], g['carriers'], g['sinks']) == g['routeSummary']
    assert g['routeSummary']['routes'] == 6796 and g['routeSummary']['overridesDefault'] == 746
    assert Counter(len(x['stages']) for x in g['actions'].values() if x['stages']) == {
        1: 5165, 2: 1600, 3: 22, 4: 9}
    by_id = {key.split('/')[-1]: x for key, x in g['actions'].items()}
    assert by_id['2A68B06F']['handlerCandidate'] == '6DE71541'
    assert by_id['8167F62D']['handlerCandidate'] == '34F64DCD'
    assert by_id['2A68B06F']['transport'] == by_id['8167F62D']['transport'] == 'E99F8B9D'
    assert by_id['957092E2']['stages'][1] == {'bounds': [12, 12], 'targets': ['revert']}
    assert len(by_id['116BBC8A']['stages'][0]['targets']) == 5
    assert not by_id['116BBC8A']['overridesDefault']
    assert stages([dict(sink=s, life=d, speed=d) for s, d in [(3,-1),(4,-1),(5,8),(2,10)]]) == [
        dict(bounds=[-1,-1], targets=['00000003','00000004']),
        dict(bounds=[8,8], targets=['00000005']), dict(bounds=[10,10], targets=['repeat'])]
    row = dict(by_id['8167F62D'], handler='FFFFFFFF')
    assert route_summary({'bad': row}, g['carriers'], g['sinks'])['review'] == 1
    assert row['reviewTargets'] == ['6DAA42EB']
    cycle = {(1, 2): [('sample', '', {PROP_PARENT: ('Scalar', 32, ('Key', 0, 0, 2))})]}
    try:
        lineage(cycle, (1, 2))
    except ValueError as exc:
        assert 'cyclic' in str(exc)
    else:
        raise AssertionError('parent cycle accepted')
    print('PASS: package counts, ancestry, bins, aliases, stages, handler overrides and review boundaries')


if __name__ == '__main__':
    verify(json.loads(Path(sys.argv[1]).read_text(encoding='utf-8')))

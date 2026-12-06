"""Contracts a future compiler must preserve for the observed robber case."""
import unittest

from hero_villain_field_compare import compare
from hero_villain_semantic_case import BASE, ROOT, build, sink_pairs
from unit_rule_resource_bridge import decode


class SemanticCase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not (BASE / 'expanded/rules.json').exists():
            raise unittest.SkipTest('explicit offline research corpus absent')
        cls.case = build()
        cls.rules = {r['rule']['id']: r for r in cls.case['rules']}

    def test_return_is_a_sink_reference_not_a_unit_address(self):
        rule = self.rules['F69F363A']
        self.assertEqual([t['rawId'] for t in rule['transports']],
                         ['4D2B2583', 'E325F65C', '4E9A9329', 'AB3A9BB9'])
        bindings = self.case['route']['bindings']
        self.assertEqual({(b['provider'], b['rule']) for b in bindings}, {
            ('00B1B104:41EFC700:573AD901', '812FDEAC'),
            ('00B1B104:40E0C700:290A7678', '4E60BF5E')})

    def test_chain_keeps_both_edges_when_reward_or_cleanup_cannot_apply(self):
        rule = next(r for r in self.rules.values() if r['rule']['name'] == 'VillainBase_AbsorbCriminalXP_ClearTemp')
        self.assertEqual({e['kind'] for e in rule['edges']}, {'success', 'fail'})
        self.assertEqual(len({e['target']['id'] for e in rule['edges']}), 1)

    def test_paired_sink_and_receiver_arrays_cannot_be_truncated_silently(self):
        with self.assertRaisesRegex(ValueError, 'sink_rule_parallel_array_mismatch'):
            sink_pairs(dict(tgi='fixture', fields={'0A2725CE': 'key(T0,G0,I1234)', '0A2725CF': ''}))

    def test_main_source_names_stay_unknown_and_agent_scope_is_explicit(self):
        rule = self.rules['9E8CD940']
        self.assertIsNone(rule['source'])
        self.assertIsNone(rule['rule']['name'])
        self.assertEqual(rule['secondScope'], 'agent')
        self.assertTrue(any(o['scope'] == 'agent' and o['resource']['id'] == 'B729BAB6'
                            and o['input'] == 1 for o in rule['resourceOperations']))

    def test_original_source_in_this_case_matches_supported_binary_fields(self):
        path = ROOT / 'tmp/rosetta/hv_277156632.aeb'
        data = path.read_bytes()
        selected = [r for r in self.rules.values() if r['source']]
        records = {r['ruleId']: r for r in decode(data, {int(r['rule']['id'], 16) for r in selected})['matches']}
        for rule in selected:
            result = compare(rule['source'], records[int(rule['rule']['id'], 16)], data)
            self.assertFalse(result['unsupported'])
            self.assertFalse(result['transportUnsupported'])
            self.assertTrue(all(c['equal'] for c in result['checks']), rule['rule'])


if __name__ == '__main__':
    unittest.main()

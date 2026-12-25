"""Semantic checks for source-to-field interpretation and actual H&V corpus."""
import json
from pathlib import Path
import unittest

from hero_villain_field_compare import compare, source_ops
from unit_rule_resource_bridge import decode


class FieldComparison(unittest.TestCase):
    def test_predicates_and_dynamic_modes(self):
        rule = {'lines': [{'text': text} for text in [
            'local A is 0', 'local B atMost 4', 'local C atLeast 2',
            'agent D out !E@global', 'global F is F@local']]}
        operations, dynamic, unsupported, kinds = source_ops(rule)
        self.assertFalse(unsupported)
        values = list(operations.values())
        self.assertEqual((values[0]['input'], values[0]['output']), (0, -1))
        self.assertEqual((values[1]['input'], values[1]['output']), (0, -5))
        self.assertEqual((values[2]['input'], values[2]['output']), (2, 2))
        self.assertEqual([(x[0], x[1], x[4]) for x in dynamic], [(3, True, 2), (0, False, 5)])
        self.assertEqual(kinds, {'agent'})

    def test_unknown_amount_is_explicit(self):
        _, _, unsupported, _ = source_ops({'lines': [{'text': 'local A out $Unknown'}]})
        self.assertEqual(len(unsupported), 1)

    def test_actual_source_and_binary(self):
        root = Path(__file__).resolve().parents[2]
        source = root/'tmp/hero-villain-language-20261128/expanded/rules.json'
        binary = root/'tmp/rosetta/hv_277156632.aeb'
        if not source.exists() or not binary.exists():
            self.skipTest('explicit source/binary corpus absent')
        rules = [r for r in json.loads(source.read_text())['rules'] if r['kind'] == 'unitrule']
        data = binary.read_bytes()
        records = {r['ruleId']: r for r in decode(data, {int(r['ruleIdHex'],16) for r in rules})['matches'] if r['scope']=='unit'}
        differences = []
        resend_seen = set()
        for rule in rules:
            result = compare(rule, records[int(rule['ruleIdHex'],16)], data)
            self.assertFalse(result['unsupported'], rule['name'])
            self.assertFalse(result['transportUnsupported'], rule['name'])
            if rule['name'] in ['RobotTarget_Rule_R', 'RobotTarget_Rule_C', 'RobotTarget_Rule_I']:
                resend_seen.add(rule['name'])
                self.assertEqual(result['rawTransports'], [])
                transport = next(x for x in result['checks'] if x['field']=='transport.destinationsAndRawTimes')
                self.assertEqual(transport['expected'], [])
            for item in result['checks']:
                if not item['equal']:
                    differences.append((rule['name'], item['field']))
                    self.assertEqual(item['expected'][-1], (0, 40.0, 40.0))
                    self.assertEqual(item['actual'][-1], (0, 90.0, 90.0))
        self.assertEqual(differences, [
            ('VillainBase_SendSkill_E2', 'transport.destinationsAndRawTimes'),
            ('VillainBase_SendSkill_E3', 'transport.destinationsAndRawTimes')])
        self.assertEqual(len(resend_seen), 3)


if __name__ == '__main__':
    unittest.main()

"""Semantic regression fixtures from actual H&V conditional macro patterns."""
import unittest
from pathlib import Path

from hero_villain_expand import Expander, condition, rules_of, strip_comment


class Expansion(unittest.TestCase):
    def test_case_insensitive_wildcard_and_boolean_expression(self):
        self.assertTrue(condition('(not match(Hero,"Villain") and match(CriminalMurderer,"criminal*") or match(x,"y"))'))
        with self.assertRaises(ValueError):
            condition('someUnknownFunction(x)')

    def test_hash_inside_string(self):
        self.assertEqual(strip_comment('output "a#b" # ignored'), 'output "a#b"')

    def test_actual_corpus(self):
        source = Path(__file__).resolve().parents[2] / 'tmp/aec-extract'
        if not source.exists():
            self.skipTest('explicit local H&V corpus not present')
        expander = Expander(source)
        for root in ['8F06F716', 'F6ED959D']:
            expander.file(root)
        rules = {r['name']: r for r in rules_of(expander.output)}
        def texts(name):
            return [line['text'] for line in rules[name]['lines']]
        # Compound OR determines dedicated criminal car and PoliceNeeded count.
        self.assertIn('options -createAgent CriminalMurderer_Car -perApplication', texts('VillainBase_SendCriminalType_CriminalMurderer'))
        self.assertIn('agent PoliceNeeded out 2', texts('VillainBase_SendCriminalType_CriminalMurderer'))
        self.assertIn('agent PoliceNeeded out 1', texts('VillainBase_SendCriminalType_CriminalMugger'))
        # if/elseif must not emit both healthcare and police budgets.
        send = texts('HeroGarage_MaxisManSendToCrimeInProgress')
        self.assertIn('agent PoliceOutreach out 8', send)
        self.assertFalse(any('HealthOutreach' in text for text in send))
        # Conditions can generate rule boundaries, and nested names resolve.
        self.assertIn('global VillainPoints atLeast 6000', texts('VillainLab_Destroy_CheckUnlock'))
        self.assertNotIn('HeroBase_Destroy_CheckUnlock', rules)
        self.assertTrue(rules['HeroEmergencyResponse_ReturnMaxisMan']['origin']['calls'])


if __name__ == '__main__':
    unittest.main()

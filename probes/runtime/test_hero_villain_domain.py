"""Typed command contracts and independent AEB mutation-sensitive checks."""
import copy
from pathlib import Path
import unittest

from hero_villain_expand import Expander
from unit_rule_frontend import parse_expanded
from unit_rule_domain import symbol
from unit_rule_domain_compare import compare_domain, control_masks
from unit_rule_resource_bridge import decode
from unit_rule_frontend_audit import compare_typed

ROOT = Path(__file__).resolve().parents[2]


def parse(body):
    text = 'unitRule Example\n' + body + '\nend'
    return parse_expanded([dict(text=t, file='domain.er2', line=i, calls=[])
                           for i, t in enumerate(text.splitlines(), 1)])


class DomainSyntax(unittest.TestCase):
    def domains(self, body):
        result = parse(body)
        self.assertTrue(result['success'], result['diagnostics'])
        return [n['domain'] for n in result['rules'][0]['body']]

    def test_explicit_and_resource_bounded_counts_remain_distinct(self):
        count, maximum = self.domains('applyCount 0 90\nmaxApplyCount')
        self.assertEqual((count['minimum']['value'], count['maximum']['value']), (0, 90))
        self.assertEqual(maximum['mode'], 'resourceBounded')
        self.assertEqual(maximum['rawBounds'], [0, 0])

    def test_local_and_global_flag_names_use_distinct_bit_maps(self):
        result = parse('flags -if Chance50Percent\nglobalFlags -if Chance50Percent')
        masks, unresolved = control_masks(result['rules'][0])
        self.assertFalse(unresolved)
        self.assertEqual(masks[0], 1 << 5)
        self.assertEqual(masks[4], 1 << 30)

    def test_flag_tests_and_writes_are_distinct_operations(self):
        flag = self.domains('flags -if IsOnFire -clear IsOnFire Burning')[0]
        self.assertEqual([op['operation'] for op in flag['operations']], ['test', 'clear'])
        self.assertEqual(len(flag['operations'][1]['symbols']), 2)

    def test_trigger_variance_count_and_external_time_are_retained(self):
        trigger = self.domains('timeTrigger Hour ${Hour8} -variance 0.5 -count 1 -fromCreate')[0]
        self.assertEqual(trigger['time']['kind'], 'externalVariable')
        self.assertEqual([m['operation'] for m in trigger['modifiers']], ['variance', 'count', 'fromcreate'])

    def test_transport_phase_order_and_repeated_candidates_are_not_deduplicated(self):
        transport = self.domains('options -sendTo A -or A -switchTo B 30 -or C -dieAfter 40')[0]
        self.assertEqual([op['operation'] for op in transport['operations']], ['sendto', 'or', 'switchto', 'or', 'dieafter'])
        self.assertEqual(transport['operations'][2]['life']['value'], 30)

    def test_create_unit_vector_and_rule_target_have_separate_reference_types(self):
        edge = self.domains('onSuccess Next -createUnit Robot (0, 3, 0)')[0]
        self.assertEqual(edge['target']['kind'], 'unitRule')
        self.assertEqual(edge['actions'][0]['unit']['kind'], 'unit')
        self.assertEqual([v['value'] for v in edge['actions'][0]['offset']], [0, 3, 0])

    def test_event_categories_carry_typed_resource_sources(self):
        history, telemetry = self.domains('successEvent history Expense global Temp\nsuccessEvent telemetry SC_RULE_END -resource local Counter')
        self.assertEqual(history['resource']['scope'], 'global')
        self.assertEqual(telemetry['modifiers'][0]['reference']['kind'], 'resource')

    def test_unsupported_and_malformed_forms_fail_with_preserved_diagnostics(self):
        cases = ['applyCount 2 1', 'maxApplyCount 4', 'priority 1 2',
                 'flags -invented Flag', 'options -switchTo A',
                 'options -repeatAfter 10', 'timeTrigger Hour 0 -count 1 -count 2',
                 'onSuccess -createUnit Robot (0, 3)', 'onFail -createUnit Robot (0, 3, 0)',
                 'successEvent alert Alert -start', 'testAgent CarTraffic',
                 'rate 9999999999999999999999999999999999999999']
        for body in cases:
            with self.subTest(body=body):
                result = parse(body)
                self.assertFalse(result['success'])
                self.assertTrue(result['diagnostics'])
                self.assertEqual(result['diagnostics'][-1]['origin']['line'], 2)


class DomainBinary(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        directory = ROOT / 'tmp/aec-extract'
        if not directory.exists():
            raise unittest.SkipTest('explicit research corpus absent')
        expander = Expander(directory)
        for root in ['8F06F716', 'F6ED959D']:
            expander.file(root)
        frontend = parse_expanded(expander.output)
        if frontend['diagnostics']:
            raise AssertionError(frontend['diagnostics'])
        cls.rules = {r['name']: r for r in frontend['rules'] if r['kind'] == 'unitrule'}
        cls.data = (ROOT / 'tmp/rosetta/hv_277156632.aeb').read_bytes()
        binary = decode(cls.data, {int(r['ruleIdHex'], 16) for r in cls.rules.values()})
        cls.pool = cls.data[binary['poolOffset']:binary['poolOffset'] + binary['poolSize']]
        cls.records = {r['ruleId']: r for r in binary['matches']}

    def check(self, rule):
        return compare_domain(rule, self.records[int(rule['ruleIdHex'], 16)], self.data, self.pool)

    def test_all_supported_additional_binary_fields_match(self):
        checks = [c for rule in self.rules.values() for c in self.check(rule)['checks']]
        self.assertEqual(len(checks), 7665)
        self.assertTrue(all(c['equal'] for c in checks))

    def test_control_scope_and_trigger_anchor_mutations_are_detected(self):
        rule = copy.deepcopy(self.rules['VillainBase_ConvertToHenchmen_9Percent'])
        flags = next(n['domain'] for n in rule['body'] if n['command'] == 'globalflags')
        flags['scope'] = 'local'
        result = self.check(rule)
        self.assertTrue(any(not c['equal'] and c['field'].startswith('control.') for c in result['checks']))
        rule = copy.deepcopy(self.rules['HeroBase_SetCost'])
        trigger = next(n['domain'] for n in rule['body'] if n['command'] == 'timetrigger')
        trigger['modifiers'] = [m for m in trigger['modifiers'] if m['operation'] != 'fromcreate']
        self.assertTrue(any(c['field'] == 'schedule.fromCreate' and not c['equal'] for c in self.check(rule)['checks']))
        rule['body'] = [n for n in rule['body'] if n['command'] != 'timetrigger']
        self.assertTrue(any(c['field'] == 'schedule.default.triggerTime' and not c['equal'] for c in self.check(rule)['checks']))

    def test_created_unit_offset_and_event_target_mutations_are_detected(self):
        rule = copy.deepcopy(self.rules['VillainLab_SendRobot'])
        edge = next(n['domain'] for n in rule['body'] if n['command'] == 'onsuccess')
        edge['actions'][0]['offset'][1]['value'] = 9
        self.assertTrue(any(c['field'] == 'createUnit.offset.1' and not c['equal'] for c in self.check(rule)['checks']))
        rule = copy.deepcopy(self.rules['RobotDisaster_DisasterActive'])
        event = next(n['domain'] for n in rule['body'] if n.get('domain', {}).get('category') == 'uievent')
        event['target'] = symbol('eventSymbol', 'ChangedTarget')
        self.assertTrue(any(c['field'].endswith('.target') and not c['equal'] for c in self.check(rule)['checks']))

    def test_per_application_removal_is_detected_and_creator_bit_is_not_ignore_stability(self):
        rule = copy.deepcopy(self.rules['VillainBase_SendCriminalType_CriminalRobber'])
        for node in rule['body']:
            if node.get('domain', {}).get('kind') == 'transportOptions':
                node['domain']['operations'] = [op for op in node['domain']['operations'] if op['operation'] != 'perapplication']
        self.assertTrue(any(c['field'] == 'transport.flag.perApplication' and not c['equal'] for c in self.check(rule)['checks']))
        creation = self.check(self.rules['VillainLab_SendRobot'])
        self.assertTrue(next(c['equal'] for c in creation['checks'] if c['field'] == 'action.flag.createUnit'))
        skipped = self.check(self.rules['RobotDisaster_RobotKills'])['skipped']
        self.assertTrue(any(s['field'] == 'transport.ignoreStability' for s in skipped))

    def test_implicit_application_bound_is_unresolved_instead_of_assumed_from_ctor(self):
        a = next(s for s in self.check(self.rules['HeroBase_CanCreate'])['skipped']
                 if s['field'] == 'application.implicitMaximum')
        b = next(s for s in self.check(self.rules['HeroVillain_HeroLeave'])['skipped']
                 if s['field'] == 'application.implicitMaximum')
        self.assertEqual((a['actual'], b['actual']), (1, 0))
        self.assertEqual(a['reason'], 'implicit-application-bound-not-recovered')

    def test_audit_refuses_lost_domain_nodes_instead_of_falling_back_to_raw_text(self):
        rule = copy.deepcopy(self.rules['HeroBase_Switch'])
        del next(n for n in rule['body'] if n['command'] == 'flags')['domain']
        with self.assertRaisesRegex(ValueError, 'typed_domain_node_missing'):
            compare_typed(dict(diagnostics=[], rules=[rule]), self.data)


if __name__ == '__main__':
    unittest.main()

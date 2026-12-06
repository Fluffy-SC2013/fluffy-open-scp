"""Reject unsupported identities and keep runtime evidence claims bounded."""
import struct
import unittest
from pathlib import Path

from hero_villain_capture import rule_ids, settled_since, robot_settled_since
from hero_villain_source_audit import fnv1
from hero_villain_summarize import summarize
from hero_villain_return_report import annotate


class CaptureContract(unittest.TestCase):
    def test_robot_completion_requires_start_both_cleanup_rules_and_drained_state(self):
        rules = [fnv1(n) for n in ['RobotDisaster_DisasterActive', 'RobotDisaster_RobotLeaves',
                                  'VillainLab_RobotOnCreate', 'VillainLab_RobotDestroy']]
        p = dict(executedRules=rules, sameTick=True, robots=[], activeSignals=[], tick=100,
                 globals=dict(DisasterActive=0, DisasterActiveRobot=0, DrVu_Robot=0))
        self.assertEqual(robot_settled_since(p, None), (100, False))
        self.assertEqual(robot_settled_since(dict(p, tick=160), 100), (100, True))
        for patch in [dict(executedRules=rules[:-1]), dict(robots=[{'slot': 2}]),
                      dict(activeSignals=[{'slot': 4}]), dict(sameTick=False),
                      dict(globals=dict(DisasterActive=0, DisasterActiveRobot=0, DrVu_Robot=1)),
                      dict(globals={})]:
            self.assertEqual(robot_settled_since(dict(p, **patch), 50), (None, False))

    def test_completion_waits_for_transport_and_local_crime_then_stability(self):
        p = dict(dispatches=1, targets=[{'criminal': 0}], sameTick=True, tick=100,
                 activeCriminalTransactions=[])
        self.assertEqual(settled_since(p, None), (100, False))
        self.assertEqual(settled_since(dict(p, tick=159), 100), (100, False))
        self.assertEqual(settled_since(dict(p, tick=160), 100), (100, True))
        for patch in [dict(activeCriminalTransactions=[{'slot': 1}]),
                      dict(targets=[{'criminal': 1}]), dict(dispatches=0),
                      dict(targets=[]), dict(sameTick=False)]:
            self.assertEqual(settled_since(dict(p, **patch), 50), (None, False))

    def test_unbound_transaction_is_not_reported_as_zero_cargo(self):
        local = {'selected': [{'resourceIndex': 3, 'amount': 0}]}
        after_local = {'selected': [{'resourceIndex': 3, 'amount': 1}]}
        tx = dict(slot=7, stamp=12, bins={'selected': [{'resourceIndex': 3, 'amount': 1}]})
        before = dict(tickBefore=1, unitSlot=2, unitStamp=4, unitEntryId='0x12',
                      local=local, transaction=tx)
        row = dict(phase='execution', sequence=1, ruleId='0x1234', resourceMap={'0x00000001': 3},
                   before=before, after=dict(local=after_local, transaction=None),
                   applyCount=1, loadedRuleResourceKey={'instance': '0x1'})
        report = annotate([row], {'00000001': 'Criminal'}, {})[0]
        self.assertIsNone(report['bindingAfter'])
        self.assertEqual(report['transaction'], [7, 12])
        self.assertEqual(report['netDeltas'], [dict(scope='local', resource='Criminal', before=0, after=1)])

    def test_names_and_versions_are_not_assumed(self):
        with self.assertRaisesRegex(ValueError, 'unsupported_rule_layout'):
            rule_ids(struct.pack('>III', 4, 2, 13) + b'\0' * 8)
        with self.assertRaisesRegex(ValueError, 'unsupported_rule_layout'):
            rule_ids(struct.pack('>III', 5, 2, 14) + b'\1' * 8)

    def test_real_hv_selection(self):
        path = Path(__file__).resolve().parents[2] / 'tmp/rosetta/hv_277156632.aeb'
        if not path.exists():
            self.skipTest('explicit offline corpus absent')
        ids = rule_ids(path.read_bytes())
        self.assertEqual(len(set(ids)), 332)
        self.assertIn(0x45C15D55, ids)  # Maxis dispatch.
        self.assertIn(0xA2916FC2, ids)  # DrVu patrol.

    def test_queued_is_not_an_execution(self):
        row = dict(sequence=1, channel='hero-villain.native', schema=1,
                   phase='transaction-op-queued', operation=2)
        result = summarize([row], {})
        self.assertEqual(result['rules'], {})
        self.assertEqual(result['gameplayAcceptance'], 'pending')

    def test_recycled_unit_and_loss_do_not_pass_capture(self):
        row = dict(sequence=1, channel='hero-villain.native', schema=1,
                   phase='execution', sameUnit=False, sameRule=True)
        result = summarize([row], {'summary': {'dropped': 1}})
        self.assertTrue(result['captureIncomplete'])
        self.assertEqual(result['invalidRows'], 1)

    def test_nonmonotonic_sequence_is_rejected(self):
        row = dict(sequence=1, channel='hero-villain.error', phase='execution')
        with self.assertRaisesRegex(ValueError, 'invalid_event_sequence'):
            summarize([row, row], {})

    def test_only_native_redirect_provides_stamp_bridge(self):
        row = dict(sequence=1, channel='hero-villain.native', schema=1,
                   phase='transaction-redirect', game='0x10000000', readErrors=[],
                   nativeBoundaryObserved=True,
                   beforeTransaction=dict(slot=7, stamp=20, identityComplete=True, active=True),
                   afterTransaction=dict(slot=7, stamp=22, identityComplete=True, active=True))
        report = summarize([row], {})
        self.assertEqual(len(report['nativeRedirectBridges']), 1)
        self.assertEqual(report['nativeRedirectBridges'][0]['after'], [7, 22])
        self.assertEqual(report['gameplayAcceptance'], 'pending')


if __name__ == '__main__':
    unittest.main()

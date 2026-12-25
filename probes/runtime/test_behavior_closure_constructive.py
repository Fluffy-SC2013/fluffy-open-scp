"""Synthetic-assembly tests for behavior_closure_constructive (no game data)."""
from __future__ import annotations

import unittest

try:
    from . import behavior_closure_constructive as c
except ImportError:
    from probes.runtime import behavior_closure_constructive as c  # type: ignore

SEED, DECL, FOREIGN = "0x00000001@T", "0x00000002@T", "0x00000003@T"
TARGET, GUEST, PROFIT, INLET, DEAD, FOREIGN2, SOUV = (0x100, 0x101, 0x102, 0x103, 0x104, 0x105, 0x106)


def rule(rid, ops, success=0, fail=0):
    local = [{"resource": res, "input": inp, "output": out, "scope": 0} for res, inp, out in ops]
    return {
        "id": rid, "resOpsByScope": [local, [], [], []], "successRuleId": success, "failRuleId": fail,
        "fromBinOps": [], "ruleFlags": 0, "dynamicScaleSource": 0, "flagsPayload": None,
        "transportOps": [], "transportId": 0, "handlerId": 0,
    }


def bin(resource, declared_by, capacity, initial):
    return {"resource": resource, "declaredBy": declared_by, "capacity": capacity,
            "initialRaw": initial, "initialClamped": initial, "clamped": False}


def rules() -> dict[int, dict]:
    return {
        0xA1: rule(0xA1, [(GUEST, 0, 1), (TARGET, 1, 0)], success=0xA2),      # check-in
        0xA2: rule(0xA2, [(PROFIT, 0, 1)]),                                   # output -> needs declarer
        0xA3: rule(0xA3, [], success=0xA4),                                   # checkout relay
        0xA4: rule(0xA4, [(INLET, 1, 0)], success=0xA5, fail=0xA6),           # gate on a foreign-fed inlet
        0xA5: rule(0xA5, []),                                                 # foreign path: no owned write
        0xA6: rule(0xA6, [(DEAD, 1, 1)], success=0xA7, fail=0xA7),            # dead gate, both sides release
        0xA7: rule(0xA7, [(GUEST, 1, 0), (TARGET, 0, 1)]),                    # release
        0xA8: rule(0xA8, [(SOUV, 1, 0), (GUEST, 1, 0), (TARGET, 0, 1)], success=0xA9, fail=0xAA),
        0xA9: rule(0xA9, []),
        0xAA: rule(0xAA, [(GUEST, 1, 0), (TARGET, 0, 1)]),
        0xB1: rule(0xB1, [(FOREIGN2, 1, 0)], success=0xB2),                   # REQUIRED: fail side writes nothing
        0xB2: rule(0xB2, [(GUEST, 0, 1), (TARGET, 1, 0)]),
        0xF1: rule(0xF1, [(INLET, 0, 1), (SOUV, 0, 1), (FOREIGN2, 0, 1)]),    # foreign producer
    }


def roots() -> list[dict]:
    return [
        {"bag": SEED, "kind": "sink_receiver", "sinkId": 0x01, "ruleId": 0xA1},
        {"bag": SEED, "kind": "sink_receiver", "sinkId": 0x02, "ruleId": 0xA3},
        {"bag": SEED, "kind": "periodic", "ruleId": 0xA8},
        {"bag": SEED, "kind": "periodic", "ruleId": 0xB1},
        {"bag": FOREIGN, "kind": "periodic", "ruleId": 0xF1},
    ]


def bins() -> dict[int, dict]:
    return {
        TARGET: bin(TARGET, SEED, 10, 5), GUEST: bin(GUEST, SEED, 10, 0), PROFIT: bin(PROFIT, DECL, 100, 0),
        INLET: bin(INLET, SEED, 10, 0), DEAD: bin(DEAD, DECL, 0, 0), FOREIGN2: bin(FOREIGN2, FOREIGN, 10, 0),
    }


class ConstructiveSeparation(unittest.TestCase):
    def setUp(self):
        self.asm = c.Assembly(rules(), roots(), bins(), [SEED, DECL, FOREIGN])

    def test_seed_is_the_declarer_of_the_target(self):
        self.assertEqual(c.seed_bundles_for(self.asm, [TARGET]), {"0X00000001"})

    def test_ownership_is_decided_by_producers_not_by_declarers(self):
        report = c.classify(self.asm, [TARGET])
        kinds = {row["resource"]: row["class"] for row in report["bins"]}
        self.assertEqual(kinds["0x00000100"], "owned")
        self.assertEqual(kinds["0x00000103"], "foreign_fed_inlet", "declared by the seed, produced only outside")
        self.assertEqual(kinds["0x00000102"], "output_needs_declarer")
        self.assertEqual(kinds["0x00000104"], "dead_gate")
        self.assertEqual(kinds["0x00000106"], "foreign_produced_read", "undeclared here, produced by a foreign rule")
        self.assertEqual(report["businessRuleCount"], 12, "foreign bundle's own rule is not business")

    def test_growth_adds_only_the_declarer_of_business_outputs(self):
        report = c.classify(self.asm, [TARGET])
        self.assertEqual(report["keepBundles"], ["0X00000001", "0X00000002"])
        self.assertEqual(report["heavyDeclarers"], {}, "the declarer bundle has no roots of its own")

    def test_cut_verdicts_follow_branch_equivalence(self):
        report = c.classify(self.asm, [TARGET])
        verdicts = {cut["rule"]: cut["verdict"] for cut in report["cutCandidates"]}
        self.assertEqual(verdicts["0x000000A4"], "optional", "fail side still reaches the release")
        self.assertEqual(verdicts["0x000000A6"], "optional")
        self.assertEqual(verdicts["0x000000A8"], "optional")
        self.assertEqual(verdicts["0x000000B1"], "required", "fail side has no owned write")
        self.assertEqual(report["requiredExternal"],
                         [{"resource": "0x00000105", "providers": ["0X00000003"]}])

    def test_reduced_assembly_keeps_the_loop_and_reports_inert_reads_as_undeclared(self):
        kept = [r for r in roots() if r["bag"] != FOREIGN]
        all_rules = rules()
        reached = self.asm.continuation([r["ruleId"] for r in kept])
        reduced = c.Assembly({rid: all_rules[rid] for rid in reached},
                             kept, {k: v for k, v in bins().items() if v["declaredBy"] != FOREIGN}, [SEED, DECL])
        interface = c.closure_interface(reduced, {TARGET})
        self.assertEqual(interface["retainedBundles"], ["0X00000001", "0X00000002"])
        self.assertIn("0x000000A7", interface["slicedRules"], "release stays in the closure")
        self.assertIn("0x000000B2", interface["slicedRules"])
        self.assertGreaterEqual(interface["unclosedPaths"].get("undeclared_local_bin", 0), 1,
                                "Souvenirs and the required foreign bin are no longer declared")
        self.assertEqual(interface["declarers"], ["0X00000001", "0X00000002"])


if __name__ == "__main__":
    unittest.main()

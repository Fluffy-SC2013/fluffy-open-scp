"""Unit tests for probes.runtime.behavior_closure_slicer."""
from __future__ import annotations

import struct
import unittest

from probes.runtime.behavior_closure_slicer import (
    PROP_DYN_CAP_BINS,
    PROP_DYN_CAP_MULTS,
    PROP_DYN_CAP_PROPS,
    PROP_DYN_INIT_BINS,
    PROP_DYN_INIT_MULTS,
    PROP_DYN_INIT_PROPS,
    PROP_FIXED_BIN_CAPS,
    PROP_FIXED_BIN_IDS,
    PROP_FIXED_BIN_INITS,
    apply_data8,
    evaluate_unit_bins,
    parse_aeb_5_2_14,
    slice_behavior_closure,
    specialise_unit_rule,
)


def _make_rule(
    rule_id: int,
    *,
    local_ops: list[dict[str, int]] | None = None,
    global_ops: list[dict[str, int]] | None = None,
    from_bin_ops: list[dict[str, int]] | None = None,
    flags_payload: dict[str, int] | None = None,
    succ: int = 0,
    fail: int = 0,
    transport_ops: list[dict[str, float | int]] | None = None,
    transport_id: int = 0,
    handler_id: int = 0,
    prop_ops: list[dict[str, float | int]] | None = None,
) -> dict:
    raw = [0] * 36
    raw[0] = rule_id
    raw[19] = succ
    raw[23] = fail
    raw[34] = transport_id
    raw[35] = handler_id
    return {
        "id": rule_id,
        "raw": raw,
        "ruleFlags": 0,
        "ruleFlagTags": [],
        "phase": 0,
        "resOpsByScope": [
            list(local_ops or []),
            [],
            [],
            list(global_ops or []),
        ],
        "fromBinOps": list(from_bin_ops or []),
        "flagsPayload": flags_payload,
        "mapQuadrant": 0,
        "minScale": 0,
        "maxScale": 0,
        "dynamicScaleSource": 0,
        "successDelay": 0,
        "successRuleId": succ,
        "failDelay": 0,
        "failRuleId": fail,
        "spawnUnitId": 0,
        "spawnOffset": (0.0, 0.0, 0.0),
        "modelState": 0,
        "transportOps": list(transport_ops or []),
        "transportId": transport_id,
        "handlerId": handler_id,
        "propOps": list(prop_ops or []),
    }


class BehaviorClosureSlicerTests(unittest.TestCase):
    def test_apply_data8_all_modes_match_0x5fba70(self) -> None:
        op = {"scope": 0, "resource": 1, "input": 9, "output": 9}
        self.assertTrue(apply_data8(op, 0, 5))
        self.assertEqual((op["input"], op["output"]), (5, 9))

        self.assertTrue(apply_data8(op, 1, 12))
        self.assertEqual((op["input"], op["output"]), (5, 12))

        self.assertTrue(apply_data8(op, 2, 7))
        self.assertEqual((op["input"], op["output"]), (7, 7))

        self.assertTrue(apply_data8(op, 3, 250))
        self.assertEqual((op["input"], op["output"]), (-250, 0))

        self.assertTrue(apply_data8(op, 4, 10))
        self.assertEqual((op["input"], op["output"]), (0, -11))

        self.assertTrue(apply_data8(op, 5, 4))
        self.assertEqual((op["input"], op["output"]), (4, -5))
        self.assertFalse(apply_data8(op, 6, 4))

    def test_specialise_unit_rule_operations_and_missing_fallback(self) -> None:
        rule = _make_rule(
            0xC2BF00DB,
            local_ops=[{"scope": 0, "resource": 0xCF526BAE, "input": 1, "output": 1}],
            global_ops=[{"scope": 3, "resource": 0x11111111, "input": 0, "output": 1}],
            transport_ops=[
                {"sink": 0xBBAAD3D1, "life": -1.0, "speed": -1.0},
                {"sink": 0, "life": 5.0, "speed": 5.0},
            ],
            transport_id=0x10000001,
            prop_ops=[
                {"property": 0x0E5468F3, "multiplier": 0.25, "addend": 0.0, "data32": 0, "data16": 0, "data8": 2, "operation": 7},
                {"property": 0x0E5468F3, "multiplier": 0.1, "addend": 0.0, "data32": 0, "data16": 0, "data8": 0, "operation": 6},
                {"property": 0x0E30E65A, "multiplier": 1.0, "addend": 0.0, "data32": 0, "data16": 0, "data8": 0, "operation": 14},
                {"property": 0x0ACFFA64, "multiplier": 1.0, "addend": 0.0, "data32": 0, "data16": 1, "data8": 0, "operation": 26},
                {"property": 0x0E02D0E1, "multiplier": 1.0, "addend": 0.0, "data32": 0, "data16": 0, "data8": 0, "operation": 29},
                {"property": 0xDEADBEEF, "multiplier": 2.0, "addend": 0.0, "data32": 0, "data16": 0, "data8": 0, "operation": 5},
            ],
        )
        props = {
            0x0E5468F3: ("Scalar", 13, 544.0),
            0x0E30E65A: ("Scalar", 32, ("Key", 0, 0, 0x7136D91D)),
            0x0ACFFA64: ("Scalar", 48, (20.0, 20.0)),
            0x0E02D0E1: ("Scalar", 32, ("Key", 0, 0, 0x8E375D1C)),
        }
        spec = specialise_unit_rule(rule, props)
        self.assertEqual(spec["resOpsByScope"][0][0]["input"], 136)
        self.assertEqual(spec["resOpsByScope"][0][0]["output"], 136)
        self.assertEqual(spec["maxScale"], 54)
        self.assertEqual(spec["minScale"], 0)  # missing property preserves default
        self.assertEqual(spec["resOpsByScope"][3][0]["resource"], 0x7136D91D)
        self.assertEqual(spec["transportOps"][1], {"sink": 0, "life": 20.0, "speed": 20.0})
        self.assertEqual(spec["transportId"], 0x8E375D1C)

    def test_evaluate_unit_bins_clamps_initial_to_capacity_at_0x622694(self) -> None:
        hotel_intake_bag = {
            PROP_FIXED_BIN_IDS: ("Array", 32, [("Key", 0, 0, 0x4E35BFA5)]),
            PROP_FIXED_BIN_CAPS: ("Array", 9, [1000]),
            PROP_FIXED_BIN_INITS: ("Array", 9, [0]),
            PROP_DYN_INIT_BINS: ("Array", 32, [("Key", 0, 0, 0x4E35BFA5)]),
            PROP_DYN_INIT_PROPS: ("Array", 10, [0x0E2660C6]),
            PROP_DYN_INIT_MULTS: ("Array", 13, [1.0]),
        }
        profit_bag = {
            PROP_FIXED_BIN_IDS: ("Array", 32, [("Key", 0, 0, 0xCF526BAE)]),
            PROP_FIXED_BIN_CAPS: ("Array", 9, [10000]),
            PROP_FIXED_BIN_INITS: ("Array", 9, [0]),
            PROP_DYN_CAP_BINS: ("Array", 32, [("Key", 0, 0, 0xCF526BAE)]),
            PROP_DYN_CAP_PROPS: ("Array", 10, [0x0E5468F3]),
            PROP_DYN_CAP_MULTS: ("Array", 13, [1.0]),
        }
        main_props = {
            0x0E2660C6: ("Scalar", 13, 1250.0),
            0x0E5468F3: ("Scalar", 13, 544.0),
        }
        bins = evaluate_unit_bins(
            [("0x729A6626", hotel_intake_bag), ("0x2B5A2BAF", profit_bag)],
            main_props,
        )
        self.assertEqual(bins[0x4E35BFA5]["capacity"], 1000)
        self.assertEqual(bins[0x4E35BFA5]["initialRaw"], 1250)
        self.assertEqual(bins[0x4E35BFA5]["initialClamped"], 1000)
        self.assertTrue(bins[0x4E35BFA5]["clamped"])
        self.assertEqual(bins[0xCF526BAE]["capacity"], 544)

    def test_parse_aeb_5_2_14_decodes_tail_after_transport_and_flags_payload(self) -> None:
        pool = bytearray()
        # Local ResOp at offset 0 (valid 0 offset!)
        pool.extend(struct.pack("<Iii", 0x4E35BFA5, 1, 0))
        # FlagsPayload at offset 12 (64 bytes)
        fp_off = len(pool)
        pool.extend(struct.pack("<8Q", 0x800, 0x800, 0, 0x4000, 0, 0, 0, 0))

        raw34 = [0xFFFFFFFF] * 34
        raw34[0] = 0x774570F5
        raw34[1] = 0x03000000
        raw34[2] = 0
        raw34[3], raw34[4] = 0, 1
        raw34[5], raw34[6] = 0xFFFFFFFF, 0
        raw34[7], raw34[8] = 0xFFFFFFFF, 0
        raw34[9], raw34[10] = 0xFFFFFFFF, 0
        raw34[11], raw34[12] = 0xFFFFFFFF, 0
        raw34[13] = fp_off
        for idx in range(14, 33):
            raw34[idx] = 0
        raw34[19] = 0x82DBB772
        raw34[33] = 1  # 1 transport op before tid/hid!

        buf = bytearray()
        buf.extend(struct.pack(">3IBI", 5, 2, 14, 0, 1))
        buf.extend(struct.pack(">34I", *raw34))
        buf.extend(struct.pack(">Iff", 0x8645F30B, -1.0, 60.0))
        buf.extend(struct.pack(">2I", 0x6CBCBF58, 0xE7565405))
        buf.extend(struct.pack(">10I", 5, 0, 8, 0, 2, 0, 0, 0, 0, len(pool)))
        buf.extend(pool)

        parsed = parse_aeb_5_2_14(bytes(buf))
        self.assertIsNotNone(parsed)
        r = parsed[0x774570F5]
        self.assertEqual(r["transportId"], 0x6CBCBF58)
        self.assertEqual(r["handlerId"], 0xE7565405)
        self.assertEqual(r["successRuleId"], 0x82DBB772)
        self.assertEqual(r["flagsPayload"]["unitMask"], 0x800)
        self.assertEqual(r["flagsPayload"]["unitSet"], 0x4000)

    def test_slice_behavior_closure_keeps_zero_resop_relays_and_excludes_unrelated_branch(self) -> None:
        # 0x5102FDFA (0 ResOps) -> 0x363704B5 (writes Worker + TotalResidents) -> 0x99990001 (cleanup)
        # Unrelated abandon follower 0x7B8C1FF3 (gated on external bit 11 0x800, writes Abandoned)
        r_relay = _make_rule(0x5102FDFA, succ=0x363704B5)
        r_restore = _make_rule(
            0x363704B5,
            local_ops=[
                {"scope": 0, "resource": 0xC34CE87F, "input": 0, "output": 1},
                {"scope": 0, "resource": 0x0439AD84, "input": 0, "output": 1},
            ],
            succ=0x99990001,
        )
        r_cleanup = _make_rule(
            0x99990001,
            local_ops=[{"scope": 0, "resource": 0x0439AD84, "input": 1, "output": 1}],
        )
        r_abandon = _make_rule(
            0x7B8C1FF3,
            local_ops=[{"scope": 0, "resource": 0x2BF942CF, "input": 0, "output": 1}],
            flags_payload={
                "unitMask": 0x800,
                "unitExpected": 0x800,
                "unitClear": 0,
                "unitSet": 0,
                "globalMask": 0,
                "globalExpected": 0,
                "globalClear": 0,
                "globalSet": 0,
            },
        )
        rules = {
            0x5102FDFA: r_relay,
            0x363704B5: r_restore,
            0x99990001: r_cleanup,
            0x7B8C1FF3: r_abandon,
        }
        roots = [
            {"bag": "0x999F8484", "kind": "sink_receiver", "sinkId": 0xBBAAD3D1, "ruleId": 0x5102FDFA},
            {"bag": "0x933F0FBF", "kind": "lifecycle_slot_10", "property": "0x08327D52", "ruleId": 0x7B8C1FF3},
        ]
        bins = {
            0xC34CE87F: {"declaredBy": "0x999F8484", "capacity": 600, "initialRaw": 0, "initialClamped": 0, "clamped": False},
            0x0439AD84: {"declaredBy": "0xD4C30C02", "capacity": 1000, "initialRaw": 0, "initialClamped": 0, "clamped": False},
            0x2BF942CF: {"declaredBy": "0x933F0FBF", "capacity": 100000, "initialRaw": 0, "initialClamped": 0, "clamped": False},
        }

        res = slice_behavior_closure(rules, roots, bins, target_resources={0xC34CE87F})
        self.assertEqual(res["slicedRules"], ["0x363704B5", "0x5102FDFA", "0x99990001"])
        self.assertEqual(res["zeroResOpRelaysPreserved"], ["0x5102FDFA"])
        self.assertNotIn("0x7B8C1FF3", res["slicedRules"])

    def test_cut_bins_and_cross_bundle_flag_boundaries_isolate_minimal_closure(self) -> None:
        # Zombie writer 0xC91C8138 writes 0x8FB115F3; check-out 0xB8510D58 reads 0x8FB115F3 -> fail 0x4AA6CB60
        r_zombie = _make_rule(
            0xC91C8138,
            local_ops=[{"scope": 0, "resource": 0x8FB115F3, "input": 0, "output": 1}],
        )
        r_checkout_gate = _make_rule(
            0xB8510D58,
            local_ops=[{"scope": 0, "resource": 0x8FB115F3, "input": 1, "output": 0}],
            fail=0x4AA6CB60,
        )
        r_release = _make_rule(
            0x4AA6CB60,
            local_ops=[{"scope": 0, "resource": 0x4E35BFA5, "input": 0, "output": 1}],
        )
        rules = {0xC91C8138: r_zombie, 0xB8510D58: r_checkout_gate, 0x4AA6CB60: r_release}
        roots = [
            {"bag": "0xC0672F54", "kind": "periodic", "property": "0x08080D58", "ruleId": 0xC91C8138},
            {"bag": "0x729A6626", "kind": "sink_receiver", "sinkId": 0x8645F30B, "ruleId": 0xB8510D58},
        ]
        bins = {
            0x8FB115F3: {"declaredBy": "0x729A6626", "capacity": 1000, "initialRaw": 0, "initialClamped": 0, "clamped": False},
            0x4E35BFA5: {"declaredBy": "0x729A6626", "capacity": 1000, "initialRaw": 68, "initialClamped": 68, "clamped": False},
        }
        uncut = slice_behavior_closure(rules, roots, bins, target_resources={0x4E35BFA5})
        self.assertIn("0xC91C8138", uncut["slicedRules"])

        cut = slice_behavior_closure(
            rules, roots, bins, target_resources={0x4E35BFA5}, cut_bins={0x8FB115F3}
        )
        self.assertEqual(cut["slicedRules"], ["0x4AA6CB60", "0xB8510D58"])
        self.assertEqual(cut["retainedBundles"], ["0x729A6626"])


if __name__ == "__main__":
    unittest.main()

"""Unit tests for half_coast_shipping_rail_snap_audit."""

from __future__ import annotations

import struct
import tempfile
import unittest
from pathlib import Path

from probes.runtime import half_coast_shipping_rail_snap_audit as snap_audit


class HalfCoastShippingRailSnapAuditTests(unittest.TestCase):
    def _make_contracts(self) -> tuple[list[dict], list[dict]]:
        ferry = snap_audit.classify_facility_contract(
            snap_audit.UNIT_FERRY_TERMINAL,
            'Ferry Terminal',
            sim_eff={},
            nonsim_eff={
                snap_audit.PROP_INPATH_SNAP: ('Scalar', 1, True),
                snap_audit.PROP_INPATH_ENDPOINT_CLEARANCE: ('Scalar', 13, 60.0),
                snap_audit.PROP_LOT_SIZE: ('Scalar', 48, (96.0, 96.0)),
                snap_audit.PROP_LOT_OFFSET: ('Scalar', 48, (0.0, -56.0)),
                snap_audit.PROP_BBOX_ARRAY: ('Array', 57, [(-46.5, -16.0, 0.0, 48.0, 56.0, 44.0)]),
                snap_audit.PROP_PROP_SLOT_TAGS: ('Array', 18, ['light', 'module_dock', 'module_dock', 'module_dock']),
            },
        )
        cargo = snap_audit.classify_facility_contract(
            snap_audit.UNIT_CARGO_SHIP_DOCK,
            'Cargo Ship Dock',
            sim_eff={},
            nonsim_eff={
                snap_audit.PROP_INPATH_SNAP: ('Scalar', 1, True),
                snap_audit.PROP_INPATH_ENDPOINT_CLEARANCE: ('Scalar', 13, 60.0),
                snap_audit.PROP_CHECK_PARENT_DISTANCE: ('Scalar', 1, True),
                snap_audit.PROP_MAX_PARENT_DISTANCE: ('Scalar', 13, 600.0),
                snap_audit.PROP_LOT_SIZE: ('Scalar', 48, (80.0, 220.0)),
                snap_audit.PROP_LOT_OFFSET: ('Scalar', 48, (8.0, 0.0)),
                snap_audit.PROP_MODULE_PALETTE_GROUPS: ('Array', 10, [0x5EB0017E]),
            },
        )
        cruise = snap_audit.classify_facility_contract(
            snap_audit.UNIT_CRUISE_SHIP_DOCK,
            'Cruise Ship Dock',
            sim_eff={},
            nonsim_eff={
                snap_audit.PROP_MODULE_SNAP: ('Scalar', 1, True),
                snap_audit.PROP_CHECK_PARENT_DISTANCE: ('Scalar', 1, True),
                snap_audit.PROP_MAX_PARENT_DISTANCE: ('Scalar', 13, 71.998596),
                snap_audit.PROP_LOT_SIZE: ('Scalar', 48, (16.0, 16.0)),
                snap_audit.PROP_MODULE_SNAP_POINTS_2D: ('Array', 48, [(0.0, 0.0), (1.0, 0.0)]),
            },
        )
        train = snap_audit.classify_facility_contract(
            snap_audit.UNIT_PASSENGER_TRAIN_STATION,
            'Passenger Train Station',
            sim_eff={},
            nonsim_eff={
                snap_audit.PROP_LOT_SIZE: ('Scalar', 48, (124.0, 72.0)),
                snap_audit.PROP_EMBEDDED_SUBPATHS: (
                    'Array',
                    32,
                    [{'type': 0x00B1B104, 'group': 0x40E0C400, 'instance': 0x7B7A0394}],
                ),
            },
        )
        nearshore = snap_audit.classify_ecopath_contract(
            snap_audit.PATH_NEARSHORE_FERRY_SNAP_LANE,
            'Nearshore Ferry / Dock Snap Lane',
            sim_eff={
                snap_audit.PROP_PARCEL_DEPTH: ('Scalar', 13, 80.0),
                snap_audit.PROP_PATH_CATEGORIES: (
                    'Array',
                    32,
                    [
                        {'type': 0, 'group': 0, 'instance': 0x158D2A2B},
                        {'type': 0, 'group': 0, 'instance': 0x69E76B61},
                    ],
                ),
            },
            nonsim_eff={},
        )
        offshore = snap_audit.classify_ecopath_contract(
            snap_audit.PATH_OFFSHORE_SHIPPING_LANE,
            'Offshore Shipping Lane',
            sim_eff={
                snap_audit.PROP_PARCEL_DEPTH: ('Scalar', 13, 200.0),
                snap_audit.PROP_PATH_CATEGORIES: (
                    'Array',
                    32,
                    [
                        {'type': 0, 'group': 0, 'instance': 0x1A0E13A2},
                        {'type': 0, 'group': 0, 'instance': 0x69E76B61},
                        {'type': 0, 'group': 0, 'instance': 0xB0861DD7},
                    ],
                ),
            },
            nonsim_eff={},
        )
        return [ferry, cargo, cruise, train], [nearshore, offshore]

    def test_ecopath_0xB0861DD7_distinguishes_nearshore_from_offshore(self) -> None:
        _, (nearshore, offshore) = self._make_contracts()
        self.assertFalse(nearshore['hasNoZoningLotsFlag_0xB0861DD7'])
        self.assertTrue(nearshore['generatesZoningLotsAt0x6F5354'])
        self.assertTrue(offshore['hasNoZoningLotsFlag_0xB0861DD7'])
        self.assertFalse(offshore['generatesZoningLotsAt0x6F5354'])

    def test_r1_eliminates_ferry_and_cargo_at_stage2_due_to_0xB0861DD7(self) -> None:
        (ferry, cargo, cruise, _), (_, offshore) = self._make_contracts()
        r1_paths = [
            {
                'pathId': offshore['pathId'],
                'startXY': (-220.0, -3000.0),
                'endXY': (-220.0, 3000.0),
                'generatesZoningLots': offshore['generatesZoningLotsAt0x6F5354'],
            }
        ]
        ferry_res = snap_audit.simulate_facility_snap_pipeline(ferry, r1_paths, cursor_xy=(-200.0, 0.0))
        self.assertTrue(ferry_res['stage1_pathFilterPassed'])
        self.assertEqual(ferry_res['stage2_candidateCount'], 0)
        self.assertEqual(
            ferry_res['eliminatedAtStage'],
            'stage2_zoning_lot_table_empty_due_to_0xB0861DD7_at_0x6F5354',
        )

        cargo_res = snap_audit.simulate_facility_snap_pipeline(
            cargo,
            r1_paths,
            cursor_xy=(-200.0, 0.0),
            placed_trade_port_xy=(100.0, 0.0),
        )
        self.assertEqual(
            cargo_res['eliminatedAtStage'],
            'stage2_zoning_lot_table_empty_due_to_0xB0861DD7_at_0x6F5354',
        )

        cruise_res = snap_audit.simulate_facility_snap_pipeline(
            cruise,
            r1_paths,
            cursor_xy=(-200.0, 0.0),
            placed_ferry_terminal_xy=None,
        )
        self.assertEqual(
            cruise_res['eliminatedAtStage'],
            'stage2_module_snap_requires_placed_ferry_terminal',
        )

    def test_r2_passes_all_four_facilities_and_enforces_600m_parent_distance(self) -> None:
        (ferry, cargo, cruise, train), (nearshore, offshore) = self._make_contracts()
        r2_paths = [
            {
                'pathId': offshore['pathId'],
                'startXY': (-900.0, -3500.0),
                'endXY': (-900.0, 3500.0),
                'generatesZoningLots': offshore['generatesZoningLotsAt0x6F5354'],
            },
            {
                'pathId': nearshore['pathId'],
                'startXY': (-160.0, -3500.0),
                'endXY': (-160.0, 3500.0),
                'generatesZoningLots': nearshore['generatesZoningLotsAt0x6F5354'],
            },
            {
                'pathId': '0x06191B6F',
                'startXY': (1800.0, -500.0),
                'endXY': (1800.0, 500.0),
                'generatesZoningLots': True,
            },
            {
                'pathId': '0x7B7A0394',
                'startXY': (1880.0, -4000.0),
                'endXY': (1880.0, 4000.0),
                'generatesZoningLots': True,
            },
        ]
        self.assertEqual(
            snap_audit.simulate_facility_snap_pipeline(ferry, r2_paths, cursor_xy=(-160.0, 0.0))[
                'stage3_validCount'
            ],
            1,
        )
        self.assertEqual(
            snap_audit.simulate_facility_snap_pipeline(
                cargo,
                r2_paths,
                cursor_xy=(-160.0, 0.0),
                placed_trade_port_xy=(200.0, 0.0),
            )['stage3_validCount'],
            1,
        )
        # Trade Port farther than 600m must fail at Stage 3 (0x7B0143)
        too_far = snap_audit.simulate_facility_snap_pipeline(
            cargo,
            r2_paths,
            cursor_xy=(-160.0, 0.0),
            placed_trade_port_xy=(600.0, 0.0),
        )
        self.assertEqual(too_far['stage3_validCount'], 0)
        self.assertEqual(too_far['eliminatedAtStage'], 'stage3_check_placement_parent_distance_0x7B0143')

        self.assertEqual(
            snap_audit.simulate_facility_snap_pipeline(
                cruise,
                r2_paths,
                cursor_xy=(-140.0, 0.0),
                placed_ferry_terminal_xy=(-160.0, 0.0),
            )['stage3_validCount'],
            1,
        )
        self.assertEqual(
            snap_audit.simulate_facility_snap_pipeline(train, r2_paths, cursor_xy=(1800.0, 0.0))[
                'stage3_validCount'
            ],
            1,
        )

    def test_synthetic_exe_signature_audit(self) -> None:
        max_va = max(s['va'] + 64 for s in snap_audit.EXE_SNAP_AUDIT_SITES)
        size = max(max_va, 0x00D2921C + 8) - snap_audit.EXE_BASE
        buf = bytearray(size)
        for site in snap_audit.EXE_SNAP_AUDIT_SITES:
            off = site['va'] - snap_audit.EXE_BASE
            expected = bytes.fromhex(site['expectedBytesHex'])
            buf[off : off + len(expected)] = expected
        struct.pack_into('<f', buf, 0x00D2921C - snap_audit.EXE_BASE, 60.0)

        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / 'synthetic_image.bin'
            p.write_bytes(buf)
            res = snap_audit.audit_snap_exe_sites(p)
            self.assertTrue(res['allMatched'])
            self.assertEqual(res['matchedCount'], len(snap_audit.EXE_SNAP_AUDIT_SITES))
            self.assertEqual(res['searchRadiusPadFloatAt0xD2921C'], 60.0)


if __name__ == '__main__':
    unittest.main()

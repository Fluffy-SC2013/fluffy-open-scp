from __future__ import annotations

import struct
import unittest

from half_coast_settlement_and_dataview_audit import (
    BIN_CLOCK_HOUR_30TICKS,
    BIN_SIMOLEONS,
    BIN_WIND_DIRECTION,
    CORE_CITY_STARTERS,
    PORTAL_CITY_STARTERS,
    SWARM_DISTRIBUTE_TYPE,
    SWARM_MAP_RESOURCE_TYPE,
    SWARM_WIND_ARROWS_EFFECT,
    UNIT_CITY_BOX,
    UNIT_DEFAULT_0,
    UNIT_MAP_HANDLER,
    UNIT_PORTAL_AIR,
    UNIT_PORTAL_BOAT,
    UNIT_PORTAL_RAIL,
    UNIT_PORTAL_ROAD,
    UNIT_REGION_HELPER,
    UNIT_TELEMETRY,
    UNIT_THE_REGION,
    UNIT_TRADING_CITY_CONN,
    UNIT_BOUNDARY_MARKER,
    diagnose_egb_starters,
    evaluate_ecosim_world_bounds,
    expand_swarm_dataview_bounds,
    migrate_city_egb_starters,
    parse_egb_layout,
    parse_swarm_dataview_bounds,
    simulate_hourly_budget_settlement,
)


def _pack_unit_v13(
    slot: int,
    prop_id: int,
    uid: int,
    pos: tuple[float, float, float] = (0.0, 0.0, 0.0),
    bins: list[tuple[int, int]] | None = None,
    conns: list[int] | None = None,
) -> bytes:
    bins = bins or []
    conns = conns or []
    has_pos = pos != (0.0, 0.0, 0.0)
    tflags = 4 if has_pos else 0
    out = bytearray(struct.pack('>5I2fH', slot, prop_id, uid, 0, 0, 0.5, 0.5, tflags))
    if has_pos:
        out.extend(struct.pack('>3f', *pos))
    out.extend(struct.pack('>4I', 0, 0, 0xFFFFFFFF, 0))
    out.extend(struct.pack('>I', len(bins)))
    for bid, bval in bins:
        out.extend(struct.pack('>Ii', bid, bval))
    out.extend(struct.pack('>I', len(conns)))
    for c in conns:
        out.extend(struct.pack('>I', c))
    return bytes(out)


def _build_synthetic_egb(
    *,
    version: int = 17,
    environment: int = 0xE11F2425,
    next_uid: int = 0x0500,
    map_side: int = 4,
    units: list[bytes],
    max_slots: int,
    path_entry: int = 0x017A430A,
    global_bins: list[tuple[int, int]] | None = None,
    tail: bytes = b'\x00\x00\x00\x04\x00\x00\x00\x00',
) -> bytes:
    global_bins = global_bins or [
        (BIN_WIND_DIRECTION, 90),
        (BIN_CLOCK_HOUR_30TICKS, 7),
        (BIN_SIMOLEONS, 50000),
    ]
    out = bytearray()
    out.extend(struct.pack('>4I', version, 1, 1, 0))
    out.extend(struct.pack('>4I', environment, 0, 120, next_uid))
    if version <= 18:
        out.extend(struct.pack('>I', 0))

    # One v4 EcoMap
    cells = map_side * map_side
    out.extend(struct.pack('>2I', 1, 4))
    out.extend(struct.pack('>2I', 0x5B9DB0F3, cells))
    for i in range(cells):
        out.extend(struct.pack('>i', i))
    out.extend(struct.pack('>q', sum(range(cells))))

    # Unit table v13
    out.extend(struct.pack('>3I', len(units), max_slots, 13))
    for rec in units:
        out.extend(rec)

    # Minimal EcoPathSet v6 with 1 segment (2 points)
    out.extend(struct.pack('>3I', 6, 2, 0))
    out.extend(struct.pack('>6f', 2048.0, -4096.0, -846.0, 2048.0, 4096.0, -846.0))
    out.extend(struct.pack('>2I', 2, 0))
    out.extend(struct.pack('>6f', 0.0, 8192.0, 0.0, 0.0, 8192.0, 0.0))
    out.extend(struct.pack('>2I', 1, 0))
    out.extend(struct.pack('>7i', 0, 1, 0, 1, -1, -1, 0))
    out.extend(struct.pack('>I', 2))
    out.extend(b'\x00' * 32)
    out.extend(struct.pack('>3I', 1, 0, path_entry))
    out.extend(b'\x00' * 20)
    out.extend(struct.pack('>2I', 0, 0))

    # Zone table v3 (1 whole-city zone) + GlobalBins + tail
    out.extend(struct.pack('>6I', 1, 1, 3, 0, 0x79D35EC4, map_side))
    for row in range(map_side):
        out.extend(struct.pack('>3I', row, 0, map_side))
    out.extend(struct.pack('>7I', 0, 0, 0, 0, 0, 0, 0))

    out.extend(struct.pack('>I', len(global_bins)))
    for bid, bval in global_bins:
        out.extend(struct.pack('>Ii', bid, bval))
    out.extend(struct.pack('>2I', 0, 0))
    out.extend(tail)
    return bytes(out)


def _build_donor_egb() -> bytes:
    donor_specs = [
        (0, UNIT_DEFAULT_0, 0x0400, (0.0, 0.0, 0.0), [], []),
        (1, UNIT_TELEMETRY, 0x0401, (0.0, 0.0, 0.0), [], []),
        (2, UNIT_CITY_BOX, 0x0402, (0.0, 0.0, -855.3), [(0x29BFE583, 1026)], []),
        (8, UNIT_MAP_HANDLER, 0x0408, (0.0, 0.0, -200.0), [(0x11111111, 3)], []),
        (11, UNIT_REGION_HELPER, 0x040B, (0.0, -4000.0, -55.3), [], []),
        (12, UNIT_THE_REGION, 0x040C, (0.0, 4000.0, -55.3), [(0x22222222, 1)], []),
        (15, UNIT_TRADING_CITY_CONN, 0x040F, (48.0, 459.2, 244.7), [(0x29BFE583, 1026)], [16, 17, 18, 19]),
        (16, UNIT_PORTAL_ROAD, 0x0410, (-706.9, 4759.3, -851.6), [], [15]),
        (17, UNIT_PORTAL_RAIL, 0x0411, (480.5, 5589.4, -851.8), [], [15]),
        (18, UNIT_PORTAL_BOAT, 0x0412, (961.1, 3417.6, -863.0), [], [15]),
        (19, UNIT_PORTAL_AIR, 0x0413, (480.0, 4592.0, -155.3), [], [15]),
        (25, UNIT_BOUNDARY_MARKER, 0x0419, (1600.0, -1856.0, -855.3), [], []),
    ]
    recs = [_pack_unit_v13(*spec) for spec in donor_specs]
    return _build_synthetic_egb(version=17, environment=0xC8156BE2, next_uid=0x041A, units=recs, max_slots=26, path_entry=0xF2C46AA3)


def _build_synthetic_swarm_v4(half_extent: float = 1024.0) -> bytes:
    # Build 4 Distribute v5 items (index 3 = Wind Arrows 0x14887404) + 1 cMapResource v0
    dist_payload = bytearray()
    for i in range(4):
        ssize = half_extent if i == 3 else 30.0
        dist_payload.extend(struct.pack('>IIiBIBf', 0x410, 100, 426, 1, 0, 0, ssize))
        dist_payload.extend(struct.pack('>Hf9f3f', 0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0))
        dist_payload.extend(struct.pack('>Iff', 1, 1.0, 0.0))   # size curve (len=1) + size var
        dist_payload.extend(struct.pack('>3I', 0, 0, 0))        # pitch, roll, yaw curves
        dist_payload.extend(b'\x00' * 24)                       # axis var/offset
        dist_payload.extend(struct.pack('>I', 0) + b'\x00' * 12)  # color curve + var
        dist_payload.extend(struct.pack('>2I', 0, 0))           # alpha curve + var
        dist_payload.extend(struct.pack('>I', 0))               # surfaces = 0
        dist_payload.extend(struct.pack('>2I', 0, 0x08DDA00C))  # emit map ref
        dist_payload.extend(b'\x00' * (83 - 8))

    map_res = bytearray(135)
    struct.pack_into('>II', map_res, 0, 0, 0x08DDA00C)
    struct.pack_into('>4f', map_res, 21, -half_extent, -half_extent, half_extent, half_extent)

    out = bytearray(struct.pack('>H', 4))
    # Component section tc=13 v5
    out.extend(struct.pack('>HHII', SWARM_DISTRIBUTE_TYPE, 5, len(dist_payload) + 4, 4))
    out.extend(dist_payload)
    out.extend(struct.pack('>H', 0xFFFF))
    # Resource section tc=0 v0
    out.extend(struct.pack('>HHII', SWARM_MAP_RESOURCE_TYPE, 0, len(map_res) + 4, 1))
    out.extend(map_res)
    out.extend(struct.pack('>H', 0xFFFF))
    # 1 VisualEffect with 1 VisualBlock pointing to (tc=13, index=3)
    out.extend(struct.pack('>HI', 1, 1))
    out.extend(struct.pack('>I', 0x2000) + b'\x00' * 21)
    out.extend(struct.pack('>I', 0) + b'\x00' * 16)
    out.extend(struct.pack('>I', 1))  # 1 block
    out.extend(struct.pack('>BI', SWARM_DISTRIBUTE_TYPE, 0))
    out.extend(b'\x00' * (2 + 4 + 36 + 12 + 2))
    out.extend(struct.pack('>I', 0) + b'\x00' * 40)
    out.extend(struct.pack('>i', 3))
    # Exports: effect 0 -> 0x14887404
    out.extend(struct.pack('>3I', 0, 0, SWARM_WIND_ARROWS_EFFECT))
    out.extend(struct.pack('>I', 0xFFFFFFFF))
    out.extend(struct.pack('>2I', 0, 0))
    return bytes(out)


class HalfCoastSettlementAndDataViewAuditTest(unittest.TestCase):
    def test_settlement_explains_trade_vs_missing_telemetry_and_tourism_deficit(self) -> None:
        # Case 1: Pre-migration city without Telemetry (0x484E6E46).
        # Coal trade (+6000) settles directly; Landmark (+800) enters Income (800) < Expenses (2500),
        # so AdjustedIncome = 0 while Amusement Park (+1200) stays in local Today bin until midnight.
        res_broken = simulate_hourly_budget_settlement(
            simoleons=50_000,
            rci_tax_income=3_285,
            landmark_income=800,
            casino_income=0,
            amusement_gate_ride_today=1_200,
            hourly_expenses=2_500,
            direct_trade_exports=6_000,
            direct_plop_maintenance=100,
            has_telemetry_unit=False,
            is_midnight_day_rollover=False,
        )
        self.assertEqual(res_broken['appliedRciTaxToIncomeBin'], 0)
        self.assertEqual(res_broken['uiDisplayedLandmarkIncome'], 800)
        self.assertEqual(res_broken['uiDisplayedAmusementProfitToday'], 1_200)
        self.assertEqual(res_broken['adjustedIncome'], 0)
        self.assertEqual(res_broken['adjustedExpenses'], 1_700)
        self.assertEqual(res_broken['directTradeDelta'], 6_000)
        self.assertEqual(res_broken['simoleonsAfter'], 50_000 + 6_000 - 100 - 1_700)

        # Case 2: Migrated city with Telemetry (0x484E6E46).
        # Income = 3285 + 800 = 4085 > Expenses (2500) -> AdjustedIncome = +1585 credited to Simoleons!
        res_fixed = simulate_hourly_budget_settlement(
            simoleons=50_000,
            rci_tax_income=3_285,
            landmark_income=800,
            casino_income=0,
            amusement_gate_ride_today=1_200,
            hourly_expenses=2_500,
            direct_trade_exports=6_000,
            direct_plop_maintenance=100,
            has_telemetry_unit=True,
            is_midnight_day_rollover=True,
        )
        self.assertEqual(res_fixed['appliedRciTaxToIncomeBin'], 3_285)
        self.assertEqual(res_fixed['adjustedIncome'], 1_585)
        self.assertEqual(res_fixed['adjustedExpenses'], 0)
        self.assertEqual(res_fixed['amusementRolledToYesterday'], 1_200)
        self.assertEqual(res_fixed['simoleonsAfter'], 50_000 + 6_000 - 100 + 1_585)

    def test_egb_starter_migration_preserves_player_units_remaps_portals_and_is_idempotent(self) -> None:
        donor = _build_donor_egb()
        # Simulate a played Half Coast save with player buildings at slots 0, 2, 5 (gap at 1, 3, 4)
        player_units = [
            _pack_unit_v13(0, 0xAAA00001, 0x0601, (2100.0, -500.0, -846.0), [(0x1234, 9)]),
            _pack_unit_v13(2, 0xAAA00002, 0x0602, (2200.0, 1200.0, -846.0), [(0x5678, 42)]),
            _pack_unit_v13(5, 0xAAA00003, 0x0605, (1950.0, 3100.0, -846.0), []),
        ]
        custom_tail = b'\xDE\xAD\xBE\xEF\x01\x02\x03\x04\xAA\x55\xAA\x55'
        played_save = _build_synthetic_egb(
            version=20,
            environment=0xE11F2425,
            next_uid=0x0606,
            units=player_units,
            max_slots=6,
            tail=custom_tail,
        )

        before = diagnose_egb_starters(played_save)
        for original, replacement in [(0xC8156BE2, 0xC2A9C48F), (UNIT_PORTAL_AIR, 1)]:
            wrong = donor.replace(struct.pack('>I', original), struct.pack('>I', replacement), 1)
            with self.assertRaises(ValueError):
                migrate_city_egb_starters(played_save, wrong)
        self.assertFalse(before['hasTelemetryTaxController'])
        self.assertEqual(len(before['missingCoreStarters']), len(CORE_CITY_STARTERS))
        self.assertEqual(len(before['missingPortalStarters']), len(PORTAL_CITY_STARTERS))

        migrated, report = migrate_city_egb_starters(played_save, donor, include_portals=True)
        self.assertTrue(report['changed'])
        self.assertEqual(report['injectedCount'], len(CORE_CITY_STARTERS) + len(PORTAL_CITY_STARTERS))

        after = diagnose_egb_starters(migrated)
        self.assertTrue(after['hasTelemetryTaxController'])
        self.assertEqual(after['missingCoreStarters'], [])
        self.assertEqual(after['missingPortalStarters'], [])
        self.assertTrue(after['uidCounterHealthy'])
        self.assertEqual(after['windDirectionBin_0x3136055A'], 90)
        self.assertEqual(after['simoleonsBin_0x37964372'], 50_000)
        self.assertTrue(migrated.endswith(custom_tail))

        # Verify bidirectional portal connections (Trading_City_Connection <-> 4 portals)
        parsed = parse_egb_layout(migrated)
        by_prop = {u['propId']: u for u in parsed['units']}
        for pid in (0xAAA00001, 0xAAA00002, 0xAAA00003):
            self.assertIn(pid, by_prop)
        hub = by_prop[UNIT_TRADING_CITY_CONN]
        portal_slots = [
            by_prop[UNIT_PORTAL_ROAD]['slot'],
            by_prop[UNIT_PORTAL_RAIL]['slot'],
            by_prop[UNIT_PORTAL_BOAT]['slot'],
            by_prop[UNIT_PORTAL_AIR]['slot'],
        ]
        self.assertEqual(hub['connections'], portal_slots)
        for p_id in (UNIT_PORTAL_ROAD, UNIT_PORTAL_RAIL, UNIT_PORTAL_BOAT, UNIT_PORTAL_AIR):
            self.assertEqual(by_prop[p_id]['connections'], [hub['slot']])

        # Second migration run must be a strict byte-identical no-op
        migrated_again, report_again = migrate_city_egb_starters(migrated, donor, include_portals=True)
        self.assertFalse(report_again['changed'])
        self.assertEqual(migrated_again, migrated)

    def test_ecosim_world_bounds_explains_2048m_culling_and_ecomap_overflow(self) -> None:
        stock = evaluate_ecosim_world_bounds((-1024.0, -1024.0), (1024.0, 1024.0), 512, (2048.0, 0.0))
        self.assertEqual(stock['mapUv'], [1.5, 0.5])
        self.assertEqual(stock['ecoCell'], [768, 256])
        self.assertFalse(stock['inEcoMapAndWholeCityZone'])
        self.assertFalse(stock['dataViewUnitBarVisible'])
        self.assertEqual(stock['dataViewOverlayHalfSpan'], [1024.0, 1024.0])

        expanded = evaluate_ecosim_world_bounds((-4096.0, -4096.0), (4096.0, 4096.0), 512, (2048.0, 0.0))
        self.assertEqual(expanded['mapUv'], [0.75, 0.5])
        self.assertEqual(expanded['ecoCell'], [384, 256])
        self.assertTrue(expanded['inEcoMapAndWholeCityZone'])
        self.assertTrue(expanded['dataViewUnitBarVisible'])
        self.assertEqual(expanded['dataViewOverlayHalfSpan'], [4096.0, 4096.0])

    def test_swarm_wind_arrows_bounds_expansion_and_exact_reversibility(self) -> None:
        raw_1024 = _build_synthetic_swarm_v4(1024.0)
        info_before = parse_swarm_dataview_bounds(raw_1024)
        self.assertEqual(info_before['windArrowsBlocks'], [(SWARM_DISTRIBUTE_TYPE, 3)])
        self.assertEqual(info_before['distributeItems'][3]['sourceSize'], 1024.0)
        self.assertEqual(info_before['mapResources'][0]['bounds'], [-1024.0, -1024.0, 1024.0, 1024.0])

        expanded, rep = expand_swarm_dataview_bounds(raw_1024, target_half_extent=4096.0)
        self.assertEqual(rep['patchedDistributeIndices'], [3])
        self.assertEqual(rep['patchedMapResources'], ['0x08DDA00C'])
        info_after = parse_swarm_dataview_bounds(expanded)
        self.assertEqual(info_after['distributeItems'][3]['sourceSize'], 4096.0)
        self.assertEqual(info_after['distributeItems'][0]['sourceSize'], 30.0)
        self.assertEqual(info_after['mapResources'][0]['bounds'], [-4096.0, -4096.0, 4096.0, 4096.0])

        restored, _ = expand_swarm_dataview_bounds(
            expanded, target_half_extent=1024.0, source_half_extent=4096.0
        )
        self.assertEqual(restored, raw_1024)


if __name__ == '__main__':
    unittest.main()

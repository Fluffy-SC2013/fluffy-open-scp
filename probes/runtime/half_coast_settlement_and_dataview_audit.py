"""Audit and migration helpers for Half Coast revenue settlement, DataView bounds, and portals.

Covers four coupled areas observed in 8192m single-city Half Coast testing:
1. Hourly R/C/I tax + tourism (Landmark / Casino / Amusement Park) settlement vs direct Trade /
   Maintenance Simoleons deltas, and lossless starter-unit migration for existing .egb saves.
2. cEcoSimulator WorldBounds (0x07E0AC05 in 00B1B104:40800200:622B9CD7 -> vtable +0xAC / +0xB0)
   clamping unit mapUV/cell coordinates and DataView overlays to [-1024..+1024] (2048m), with
   optional Unicorn x86 replay against SimCity.exe.
3. Swarm DataView visual effects (0xEA5118B0:40804300..40804302:622B9CD7, effect 0x14887404
   Wind Arrows DistributeComponent[3] + cMapResource[0..5]) emitter/map bounds expansion.
4. Shoreline dock placement (0x0C8EE89B / 0x0C8EE92F + shipping EcoPath 0xF2C46AA3 snap
   0x6AFE622F) and regional portal requirements for Municipal Airport & Airship Hangar.
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
from pathlib import Path
import struct
from typing import Any

# Economy resource bin IDs (verified from SimCity_Game.package :: 7CCC548C & RuleSet 622B9CD7)
BIN_SIMOLEONS = 0x37964372
BIN_INCOME = 0x107FCDCC
BIN_INCOME_SO_FAR = 0xE453FD89
BIN_EXPENSES = 0xED995A56
BIN_ADJUSTED_INCOME = 0xDEC2928E
BIN_ADJUSTED_EXPENSES = 0x6DB13D98
BIN_INCOME_LANDMARKS = 0x50A5873F
BIN_INCOME_LANDMARKS_TOTAL = 0xDA3D3577
BIN_INCOME_CASINOS = 0x4E1450B0
BIN_INCOME_CASINOS_TOTAL = 0x77C12E8E
BIN_AMUSEMENT_PROFIT_TODAY = 0x6FFC3AF8
BIN_AMUSEMENT_PROFIT_YESTERDAY = 0xA6B9774F
BIN_WIND_DIRECTION = 0x3136055A
BIN_CLOCK_HOUR_30TICKS = 0xD5A08F93
BIN_CLOCK_DAY_720TICKS = 0x12952639
BIN_CITY_SITE_UID = 0x29BFE583

# Stock Cape Trinity East (08068AED:DACB5A49:031BDB87) precreated city units
UNIT_DEFAULT_0 = 0xE9708DA6
UNIT_TELEMETRY = 0x484E6E46
UNIT_CITY_BOX = 0xEAD38A03
UNIT_MAP_HANDLER = 0xFDC12539
UNIT_REGION_HELPER = 0xF9CB4467
UNIT_THE_REGION = 0xC557A5D1
UNIT_TRADING_CITY_CONN = 0x4109A3CD
UNIT_PORTAL_ROAD = 0xA70FD2CA
UNIT_PORTAL_RAIL = 0xA30B4F58
UNIT_PORTAL_BOAT = 0xB9426ECA
UNIT_PORTAL_AIR = 0xC069767C
UNIT_BOUNDARY_MARKER = 0x9085E5AC

CORE_CITY_STARTERS: tuple[int, ...] = (
    UNIT_DEFAULT_0,
    UNIT_TELEMETRY,
    UNIT_CITY_BOX,
    UNIT_MAP_HANDLER,
    UNIT_BOUNDARY_MARKER,
)

PORTAL_CITY_STARTERS: tuple[int, ...] = (
    UNIT_REGION_HELPER,
    UNIT_THE_REGION,
    UNIT_TRADING_CITY_CONN,
    UNIT_PORTAL_ROAD,
    UNIT_PORTAL_RAIL,
    UNIT_PORTAL_BOAT,
    UNIT_PORTAL_AIR,
)

# Cape Trinity donor slots for single-city site 1026 (excludes neighbor-city cluster 20..23)
DONOR_STARTER_SLOTS_CORE: tuple[int, ...] = (0, 1, 2, 8, 25)
DONOR_STARTER_SLOTS_PORTALS: tuple[int, ...] = (11, 12, 15, 16, 17, 18, 19)

# Default Half Coast 8192m world placements for relocated portals (coast X=0, highway X=2048)
HALF_COAST_PORTAL_POSITIONS: dict[int, tuple[float, float, float]] = {
    0: (0.0, 0.0, 0.0),              # DefaultUnits[0] (0xE9708DA6)
    1: (0.0, 0.0, 0.0),              # Telemetry (0x484E6E46)
    2: (0.0, 0.0, -846.0),           # CityBox (0xEAD38A03, site 1026)
    8: (0.0, 0.0, -200.0),           # Map Handler (0xFDC12539)
    11: (0.0, -4000.0, -55.3),       # Region helper (0xF9CB4467)
    12: (0.0, 4000.0, -55.3),        # The Region (0xC557A5D1)
    15: (2048.0, 0.0, 244.7),        # Trading_City_Connection (0x4109A3CD)
    16: (2048.0, -4032.0, -846.0),   # Road Portal on southern highway entry (0xA70FD2CA)
    17: (2112.0, -4032.0, -846.0),   # Rail Portal corridor (0xA30B4F58)
    18: (-1024.0, 0.0, -870.0),      # Boat Portal in western sea (0xB9426ECA)
    19: (2048.0, 3800.0, -155.3),    # Air Portal "Region by Air" (0xC069767C)
    25: (1600.0, -1856.0, -846.0),   # Boundary exemption unit (0x9085E5AC)
}

SWARM_WIND_ARROWS_EFFECT = 0x14887404
SWARM_DISTRIBUTE_TYPE = 13
SWARM_MAP_RESOURCE_TYPE = 0
PROP_ECOSIM_WORLD_BOUNDS = 0x07E0AC05

# SimCity.exe (base 0x400000) remaining 2048m / +/-1024m DataView & placement sites
EXE_BASE = 0x400000
EXE_AUDIT_SITES: tuple[dict[str, Any], ...] = (
    {
        'id': 'ecosim_world_bounds_loader',
        'va': 0x5E90B9,
        'expectedBytesHex': '6805ace007',  # push 0x07E0AC05
        'subsystem': 'cEcoSimulator::Init WorldBounds (vtable +0xAC 0x5E4390 / +0xB0 0x5E43A0)',
        'impact': (
            'Loads [-1024..+1024] exclusively from 00B1B104:40800200:622B9CD7 (ebp), ignoring '
            'CityEnvironment (ebx=[0xE4FFC4]); clamps cEcoUnit::UpdateMapPosition (0x61D590), '
            'DataView quads/contours/bars (0x8178E3, 0x824DBD, 0x830863, 0x84659E), and '
            'placement boundary checks (0x7B0222) to 2048m.'
        ),
    },
    {
        'id': 'dataview_unit_bar_cull',
        'va': 0x846583,
        'expectedBytesHex': '3dace58590',  # cmp eax, 0x9085E5AC (followed by 0xEAD38A03 & +0xAC cull)
        'subsystem': 'DataView building bar / icon culler',
        'impact': 'Skips all units outside cEcoSimulator::GetWorldBounds() (+0xAC) except 0x9085E5AC/0xEAD38A03.',
    },
    {
        'id': 'wind_shader_origin_fallback_a',
        'va': 0x8173F2,
        'expectedBytesHex': 'ec29d200',    # operand [0xD229EC] = -1024.0f (at +4 of movss)
        'vaOperandOffset': 4,
        'subsystem': 'Wind field texture world-origin binder A (param 0x206)',
        'impact': 'Falls back to [0xD229EC] = -1024.0f when [terrain + 0x27990] == 0.',
    },
    {
        'id': 'wind_shader_origin_fallback_b',
        'va': 0x817525,
        'expectedBytesHex': 'ec29d200',    # operand [0xD229EC] = -1024.0f (at +4 of movss)
        'vaOperandOffset': 4,
        'subsystem': 'Wind field texture world-origin binder B (param 0x206)',
        'impact': 'Falls back to [0xD229EC] = -1024.0f when [terrain + 0x27990] == 0.',
    },
    {
        'id': 'unit_zones_disc_pos_a',
        'va': 0x833D89,
        'expectedBytesHex': 'fc37d000',    # [0xD037FC] = +1024.0f (fld dword ptr [0xD037FC])
        'vaOperandOffset': 2,
        'subsystem': 'UnitZones radial service coverage disc projection (+1024.0f)',
        'impact': 'Clips/scales service radius overlay rings to +/-1024m.',
    },
    {
        'id': 'unit_zones_disc_neg_a',
        'va': 0x833D9E,
        'expectedBytesHex': 'ec29d200',    # [0xD229EC] = -1024.0f (fld dword ptr [0xD229EC])
        'vaOperandOffset': 2,
        'subsystem': 'UnitZones radial service coverage disc projection (-1024.0f)',
        'impact': 'Clips/scales service radius overlay rings to +/-1024m.',
    },
    {
        'id': 'shoreline_snap_prop_loader',
        'va': 0x7A03E0,
        'expectedBytesHex': '689be88e0c',  # push 0x0C8EE89B
        'subsystem': 'Shoreline dock snap flag (0x200) & water reach (0x0C8EE92F @ 0x7A0449)',
        'impact': 'Sets placement flag 0x200 tested at 0x7A62A2 (reject code 0x0B when shoreline/bounds fail).',
    },
)


def simulate_hourly_budget_settlement(
    *,
    simoleons: int,
    rci_tax_income: int,
    landmark_income: int,
    casino_income: int,
    amusement_gate_ride_today: int,
    hourly_expenses: int,
    direct_trade_exports: int = 0,
    direct_plop_maintenance: int = 0,
    has_telemetry_unit: bool = True,
    is_midnight_day_rollover: bool = False,
) -> dict[str, Any]:
    """Model one Sim-Hour (0xD5A08F93 = 30 ticks) of GlassBox budget & direct Simoleons rules.

    Mirrors:
    - Direct Simoleons bin deltas: Trade Depot/Port exports (+Simoleons) and ploppable maintenance (-Simoleons).
    - Telemetry (0x484E6E46) UnitRules 0x13F4AF41..0x13BAC3EC: R/C/I WithTaxes -> Income (0x107FCDCC).
    - Landmark (0x59BC6274->0x8DC38C00) & Casino (0xA9E1FF45->0x56EB692B): tourism bins -> Income (0x107FCDCC).
    - Amusement Park (0x1673ECCA / 0x69A68840): accumulates in local AmusementParkProfit_Today (0x6FFC3AF8)
      and rolls over on the 720-tick day clock (0x12952639), not hourly Budget GlobalRule 0x12082F46.
    - Budget (0x1C75043F) GlobalRule chain 0x12082F46 -> 0x7C910091 -> 0x7094D9A7 -> 0xD11C328B ->
      0xC974BE8C -> 0xC8D0B57C: AdjustedIncome = max(0, Income - Expenses), AdjustedExpenses = max(0, Expenses - Income).
    """
    applied_rci_tax = rci_tax_income if has_telemetry_unit else 0
    hourly_income_bin = applied_rci_tax + landmark_income + casino_income
    adjusted_income = max(0, hourly_income_bin - hourly_expenses)
    adjusted_expenses = max(0, hourly_expenses - hourly_income_bin)

    after_direct = simoleons + direct_trade_exports - direct_plop_maintenance
    after_budget = after_direct + adjusted_income - adjusted_expenses
    amusement_yesterday = amusement_gate_ride_today if is_midnight_day_rollover else 0

    return {
        'hasTelemetryUnit': has_telemetry_unit,
        'appliedRciTaxToIncomeBin': applied_rci_tax,
        'uiDisplayedLandmarkIncome': landmark_income,
        'uiDisplayedCasinoIncome': casino_income,
        'uiDisplayedAmusementProfitToday': amusement_gate_ride_today,
        'amusementRolledToYesterday': amusement_yesterday,
        'hourlyIncomeBin': hourly_income_bin,
        'hourlyExpensesBin': hourly_expenses,
        'adjustedIncome': adjusted_income,
        'adjustedExpenses': adjusted_expenses,
        'directTradeDelta': direct_trade_exports,
        'directMaintenanceDelta': -direct_plop_maintenance,
        'simoleonsBefore': simoleons,
        'simoleonsAfter': after_budget,
        'netHourlyBudgetDelta': adjusted_income - adjusted_expenses,
    }


def evaluate_ecosim_world_bounds(
    world_bounds_min_xy: tuple[float, float],
    world_bounds_max_xy: tuple[float, float],
    eco_grid_side: int,
    sample_xy: tuple[float, float],
    unit_prop_id: int = 0,
) -> dict[str, Any]:
    """Model SimCity.exe cEcoUnit::UpdateMapPosition (0x61D560) and DataView cull (0x846580)."""
    min_x, min_y = world_bounds_min_xy
    max_x, max_y = world_bounds_max_xy
    if not (max_x > min_x and max_y > min_y and eco_grid_side > 0):
        raise ValueError('invalid world bounds or eco_grid_side')
    x, y = sample_xy
    uv_x = (x - min_x) / (max_x - min_x)
    uv_y = (y - min_y) / (max_y - min_y)
    import math
    cell_x = math.floor(uv_x * eco_grid_side)
    cell_y = math.floor(uv_y * eco_grid_side)
    in_ecomap = (0 <= cell_x < eco_grid_side) and (0 <= cell_y < eco_grid_side)
    exempt = unit_prop_id in (UNIT_BOUNDARY_MARKER, UNIT_CITY_BOX)
    in_world_bounds = (min_x <= x <= max_x) and (min_y <= y <= max_y)
    dataview_visible = exempt or in_world_bounds
    overlay_half_span_xy = ((max_x - min_x) * 0.5, (max_y - min_y) * 0.5)
    return {
        'mapUv': [uv_x, uv_y],
        'ecoCell': [cell_x, cell_y],
        'inEcoMapAndWholeCityZone': in_ecomap,
        'inWorldBounds': in_world_bounds,
        'dataViewUnitBarVisible': dataview_visible,
        'dataViewOverlayHalfSpan': [overlay_half_span_xy[0], overlay_half_span_xy[1]],
    }


class _BeReader:
    def __init__(self, data: bytes, pos: int = 0) -> None:
        self.data = data
        self.pos = pos

    def take(self, n: int) -> bytes:
        end = self.pos + n
        if n < 0 or end > len(self.data):
            raise ValueError(f'truncated EGB/Swarm stream at {self.pos} (+{n} > {len(self.data)})')
        out = self.data[self.pos:end]
        self.pos = end
        return out

    def u8(self) -> int:
        return self.take(1)[0]

    def u16(self) -> int:
        return struct.unpack('>H', self.take(2))[0]

    def u32(self) -> int:
        return struct.unpack('>I', self.take(4))[0]

    def i32(self) -> int:
        return struct.unpack('>i', self.take(4))[0]

    def f32(self) -> float:
        return struct.unpack('>f', self.take(4))[0]

    def slots(self, limit: int = 1_000_000) -> tuple[int, set[int]]:
        count = self.u32()
        free_n = self.u32()
        if count > limit or free_n > count:
            raise ValueError(f'invalid slot header ({count}, {free_n}) at {self.pos - 8}')
        free: set[int] = set()
        for _ in range(free_n):
            s = self.u32()
            if s >= count or s in free:
                raise ValueError(f'invalid free slot {s} at {self.pos - 4}')
            free.add(s)
        return count, free


def parse_egb_layout(raw: bytes) -> dict[str, Any]:
    """Structurally parse a decompressed retail EcoGame (.egb) v17/v18/v20 snapshot."""
    r = _BeReader(raw)
    version = r.u32()
    if version not in (17, 18, 20):
        raise ValueError(f'unsupported EcoGame version {version}')
    r.take(8)  # game_id, scripts_version
    addons = r.u32()
    if addons > 256:
        raise ValueError('too many addons')
    r.take(addons * 8)
    env_offset = r.pos
    environment = r.u32()
    skills = r.u32()
    if skills > 16384:
        raise ValueError('too many skills')
    r.take(skills * 8)
    ticks_offset = r.pos
    ticks = r.u32()
    next_uid_offset = r.pos
    next_uid = r.u32()
    if version <= 18:
        if r.u32() != 0:
            raise ValueError('unsupported non-empty v17/v18 skill-state extension')

    maps_start = r.pos
    map_count = r.u32()
    map_version = r.u32()
    if map_count > 1024 or map_version not in (3, 4):
        raise ValueError(f'unsupported EcoMap table ({map_count}, v{map_version})')
    maps_meta: list[dict[str, int]] = []
    for _ in range(map_count):
        mid = r.u32()
        cells = r.u32()
        side = int(cells ** 0.5)
        if side <= 0 or side * side != cells:
            raise ValueError(f'non-square EcoMap 0x{mid:08X} ({cells})')
        r.take(cells * 4)
        r.take(8 if map_version == 4 else 4)
        maps_meta.append({'id': mid, 'side': side})

    units_table_start = r.pos
    unit_count = r.u32()
    max_slots = r.u32()
    unit_version = r.u32()
    if unit_count > max_slots or max_slots > 1_000_000 or unit_version != 13:
        raise ValueError(f'unsupported unit table ({unit_count}/{max_slots}, v{unit_version})')

    used_slots: set[int] = set()
    units: list[dict[str, Any]] = []
    for _ in range(unit_count):
        rec_start = r.pos
        slot = r.u32()
        if slot >= max_slots or slot in used_slots:
            raise ValueError(f'invalid or duplicate unit slot {slot}')
        used_slots.add(slot)
        prop_id = r.u32()
        uid = r.u32()
        gfx_group = r.u32()
        gfx_state = r.u32()
        map_uv_offset = r.pos
        map_u = r.f32()
        map_v = r.f32()
        tflags_offset = r.pos
        tflags = r.u16()
        if tflags & ~0x0F:
            raise ValueError(f'unsupported unit transform flags 0x{tflags:04X}')
        scale = r.f32() if (tflags & 1) else 1.0
        if tflags & 2:
            r.take(36)
        pos_offset = r.pos if (tflags & 4) else None
        position = (r.f32(), r.f32(), r.f32()) if (tflags & 4) else (0.0, 0.0, 0.0)
        after_transform_offset = r.pos
        r.take(16)  # control flags (8), zone (4), creation tick (4)
        nbins = r.u32()
        if nbins > 16383:
            raise ValueError(f'unit bin count {nbins} exceeds limit')
        bins_offset = r.pos
        unit_bins: list[tuple[int, int]] = []
        for _ in range(nbins):
            unit_bins.append((r.u32(), r.i32()))
        conns_count_offset = r.pos
        nconns = r.u32()
        if nconns > max_slots:
            raise ValueError(f'unit connected count {nconns} exceeds max_slots {max_slots}')
        conns = [r.u32() for _ in range(nconns)]
        rec_end = r.pos
        units.append({
            'slot': slot,
            'propId': prop_id,
            'uid': uid,
            'graphicsGroup': gfx_group,
            'graphicsState': gfx_state,
            'mapUv': (map_u, map_v),
            'transformFlags': tflags,
            'scale': scale,
            'position': position,
            'bins': unit_bins,
            'connections': conns,
            'recordStart': rec_start,
            'recordEnd': rec_end,
            'mapUvOffset': map_uv_offset,
            'transformFlagsOffset': tflags_offset,
            'posOffset': pos_offset,
            'afterTransformOffset': after_transform_offset,
            'binsOffset': bins_offset,
            'connsCountOffset': conns_count_offset,
        })
    units_table_end = r.pos

    # Validate EcoPathSet v6
    path_ver = r.u32()
    if path_ver != 6:
        raise ValueError(f'unsupported EcoPathSet version {path_ver}')
    pt_n, _ = r.slots()
    r.take(pt_n * 12)
    tg_n, _ = r.slots()
    r.take(tg_n * 12)
    seg_n, seg_free = r.slots()
    r.take((seg_n - len(seg_free)) * 28)
    pt_meta = r.u32()
    if pt_meta != pt_n:
        raise ValueError('path point metadata count mismatch')
    r.take(pt_meta * 16)
    path_n, path_free = r.slots()
    path_entries: list[int] = []
    for i in range(path_n):
        if i in path_free:
            continue
        path_entries.append(r.u32())
        r.take(20)
    grp_n, grp_free = r.slots()
    r.take((grp_n - len(grp_free)) * 24)
    paths_end = r.pos

    # Optional ZoneTable + GlobalBins when present (write_state v20 test stubs may stop after paths)
    global_bins: dict[int, int] = {}
    global_flags = None
    if r.pos < len(raw):
        z_count = r.u32()
        z_max = r.u32()
        z_ver = r.u32()
        if z_count > z_max or z_ver > 3:
            raise ValueError(f'unsupported EcoGame zone table ({z_count}/{z_max}, v{z_ver})')
        for _ in range(z_count):
            r.u32()  # slot
            r.u32()  # zone entry ID
            cspans = r.u32()
            r.take(cspans * 12)
            pslots = r.u32()
            r.take(pslots * 8)
            pspans, _ = r.slots()
            r.take(pspans * 12)
            if z_ver > 1:
                r.u32()
            if z_ver == 3:
                zbins = r.u32()
                r.take(zbins * 8 + 8)
        if r.pos < len(raw):
            gb_count = r.u32()
            if gb_count > 65535:
                raise ValueError(f'global bin count {gb_count} exceeds limit')
            for _ in range(gb_count):
                bid = r.u32()
                bval = r.i32()
                global_bins[bid] = bval
            global_flags = int.from_bytes(raw[r.pos:r.pos + 8], 'big')
            r.take(8)  # global control flags

    return {
        'version': version,
        'environment': environment,
        'environmentOffset': env_offset,
        'ticks': ticks,
        'ticksOffset': ticks_offset,
        'nextUid': next_uid,
        'nextUidOffset': next_uid_offset,
        'mapsStart': maps_start,
        'maps': maps_meta,
        'unitsTableStart': units_table_start,
        'unitsTableEnd': units_table_end,
        'unitCount': unit_count,
        'maxSlots': max_slots,
        'units': units,
        'pathEntries': path_entries,
        'pathsEnd': paths_end,
        'globalBins': global_bins,
        'globalFlags': global_flags,
        'tailRemainingBytes': len(raw) - r.pos,
    }


def diagnose_egb_starters(raw: bytes) -> dict[str, Any]:
    """Check a decompressed city .egb for tax/simulation controllers, portals, and shipping lanes."""
    layout = parse_egb_layout(raw)
    by_prop: dict[int, list[int]] = {}
    max_uid = 0
    for u in layout['units']:
        by_prop.setdefault(u['propId'], []).append(u['slot'])
        if u['uid'] > max_uid:
            max_uid = u['uid']

    missing_core = [f'0x{p:08X}' for p in CORE_CITY_STARTERS if p not in by_prop]
    missing_portals = [f'0x{p:08X}' for p in PORTAL_CITY_STARTERS if p not in by_prop]
    has_ferry_shipping_lane = 0xF2C46AA3 in layout['pathEntries']

    return {
        'version': layout['version'],
        'environment': f"0x{layout['environment']:08X}",
        'ecoMapSide': layout['maps'][0]['side'] if layout['maps'] else 0,
        'unitCount': layout['unitCount'],
        'maxSlots': layout['maxSlots'],
        'nextUid': layout['nextUid'],
        'maxExistingUnitUid': max_uid,
        'uidCounterHealthy': layout['nextUid'] > max_uid or layout['unitCount'] == 0,
        'hasTelemetryTaxController': UNIT_TELEMETRY in by_prop,
        'missingCoreStarters': missing_core,
        'missingPortalStarters': missing_portals,
        'hasFerryShippingPath_0xF2C46AA3': has_ferry_shipping_lane,
        'hourClockBin_0xD5A08F93': layout['globalBins'].get(BIN_CLOCK_HOUR_30TICKS),
        'windDirectionBin_0x3136055A': layout['globalBins'].get(BIN_WIND_DIRECTION),
        'simoleonsBin_0x37964372': layout['globalBins'].get(BIN_SIMOLEONS),
    }


def _rewrite_donor_unit_record(
    donor_raw: bytes,
    unit_info: dict[str, Any],
    *,
    new_slot: int,
    new_uid: int,
    new_pos: tuple[float, float, float] | None,
    world_half_extent: float,
    slot_remap: dict[int, int],
) -> bytes:
    """Rebuild one serialized cEcoUnit v13 record with remapped slot, UID, position, and connections."""
    rec = donor_raw[unit_info['recordStart']:unit_info['recordEnd']]
    base = unit_info['recordStart']

    # Header: slot(4), prop_id(4), uid(4), gfx_group(4), gfx_state(4), map_uv(8) = 28 bytes
    pos = new_pos if new_pos is not None else unit_info['position']
    span = world_half_extent * 2.0
    map_u = (pos[0] + world_half_extent) / span
    map_v = (pos[1] + world_half_extent) / span

    out = bytearray()
    out.extend(struct.pack(
        '>5I2f',
        new_slot,
        unit_info['propId'],
        new_uid,
        unit_info['graphicsGroup'],
        unit_info['graphicsState'],
        map_u,
        map_v,
    ))

    old_tflags = unit_info['transformFlags']
    has_pos = pos != (0.0, 0.0, 0.0)
    new_tflags = (old_tflags & ~4) | (4 if has_pos else 0)
    out.extend(struct.pack('>H', new_tflags))

    cursor = 30  # right after tflags (28 + 2)
    if old_tflags & 1:
        out.extend(rec[cursor:cursor + 4])
        cursor += 4
    if old_tflags & 2:
        out.extend(rec[cursor:cursor + 36])
        cursor += 36
    if old_tflags & 4:
        cursor += 12
    if has_pos:
        out.extend(struct.pack('>3f', pos[0], pos[1], pos[2]))

    after_rel = unit_info['afterTransformOffset'] - base
    conns_rel = unit_info['connsCountOffset'] - base
    if cursor != after_rel:
        raise ValueError('internal unit transform slice mismatch')

    # Preserve control flags, zone (-1 for global/portal starters), creation tick, and all unit bins
    out.extend(rec[after_rel:conns_rel])

    remapped_conns = [slot_remap[c] for c in unit_info['connections'] if c in slot_remap]
    out.extend(struct.pack('>I', len(remapped_conns)))
    for target_slot in remapped_conns:
        out.extend(struct.pack('>I', target_slot))
    return bytes(out)


def migrate_city_egb_starters(
    target_raw: bytes,
    donor_raw: bytes,
    *,
    include_portals: bool = True,
    world_half_extent: float = 4096.0,
) -> tuple[bytes, dict[str, Any]]:
    """Idempotently inject missing Cape Trinity starter/portal units into an existing city .egb.

    Preserves 100% of existing player-built units, EcoMaps, EcoPathSet, Zones, GlobalBins, and
    post-GlobalBins runtime tail. Safe to run on both empty and played (e.g. 421-unit) saves.
    """
    target = parse_egb_layout(target_raw)
    donor = parse_egb_layout(donor_raw)
    donor_by_slot = {u['slot']: u for u in donor['units']}
    if donor['environment'] != 0xC8156BE2 or donor['version'] != 17:
        raise ValueError('expected Cape Trinity city v17 donor')
    if target['environment'] != 0xE11F2425:
        raise ValueError('expected Half Coast city target')

    wanted_donor_slots = list(DONOR_STARTER_SLOTS_CORE)
    if include_portals:
        wanted_donor_slots.extend(DONOR_STARTER_SLOTS_PORTALS)
    expected = dict(zip(DONOR_STARTER_SLOTS_CORE + DONOR_STARTER_SLOTS_PORTALS,
                        CORE_CITY_STARTERS + PORTAL_CITY_STARTERS, strict=True))
    for slot in wanted_donor_slots:
        unit = donor_by_slot.get(slot)
        if not unit or unit['propId'] != expected[slot]:
            raise ValueError(f'unexpected donor identity at slot {slot}')
        links = [16, 17, 18, 19] if slot == 15 else [15] if slot in (16, 17, 18, 19) else []
        if sorted(unit['connections']) != links:
            raise ValueError(f'unexpected donor connections at slot {slot}')

    existing_props = {u['propId']: u['slot'] for u in target['units']}
    used_slots = {u['slot'] for u in target['units']}
    def check_graph(layout):
        for slot in wanted_donor_slots:
            matches = [u for u in layout['units'] if u['propId'] == expected[slot]]
            links = sorted(slot_remap[i] for i in donor_by_slot[slot]['connections'])
            if len(matches) != 1 or sorted(matches[0]['connections']) != links:
                raise ValueError(f'incomplete or ambiguous starter graph at donor slot {slot}')

    # Select donor units whose propId is not already present in the target city
    to_inject: list[int] = []
    slot_remap: dict[int, int] = {}
    for dslot in wanted_donor_slots:
        du = donor_by_slot.get(dslot)
        if du is None:
            raise ValueError(f'donor bootstrap is missing expected starter slot {dslot}')
        if du['propId'] in existing_props:
            slot_remap[dslot] = existing_props[du['propId']]
        else:
            to_inject.append(dslot)

    if not to_inject:
        check_graph(target)
        return target_raw, {
            'changed': False,
            'injectedCount': 0,
            'injectedUnits': [],
            'unitCountAfter': target['unitCount'],
            'maxSlotsAfter': target['maxSlots'],
            'nextUidAfter': target['nextUid'],
        }

    # Allocate lowest available free slots first, extending max_slots only as needed
    next_free_candidate = 0
    for dslot in to_inject:
        while next_free_candidate in used_slots:
            next_free_candidate += 1
        slot_remap[dslot] = next_free_candidate
        used_slots.add(next_free_candidate)

    new_max_slots = max(target['maxSlots'], max(used_slots) + 1)
    max_existing_uid = max((u['uid'] for u in target['units']), default=0x03FF)
    next_uid = max(target['nextUid'], max_existing_uid + 1, 0x0400)

    injected_records: list[tuple[int, bytes, dict[str, Any]]] = []
    for dslot in to_inject:
        du = donor_by_slot[dslot]
        assigned_slot = slot_remap[dslot]
        assigned_uid = next_uid
        next_uid += 1
        new_pos = HALF_COAST_PORTAL_POSITIONS.get(dslot, du['position'])
        rec_bytes = _rewrite_donor_unit_record(
            donor_raw,
            du,
            new_slot=assigned_slot,
            new_uid=assigned_uid,
            new_pos=new_pos,
            world_half_extent=world_half_extent,
            slot_remap=slot_remap,
        )
        injected_records.append((assigned_slot, rec_bytes, {
            'donorSlot': dslot,
            'assignedSlot': assigned_slot,
            'propId': f"0x{du['propId']:08X}",
            'assignedUid': assigned_uid,
            'position': list(new_pos),
        }))

    # Merge existing raw unit records + injected records sorted by slot
    merged_records: list[tuple[int, bytes]] = [
        (u['slot'], target_raw[u['recordStart']:u['recordEnd']]) for u in target['units']
    ]
    for slot_id, rec_bytes, _ in injected_records:
        merged_records.append((slot_id, rec_bytes))
    merged_records.sort(key=lambda item: item[0])

    out = bytearray(target_raw[:target['unitsTableStart']])
    ns_off = target['nextUidOffset']
    out[ns_off:ns_off + 4] = struct.pack('>I', next_uid)

    out.extend(struct.pack('>3I', len(merged_records), new_max_slots, 13))
    for _, rec_bytes in merged_records:
        out.extend(rec_bytes)
    out.extend(target_raw[target['unitsTableEnd']:])

    result_bytes = bytes(out)
    verified = parse_egb_layout(result_bytes)
    check_graph(verified)
    if verified['unitCount'] != len(merged_records) or verified['nextUid'] != next_uid:
        raise ValueError('migrated EGB failed structural readback')

    return result_bytes, {
        'changed': True,
        'injectedCount': len(injected_records),
        'injectedUnits': [meta for _, _, meta in injected_records],
        'unitCountAfter': verified['unitCount'],
        'maxSlotsAfter': verified['maxSlots'],
        'nextUidAfter': verified['nextUid'],
    }


def parse_swarm_dataview_bounds(raw: bytes) -> dict[str, Any]:
    """Structurally locate Wind Arrows (0x14887404) Distribute[3] and cMapResource[0..5] in 0xEA5118B0."""
    r = _BeReader(raw)
    ver = r.u16()
    if ver != 4:
        raise ValueError(f'unsupported Swarm collection version {ver}')

    def read_sections() -> list[dict[str, int]]:
        secs: list[dict[str, int]] = []
        while True:
            tc = r.u16()
            if tc == 0xFFFF:
                break
            sver = r.u16()
            sz = r.u32()
            cnt = r.u32()
            if sz < 4:
                raise ValueError('invalid Swarm section size')
            poff = r.pos
            psize = sz - 4
            r.take(psize)
            secs.append({
                'typeCode': tc,
                'version': sver,
                'count': cnt,
                'payloadOffset': poff,
                'payloadSize': psize,
            })
        return secs

    components = read_sections()
    resources = read_sections()
    vis_ver = r.u16()
    vis_cnt = r.u32()
    visuals: list[list[tuple[int, int]]] = []
    for _ in range(vis_cnt):
        r.u32()  # flags
        r.take(8 + 8 + 4 + 1)
        lod_n = r.u32()
        r.take(lod_n * 4 + 16)
        blk_n = r.u32()
        blocks: list[tuple[int, int]] = []
        for _ in range(blk_n):
            btc = r.u8()
            r.u32()  # block flags
            r.take(2 + 4 + 36 + 12 + 2)
            sc_n = r.u32()
            r.take(sc_n * 12 + 40)
            cidx = r.i32()
            blocks.append((btc, cidx))
        visuals.append(blocks)

    exports: dict[int, int] = {}
    while True:
        idx = r.u32()
        if idx == 0xFFFFFFFF:
            break
        r.u32()  # group
        nhash = r.u32()
        if (idx & 0x7F000000) != 0x7F000000:
            exports[nhash] = idx

    r.u32()
    imp_n = r.u32()
    r.take(imp_n * 8)
    if r.pos != len(raw):
        raise ValueError(f'trailing Swarm data at {r.pos} != {len(raw)}')

    # Parse DistributeComponent v5 (type_code == 13) byte-aligned across all items
    distribute_items: list[dict[str, Any]] = []
    comp13 = next((s for s in components if s['typeCode'] == SWARM_DISTRIBUTE_TYPE), None)
    if comp13 is not None:
        if comp13['version'] != 5:
            raise ValueError(f"unsupported DistributeComponent version {comp13['version']}")
        dr = _BeReader(raw, comp13['payloadOffset'])
        dend = comp13['payloadOffset'] + comp13['payloadSize']
        for i in range(comp13['count']):
            dflags = dr.u32()
            density = dr.u32()
            cidx = dr.i32()
            ctype = dr.u8()
            dr.u32()  # source id
            dr.u8()   # source kind
            ssize_offset = dr.pos
            ssize = dr.f32()
            dr.take(2 + 4 + 36 + 12)
            sc_n = dr.u32()
            dr.take(sc_n * 4 + 4)
            for _ in range(3):
                rn = dr.u32()
                dr.take(rn * 4)
            dr.take(24)
            cn = dr.u32()
            dr.take(cn * 12 + 12)
            an = dr.u32()
            dr.take(an * 4 + 4)
            surf_n = dr.u32()
            for _ in range(surf_n):
                dr.take(40)
                sn = dr.u32()
                dr.take(sn * 12)
            emit_map_group = dr.u32()
            emit_map_inst = dr.u32()
            dr.take(83 - 8)
            distribute_items.append({
                'index': i,
                'flags': dflags,
                'density': density,
                'childType': ctype,
                'childIndex': cidx,
                'sourceSize': ssize,
                'sourceSizeOffset': ssize_offset,
                'emitMapGroup': emit_map_group,
                'emitMapInstance': emit_map_inst,
            })
        if dr.pos != dend:
            raise ValueError(f'DistributeComponent v5 end mismatch {dr.pos} != {dend}')

    # Parse Swarm::cMapResource v0 (resource type_code == 0, stride 135 bytes)
    map_resources: list[dict[str, Any]] = []
    res0 = next((s for s in resources if s['typeCode'] == SWARM_MAP_RESOURCE_TYPE), None)
    if res0 is not None:
        if res0['version'] != 0 or res0['payloadSize'] != res0['count'] * 135:
            raise ValueError('unsupported Swarm cMapResource layout')
        for i in range(res0['count']):
            base = res0['payloadOffset'] + i * 135
            mgroup, minst = struct.unpack_from('>II', raw, base)
            bounds_off = base + 21
            bmin_x, bmin_y, bmax_x, bmax_y = struct.unpack_from('>4f', raw, bounds_off)
            map_resources.append({
                'index': i,
                'mapGroup': mgroup,
                'mapInstance': minst,
                'boundsOffset': bounds_off,
                'bounds': [bmin_x, bmin_y, bmax_x, bmax_y],
            })

    wind_eff_idx = exports.get(SWARM_WIND_ARROWS_EFFECT)
    wind_blocks = visuals[wind_eff_idx] if wind_eff_idx is not None else []

    return {
        'visualVersion': vis_ver,
        'windArrowsEffectIndex': wind_eff_idx,
        'windArrowsBlocks': wind_blocks,
        'distributeItems': distribute_items,
        'mapResources': map_resources,
    }


def expand_swarm_dataview_bounds(
    raw: bytes,
    *,
    target_half_extent: float = 4096.0,
    source_half_extent: float = 1024.0,
) -> tuple[bytes, dict[str, Any]]:
    """Expand +/-source_half_extent Swarm Distribute & cMapResource DataView bounds to +/-target_half_extent."""
    parsed = parse_swarm_dataview_bounds(raw)
    out = bytearray(raw)
    patched_distribute: list[int] = []
    patched_maps: list[str] = []

    for item in parsed['distributeItems']:
        if abs(item['sourceSize'] - source_half_extent) < 1e-3:
            off = item['sourceSizeOffset']
            out[off:off + 4] = struct.pack('>f', target_half_extent)
            patched_distribute.append(item['index'])

    expected_box = [-source_half_extent, -source_half_extent, source_half_extent, source_half_extent]
    new_box = struct.pack(
        '>4f',
        -target_half_extent,
        -target_half_extent,
        target_half_extent,
        target_half_extent,
    )
    for mr in parsed['mapResources']:
        if all(abs(a - b) < 1e-3 for a, b in zip(mr['bounds'], expected_box)):
            off = mr['boundsOffset']
            out[off:off + 16] = new_box
            patched_maps.append(f"0x{mr['mapInstance']:08X}")

    result = bytes(out)
    recheck = parse_swarm_dataview_bounds(result)
    for idx in patched_distribute:
        if abs(recheck['distributeItems'][idx]['sourceSize'] - target_half_extent) > 1e-3:
            raise ValueError('Swarm Distribute readback mismatch')

    return result, {
        'patchedDistributeIndices': patched_distribute,
        'patchedMapResources': patched_maps,
        'targetHalfExtent': target_half_extent,
    }


def audit_exe_sites(exe_image: bytes, *, is_memory_mapped: bool = False, pe_path: Path | None = None) -> list[dict[str, Any]]:
    """Verify expected x86 instruction/operand bytes at all remaining 2048m DataView & dock sites."""
    if not is_memory_mapped and pe_path is not None:
        import pefile
        pe = pefile.PE(str(pe_path), fast_load=True)
        mapped = pe.get_memory_mapped_image()
    else:
        mapped = exe_image

    results: list[dict[str, Any]] = []
    for site in EXE_AUDIT_SITES:
        va = site['va'] + site.get('vaOperandOffset', 0)
        rva = va - EXE_BASE
        exp = bytes.fromhex(site['expectedBytesHex'])
        actual = mapped[rva:rva + len(exp)]
        results.append({
            'id': site['id'],
            'va': f"0x{site['va']:06X}",
            'matchedStock1024Signature': actual == exp,
            'actualBytesHex': actual.hex(),
            'expectedBytesHex': site['expectedBytesHex'],
            'subsystem': site['subsystem'],
            'impact': site['impact'],
        })
    return results


def replay_unit_map_uv_unicorn(mapped_exe: bytes, world_bounds: tuple[float, float, float, float, float, float], unit_xy: tuple[float, float]) -> dict[str, Any]:
    """Execute SimCity.exe 0x61D560..0x61D675 (cEcoUnit::UpdateMapPosition) in Unicorn x86."""
    from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
    from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP

    cpu = Uc(UC_ARCH_X86, UC_MODE_32)
    img_size = (len(mapped_exe) + 0xFFF) & ~0xFFF
    cpu.mem_map(EXE_BASE, img_size)
    cpu.mem_write(EXE_BASE, mapped_exe)

    arena = 0x02000000
    cpu.mem_map(arena, 0x100000)

    stack = arena + 0x80000
    unit_ptr = arena + 0x1000
    sim_ptr = arena + 0x2000
    sim_vt = arena + 0x2200
    rs_ptr = arena + 0x3000
    rs_vt = arena + 0x3200
    uprop_ptr = arena + 0x3400
    dims_ptr = arena + 0x3600
    bounds_ptr = arena + 0x3700
    stub_get_uprop = arena + 0x4000
    stub_get_dims = arena + 0x4010
    stub_get_bounds = arena + 0x4020
    stop_va = 0x61D676  # right after cell_x ([esp+0x14]) and cell_y ([esp+0x20]) are computed

    # Write 512x512 EcoMap dimensions and 6-float BoundingBox
    cpu.mem_write(dims_ptr, struct.pack('<2I', 512, 512))
    cpu.mem_write(bounds_ptr, struct.pack('<6f', *world_bounds))

    # Unit: [esi+0]=prop_id, [esi+0x28]=pos.x, [esi+0x2c]=pos.y
    cpu.mem_write(unit_ptr + 0x00, struct.pack('<I', 0x11223344))
    cpu.mem_write(unit_ptr + 0x28, struct.pack('<3f', unit_xy[0], unit_xy[1], 0.0))

    # Simulator & RuleSet vtables
    cpu.mem_write(sim_ptr + 0x00, struct.pack('<I', sim_vt))
    cpu.mem_write(sim_ptr + 0x10, struct.pack('<I', rs_ptr))
    cpu.mem_write(sim_vt + 0xAC, struct.pack('<I', stub_get_bounds))
    cpu.mem_write(sim_vt + 0xB4, struct.pack('<I', stub_get_dims))

    cpu.mem_write(rs_ptr + 0x00, struct.pack('<I', rs_vt))
    cpu.mem_write(rs_vt + 0x74, struct.pack('<I', stub_get_uprop))

    def on_stub(uc: Uc, ip: int, _size: int, _user: Any) -> None:
        sp = uc.reg_read(UC_X86_REG_ESP)
        ret = struct.unpack('<I', uc.mem_read(sp, 4))[0]
        pop = 0
        if ip == stub_get_uprop:
            uc.reg_write(UC_X86_REG_EAX, uprop_ptr)
            pop = 4
        elif ip == stub_get_dims:
            uc.reg_write(UC_X86_REG_EAX, dims_ptr)
        elif ip == stub_get_bounds:
            uc.reg_write(UC_X86_REG_EAX, bounds_ptr)
        uc.reg_write(UC_X86_REG_ESP, sp + 4 + pop)
        uc.reg_write(UC_X86_REG_EIP, ret)

    for addr in (stub_get_uprop, stub_get_dims, stub_get_bounds):
        cpu.hook_add(UC_HOOK_CODE, on_stub, begin=addr, end=addr)

    cpu.mem_write(stack, struct.pack('<2I', stop_va, sim_ptr))
    cpu.reg_write(UC_X86_REG_ECX, unit_ptr)
    cpu.reg_write(UC_X86_REG_ESP, stack)
    cpu.emu_start(0x61D560, stop_va, count=500)

    sp_now = cpu.reg_read(UC_X86_REG_ESP)
    uv_x, uv_y = struct.unpack('<2f', cpu.mem_read(unit_ptr + 0x1C, 8))
    # At 0x61D676, two pushes (0x61D65F, 0x61D66B) shifted esp by -8 after [esp+0x14] store, while [esp+0x20] was stored after both pushes
    cell_x = struct.unpack('<f', cpu.mem_read(sp_now + 0x1C, 4))[0]
    cell_y = struct.unpack('<f', cpu.mem_read(sp_now + 0x20, 4))[0]
    return {
        'mapUv': [round(uv_x, 6), round(uv_y, 6)],
        'ecoCell': [int(cell_x), int(cell_y)],
        'in512EcoMap': (0 <= int(cell_x) < 512) and (0 <= int(cell_y) < 512),
    }


def _load_egb_bytes(path: Path) -> tuple[bytes, bool]:
    raw = path.read_bytes()
    if len(raw) >= 2 and raw[:2] == b'\x1f\x8b':
        return gzip.decompress(raw), True
    return raw, False


def _write_new_file(path: Path, payload: bytes, compress_gzip: bool) -> str:
    out_bytes = gzip.compress(payload) if compress_gzip else payload
    with path.open('xb') as f:
        f.write(out_bytes)
    return hashlib.sha256(out_bytes).hexdigest()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='cmd', required=True)

    p_diag = sub.add_parser('diagnose-egb', help='Diagnose starter/portal units and global bins in a city .egb')
    p_diag.add_argument('egb', type=Path)

    p_mig = sub.add_parser('migrate-egb', help='Inject missing Cape Trinity starter/portal units into an existing city .egb')
    p_mig.add_argument('target_egb', type=Path)
    p_mig.add_argument('donor_egb', type=Path)
    p_mig.add_argument('output_egb', type=Path)
    p_mig.add_argument('--core-only', action='store_true', help='Inject only core simulation controllers (omit regional portals)')

    p_sw = sub.add_parser('expand-swarm', help='Expand 0xEA5118B0 DataView Distribute & cMapResource bounds to +/-half_extent')
    p_sw.add_argument('input_swarm', type=Path)
    p_sw.add_argument('output_swarm', type=Path)
    p_sw.add_argument('--half-extent', type=float, default=4096.0)

    p_exe = sub.add_parser('audit-exe', help='Audit SimCity.exe DataView / WorldBounds / Shoreline sites and replay 0x61D560')
    p_exe.add_argument('exe', type=Path)
    p_exe.add_argument('--memory-dump', action='store_true', help='Treat input as already mapped at 0x400000')

    args = parser.parse_args()

    if args.cmd == 'diagnose-egb':
        raw, _ = _load_egb_bytes(args.egb)
        print(json.dumps(diagnose_egb_starters(raw), indent=2))
        return 0

    if args.cmd == 'migrate-egb':
        target_raw, is_gz = _load_egb_bytes(args.target_egb)
        donor_raw, _ = _load_egb_bytes(args.donor_egb)
        migrated, report = migrate_city_egb_starters(
            target_raw,
            donor_raw,
            include_portals=not args.core_only,
        )
        sha = _write_new_file(args.output_egb, migrated, is_gz)
        report['outputSha256'] = sha
        print(json.dumps(report, indent=2))
        return 0

    if args.cmd == 'expand-swarm':
        raw = args.input_swarm.read_bytes()
        expanded, report = expand_swarm_dataview_bounds(raw, target_half_extent=args.half_extent)
        sha = _write_new_file(args.output_swarm, expanded, False)
        report['outputSha256'] = sha
        print(json.dumps(report, indent=2))
        return 0

    if args.cmd == 'audit-exe':
        raw = args.exe.read_bytes()
        if args.memory_dump:
            sites = audit_exe_sites(raw, is_memory_mapped=True)
            mapped = raw
        else:
            import pefile
            pe = pefile.PE(str(args.exe), fast_load=True)
            mapped = pe.get_memory_mapped_image()
            sites = audit_exe_sites(mapped, is_memory_mapped=True)
        if not all(site['matchedStock1024Signature'] for site in sites):
            print(json.dumps({'sha256': hashlib.sha256(raw).hexdigest(), 'sites': sites,
                              'replay': 'skipped: executable signatures differ'}, indent=2))
            return 2
        replay_1024 = replay_unit_map_uv_unicorn(
            mapped, (-1024.0, -1024.0, -1024.0, 1024.0, 1024.0, 1024.0), (2048.0, 0.0)
        )
        replay_4096 = replay_unit_map_uv_unicorn(
            mapped, (-4096.0, -4096.0, -1024.0, 4096.0, 4096.0, 1024.0), (2048.0, 0.0)
        )
        print(json.dumps({
            'sites': sites,
            'highwayUnitReplay_1024': replay_1024,
            'highwayUnitReplay_4096': replay_4096,
        }, indent=2))
        return 0

    return 1


if __name__ == '__main__':
    raise SystemExit(main())

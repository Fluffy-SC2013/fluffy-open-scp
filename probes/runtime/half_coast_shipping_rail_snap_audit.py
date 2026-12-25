"""Audit helpers for Half Coast maritime shipping lanes, dock snapping, and rail connections.

Covers the complete SimCity.exe (base 0x400000) plop/snap/ZoningLot pipeline and retail
Cape Trinity (08068AED:DACB5A49:031BDB87, site 1026) reference geometry:
1. Per-facility snap & placement contracts across Ferry Terminal (0xC6C4E7D7), Cargo Ship Dock
   (0xE0D7286F), Cruise Ship Dock (0x31A5448E), and Passenger Train Station (0x8357B87F).
2. Exact 3-stage elimination trace in cToolPlop / ZoningLotMgr explaining why Half Coast R1
   (which authored only offshore shipping lane 0xF2C46AA3 at X=-220 without nearshore dock-snap
   lane 0x04F90CCD) had 63 cParcels on path slot 1 yet produced zero valid snap points:
   - Stage 1 (cToolPlop path filter [0xFE9C1C..0xFE9C3B]): passes (0x0D2E72D9 unset -> all-ones).
   - Stage 2 (GetInPathSnapPoints 0x7A5270 -> ZoningLot table [ZoningLotMgr+0xE8]): eliminated to
     zero candidates because ZoningLotMgr::UpdateParcelsAndLots (0x6F5318..0x6F5354) skips
     ZoningLot creation (0x6F4D30) for any EcoPath whose 0x0D6498E8 contains 0xB0861DD7
     (present on 0xF2C46AA3, absent on 0x04F90CCD).
   - Stage 3 (FilterSnapPoints 0x7A4DC0 -> CheckPlacement 0x7B1A10): post-snap gates for endpoint
     clearance (0x0DC08E55 = 60.0m), parent-module Euclidean distance (0x0C8EE89B / 0x0C8EE92F:
     600.0m from Trade Port 0x5EB0017E for Cargo Ship Dock; 71.998596m from Ferry Terminal for
     Cruise Ship Dock via ModuleSnap 0x0C899F2F), 4-corner GetWorldBounds (0x07E0AC05), and
     4-corner terrain slope limits (0x0C070D16 / 0x0C070D17).
3. Retail Cape Trinity East (031BDB87) dual-maritime-path + rail + portal layout audit and
   R2 authoring checklist (including UI registry rail/shipping flags in 0x696447EA / 0x7CCC548C).
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import math
from pathlib import Path
import struct
from typing import Any
import zlib

PROP_TYPE_ID = 0x00B1B104
EGB_RESOURCE_TYPE_ID = 0x08068AED
CAPE_TRINITY_META_GROUP = 0xDACB5A49
CAPE_TRINITY_EAST_EGB_INSTANCE = 0x031BDB87
CAPE_TRINITY_REGION_EGB_INSTANCE = 0x7439CB9C

# Facility unit IDs
UNIT_FERRY_TERMINAL = 0xC6C4E7D7
UNIT_CARGO_SHIP_DOCK = 0xE0D7286F
UNIT_CRUISE_SHIP_DOCK = 0x31A5448E
UNIT_PASSENGER_TRAIN_STATION = 0x8357B87F
UNIT_TRADE_PORT_MODULE_GROUP = 0x5EB0017E

# Precreated portal unit IDs
UNIT_TRADING_CITY_CONN = 0x4109A3CD
UNIT_PORTAL_ROAD = 0xA70FD2CA
UNIT_PORTAL_RAIL = 0xA30B4F58
UNIT_PORTAL_BOAT = 0xB9426ECA
UNIT_PORTAL_AIR = 0xC069767C

# EcoPath entry IDs
PATH_HIGHWAY = 0x017A430A
PATH_NEARSHORE_FERRY_SNAP_LANE = 0x04F90CCD
PATH_OFFSHORE_SHIPPING_LANE = 0xF2C46AA3
PATH_TRAIN_TRACKS = 0x7B7A0394
PATH_TRAIN_BRIDGE_TUNNEL = 0x7BCA0112

# Property IDs governing snap, ZoningLot generation, and placement validation
PROP_PARENT = 0x00B2CCCB
PROP_BBOX_ARRAY = 0x00F9EFBA
PROP_NONSIM_BAG_KEY = 0x08E17ED7
PROP_PARCEL_DEPTH = 0x09E6794C
PROP_MODULE_SNAP_POINTS_2D = 0x0A14EDB3
PROP_MODULE_SNAP_KINDS = 0x0A14EDB4
PROP_HOST_SNAP_POINTS_2D = 0x0A14EDB6
PROP_HOST_SNAP_KINDS = 0x0A14EDB7
PROP_UNIT_PARCEL_CATEGORY = 0x0AFE27B1
PROP_PATH_PARCEL_CATEGORIES = 0x0BD81A2D
PROP_SLOPE_LIMIT_PRIMARY = 0x0C070D16
PROP_SLOPE_LIMIT_SECONDARY = 0x0C070D17
PROP_ROADSIDE_SNAP = 0x0C899F26
PROP_MODULE_SNAP = 0x0C899F2F
PROP_POINT_SNAP = 0x0C89E3EA
PROP_CHECK_PARENT_DISTANCE = 0x0C8EE89B
PROP_MAX_PARENT_DISTANCE = 0x0C8EE92F
PROP_PROP_SLOT_TAGS = 0x0CAA8F17
PROP_MODULE_PALETTE_GROUPS = 0x0CAFBDC3
PROP_EMBEDDED_SUBPATHS = 0x0CC8FE7A
PROP_LOT_SIZE = 0x0CCB7FC8
PROP_LOT_OFFSET = 0x0CCB7FC9
PROP_SIM_SNAP_PATH_CATEGORY = 0x0D2E72D9
PROP_PATH_CATEGORIES = 0x0D6498E8
PROP_DISABLE_SNAP = 0x0D92BEC2
PROP_INPATH_SNAP = 0x0DB8ACB9
PROP_INPATH_ENDPOINT_CLEARANCE = 0x0DC08E55
PROP_ZONE_SNAP = 0x0E2E3540
PROP_REQUIRE_TERRAIN_CLEAR = 0x0E93DE7A
PROP_REQUIRE_WATER_CLEAR = 0x0E93DE7B

# Path category keys in 0x0D6498E8
CAT_NO_ZONING_LOTS = 0xB0861DD7
CAT_MARITIME_NEARSHORE = 0x158D2A2B
CAT_MARITIME_OFFSHORE = 0x1A0E13A2
CAT_WATER_PATH = 0x69E76B61

# SimCity.exe (base 0x400000) verified machine-code sites
EXE_BASE = 0x400000
SNAP_SEARCH_RADIUS_PAD_METERS = 60.0  # [0x00D2921C] = 60.0f

EXE_SNAP_AUDIT_SITES: tuple[dict[str, Any], ...] = (
    {
        'id': 'ctoolplop_path_mask_default_all_ones',
        'va': 0x007A14B5,
        'expectedBytesHex': 'f7d089413c8b4144f7d28951408b5148',
        'subsystem': 'cToolPlop::ResetState ([0xFE9C1C..0xFE9C3B])',
        'role': 'Initializes the 256-bit snap path-type filter mask to 0xFFFFFFFF x 8 (all paths allowed).',
    },
    {
        'id': 'ctoolplop_sim_path_category_filter',
        'va': 0x007A66EE,
        'expectedBytesHex': '68d9722e0d53e887bac8ff8b7d0c83c40c84c074',
        'subsystem': 'cToolPlop::FillFromSimUnitProps (0x7A6510)',
        'role': 'Narrows [0xFE9C1C..0xFE9C3B] via 0x5CC560 only when SimUnit bag sets 0x0D2E72D9.',
    },
    {
        'id': 'ctoolplop_nonsim_module_snap_flag',
        'va': 0x007A0296,
        'expectedBytesHex': '682f9f890c8bcbffd285c0741c8b4c24',
        'subsystem': 'cToolPlop::FillFromNonSimUnitProps (0x7A0210)',
        'role': 'Maps 0x0C899F2F (ModuleSnap) -> [0xFE9BE0] |= 0x08 (dispatches to 0x7A8C20).',
    },
    {
        'id': 'ctoolplop_nonsim_inpath_snap_flag',
        'va': 0x007A02FC,
        'expectedBytesHex': '68b9acb80d8bcbffd285c0741c8b4c24',
        'subsystem': 'cToolPlop::FillFromNonSimUnitProps (0x7A0210)',
        'role': 'Maps 0x0DB8ACB9 (InPathSnap) -> [0xFE9BE0] |= 0x20 (dispatches to 0x7A5270).',
    },
    {
        'id': 'ctoolplop_nonsim_parent_dist_flag',
        'va': 0x007A03E0,
        'expectedBytesHex': '689be88e0c8bcbffd285c074228b4c24',
        'subsystem': 'cToolPlop::FillFromNonSimUnitProps (0x7A0210)',
        'role': 'Maps 0x0C8EE89B -> [0xFE9BE0] |= 0x200 and 0x0C8EE92F -> [0xFE9BE8] (parent module max dist).',
    },
    {
        'id': 'ctoolplop_nonsim_endpoint_clearance',
        'va': 0x007A0419,
        'expectedBytesHex': '68558ec00d8bcbffd2bf0d00000085c0',
        'subsystem': 'cToolPlop::FillFromNonSimUnitProps (0x7A0210)',
        'role': 'Reads 0x0DC08E55 (60.0m) -> [0xFE9BE4] path-endpoint clearance for GetInPathSnapPoints.',
    },
    {
        'id': 'ctoolplop_finalize_roadside_fallback',
        'va': 0x0079F550,
        'expectedBytesHex': '56208b407452ffd0830de09bfe00025f',
        'subsystem': 'cToolPlop::FinalizeSnapFlags (0x79F500)',
        'role': 'Forces [0xFE9BE0] |= 0x02 (RoadsideSnap) when no explicit snap-mode boolean is set (e.g. Train Station).',
    },
    {
        'id': 'ctoolplop_caller_search_radius',
        'va': 0x007A98B6,
        'expectedBytesHex': 'f30f51c2f30f11442434f30f58051c92d200d944',
        'subsystem': 'cToolPlop::UpdateSnap (0x7A9800 -> 0x7A9650)',
        'role': 'Computes maxSnapDist = bboxDiag and searchRadius = bboxDiag + [0xD2921C] (60.0f).',
    },
    {
        'id': 'inpath_snap_iterates_zoning_lots',
        'va': 0x007A5471,
        'expectedBytesHex': 'e8aa3ff3ff8944247085c00f8e90040000558bcb',
        'subsystem': 'cToolPlop::GetInPathSnapPoints (0x7A5270)',
        'role': 'Iterates ZoningLots ([ZoningLotMgr+0xE8], stride 0x108), never raw cParcels (stride 0x88).',
    },
    {
        'id': 'inpath_snap_endpoint_clearance_gate',
        'va': 0x007A58A1,
        'expectedBytesHex': 'f30f1005e49bfe0083c4140f2fc8764ef30f104c24200f2fc8',
        'subsystem': 'cToolPlop::GetInPathSnapPoints (0x7A5270)',
        'role': 'Rejects InPathSnap candidates within [0xFE9BE4] (60.0m) of either path endpoint.',
    },
    {
        'id': 'zoning_lot_mgr_skip_0xB0861DD7',
        'va': 0x006F5318,
        'expectedBytesHex': '68d71d86b0508d4c245051660fd644244ce83272edff',
        'subsystem': 'cZoningLotManager::UpdateParcelsAndLots (0x6F5290)',
        'role': 'Builds mask for 0xB0861DD7 and jumps over 0x6F4D30 (+/-1.0f ZoningLot creation) when set (eliminating 0xF2C46AA3!).',
    },
    {
        'id': 'maritime_navigation_dual_path_mask',
        'va': 0x007C9B6B,
        'expectedBytesHex': '682b2a8d15508d4c240c51e8e529e0ff8b561868a2130e1a52',
        'subsystem': 'cWaterNavigation::InitPathMask (0x7C9B30)',
        'role': 'ORs both 0x158D2A2B (0x04F90CCD nearshore) and 0x1A0E13A2 (0xF2C46AA3 offshore) into water navigation mask.',
    },
    {
        'id': 'check_placement_parent_module_distance',
        'va': 0x007B0143,
        'expectedBytesHex': 'f6450040743bf30f104604f30f5c4554f30f104e08f30f5c',
        'subsystem': 'CheckPlacement (0x7AFD30)',
        'role': 'Checks 2D Euclidean distance from parent module [ebp+0x54..0x58] <= [ebp+0x88] (0x0C8EE92F), setting err |= 0x40.',
    },
    {
        'id': 'check_placement_world_bounds_corners',
        'va': 0x007B021E,
        'expectedBytesHex': '8b118bf88b82ac000000c644241f00ffd08d',
        'subsystem': 'CheckPlacement (0x7AFD30)',
        'role': 'Tests all 4 lot corners against cEcoSimulator::GetWorldBounds() (vtable+0xAC = 0x07E0AC05), setting err |= 0x08.',
    },
    {
        'id': 'check_placement_four_corner_slope',
        'va': 0x007B055D,
        'expectedBytesHex': 'f30f104548f30f108c24c00000000f2fc8771df30f108c24bc',
        'subsystem': 'CheckPlacement (0x7AFD30)',
        'role': 'Tests 4-corner edge/diagonal slopes against [ebp+0x48]/[ebp+0x4C] (0x0C070D16/17), setting err |= 0x20.',
    },
)


def decompress_refpack(data: bytes) -> bytes:
    """Decompress EA RefPack (0x10FB / 0x90FB) payload if compressed."""
    if len(data) < 2 or data[1] != 0xFB:
        return data
    pos = 6 if (data[0] & 0x80) else 5
    out = bytearray()
    n = len(data)
    while pos < n:
        op = data[pos]
        pos += 1
        if op < 0x80:
            b2 = data[pos]
            pos += 1
            proc = op & 0x03
            if proc:
                out.extend(data[pos : pos + proc])
                pos += proc
            ref_len = ((op & 0x1C) >> 2) + 3
            ref_off = ((op & 0x60) << 3) + b2 + 1
            src = len(out) - ref_off
            for _ in range(ref_len):
                out.append(out[src])
                src += 1
        elif op < 0xC0:
            b2 = data[pos]
            b3 = data[pos + 1]
            pos += 2
            proc = b2 >> 6
            if proc:
                out.extend(data[pos : pos + proc])
                pos += proc
            ref_len = (op & 0x3F) + 4
            ref_off = ((b2 & 0x3F) << 8) + b3 + 1
            src = len(out) - ref_off
            for _ in range(ref_len):
                out.append(out[src])
                src += 1
        elif op < 0xE0:
            b2 = data[pos]
            b3 = data[pos + 1]
            b4 = data[pos + 2]
            pos += 3
            proc = op & 0x03
            if proc:
                out.extend(data[pos : pos + proc])
                pos += proc
            ref_len = ((op & 0x0C) << 6) + b4 + 5
            ref_off = ((op & 0x10) << 12) + (b2 << 8) + b3 + 1
            src = len(out) - ref_off
            for _ in range(ref_len):
                out.append(out[src])
                src += 1
        elif op < 0xFC:
            proc = ((op & 0x1F) + 1) * 4
            out.extend(data[pos : pos + proc])
            pos += proc
        else:
            proc = op & 0x03
            if proc:
                out.extend(data[pos : pos + proc])
                pos += proc
            break
    return bytes(out)


def parse_property_bag(data: bytes) -> dict[int, tuple[str, int, Any]]:
    """Parse a big-endian 0x00B1B104 property bag into {prop_id: (kind, field_type, value)}."""
    if len(data) < 4:
        return {}
    claimed = struct.unpack_from('>I', data, 0)[0]
    if claimed > 65536:
        return {}
    pos = 4
    n = len(data)
    props: dict[int, tuple[str, int, Any]] = {}

    def read_val(vt: int, fl: int, p: int) -> tuple[Any, int]:
        if vt == 1:
            return (data[p] != 0), p + 1
        if vt == 9:
            return struct.unpack_from('>i', data, p)[0], p + 4
        if vt == 10:
            return struct.unpack_from('>I', data, p)[0], p + 4
        if vt == 13:
            return round(struct.unpack_from('>f', data, p)[0], 6), p + 4
        if vt == 18:
            ln = struct.unpack_from('>I', data, p)[0]
            p += 4
            if ln == 0 and (fl & 0x100):
                ln = data[p]
                p += 1
            return data[p : p + ln].decode('utf-8', errors='replace'), p + ln
        if vt == 19:
            cnt = struct.unpack_from('>i', data, p)[0]
            p += 4
            return data[p : p + cnt * 2].decode('utf-16-be', errors='replace'), p + cnt * 2
        if vt == 32:
            inst, tid, grp = struct.unpack_from('>III', data, p)
            return {'type': tid, 'group': grp, 'instance': inst}, p + 12
        if vt == 34:
            tbl, inst = struct.unpack_from('>II', data, p)
            return {'table': tbl, 'instance': inst}, p + 8
        if vt == 48:
            return tuple(round(x, 4) for x in struct.unpack_from('>2f', data, p)), p + 8
        if vt in (49, 50):
            return tuple(round(x, 4) for x in struct.unpack_from('>3f', data, p)), p + 12
        if vt in (51, 52):
            return tuple(round(x, 4) for x in struct.unpack_from('>4f', data, p)), p + 16
        if vt == 57:
            return tuple(round(x, 4) for x in struct.unpack_from('>6f', data, p)), p + 24
        if vt == 56:
            tf = struct.unpack_from('>H', data, p)[0]
            p += 2
            cnt = 3 if tf == 0x0C else (4 if tf == 0x0D else 12)
            extra = None
            if tf == 15:
                extra = round(struct.unpack_from('>f', data, p)[0], 4)
                p += 4
            mat = tuple(round(x, 4) for x in struct.unpack_from(f'>{cnt}f', data, p))
            p += cnt * 4
            return {'flags': tf, 'extra': extra, 'elements': mat}, p
        return None, -1

    parsed = 0
    while parsed < claimed and pos + 8 <= n:
        prop_id, field_type, prop_flags = struct.unpack_from('>IHH', data, pos)
        pos += 8
        if (prop_flags & 0x30) == 0:
            val, nxt = read_val(field_type, prop_flags, pos)
            if nxt < 0:
                break
            props[prop_id] = ('Scalar', field_type, val)
            pos = nxt
        elif (prop_flags & 0x40) == 0:
            arr_cnt, _ = struct.unpack_from('>ii', data, pos)
            pos += 8
            vals = []
            ok = True
            for _ in range(arr_cnt):
                val, nxt = read_val(field_type, 0, pos)
                if nxt < 0:
                    ok = False
                    break
                vals.append(val)
                pos = nxt
            if not ok:
                break
            props[prop_id] = ('Array', field_type, vals)
        else:
            props[prop_id] = ('Empty', field_type, [])
        parsed += 1
    return props


def iter_dbpf_entries(raw: bytes, wanted_types: set[int] | None = None):
    """Yield (type_id, group_id, instance_lo, payload_bytes) from a DBPF v2 package buffer."""
    if len(raw) < 96 or raw[:4] != b'DBPF':
        return
    idx_cnt = struct.unpack_from('<I', raw, 36)[0]
    idx_sz = struct.unpack_from('<I', raw, 44)[0]
    idx_off = struct.unpack_from('<I', raw, 64)[0] or struct.unpack_from('<I', raw, 40)[0]
    if idx_cnt == 0 or idx_off == 0:
        return
    flags = struct.unpack_from('<I', raw, idx_off)[0]
    hdr_words = 1 + bin(flags & 7).count('1')
    entry_bytes = (idx_sz - hdr_words * 4) // idx_cnt
    pos = idx_off + 4
    const_t = const_g = const_ihi = None
    if flags & 1:
        const_t = struct.unpack_from('<I', raw, pos)[0]
        pos += 4
    if flags & 2:
        const_g = struct.unpack_from('<I', raw, pos)[0]
        pos += 4
    if flags & 4:
        const_ihi = struct.unpack_from('<I', raw, pos)[0]
        pos += 4
    for _ in range(idx_cnt):
        ep = pos
        t = const_t if const_t is not None else struct.unpack_from('<I', raw, ep)[0]
        if const_t is None:
            ep += 4
        g = const_g if const_g is not None else struct.unpack_from('<I', raw, ep)[0]
        if const_g is None:
            ep += 4
        if const_ihi is None:
            ep += 4
        inst_lo = struct.unpack_from('<I', raw, ep)[0]
        ep += 4
        foff, csz_r, msz = struct.unpack_from('<III', raw, ep)
        ctype = struct.unpack_from('<H', raw, ep + 12)[0]
        pos += entry_bytes
        if wanted_types is not None and t not in wanted_types:
            continue
        csz = csz_r & 0x7FFFFFFF
        chunk = raw[foff : foff + csz]
        if ctype == 0xFFFF or (len(chunk) >= 2 and chunk[1] == 0xFB and csz != msz):
            dec = decompress_refpack(chunk)
        elif ctype != 0 and csz != msz:
            try:
                dec = zlib.decompress(chunk)
            except zlib.error:
                dec = decompress_refpack(chunk)
        else:
            dec = chunk
        yield t, g, inst_lo, dec


def resolve_effective_bag(
    bags: dict[tuple[int, int], dict[int, tuple[str, int, Any]]],
    group_id: int,
    instance_id: int,
) -> tuple[dict[int, tuple[str, int, Any]], list[str]]:
    """Flatten a 0x00B1B104 property bag along its 0x00B2CCCB parent inheritance chain."""
    chain: list[str] = []
    layers: list[dict[int, tuple[str, int, Any]]] = []
    cur = (group_id, instance_id)
    seen: set[tuple[int, int]] = set()
    while cur in bags and cur not in seen:
        seen.add(cur)
        pf = bags[cur]
        chain.append(f'0x{cur[0]:08X}:0x{cur[1]:08X}')
        layers.append(pf)
        parent = pf.get(PROP_PARENT)
        if parent and parent[0] == 'Scalar' and parent[1] == 32:
            pg = parent[2]['group'] or cur[0]
            pi = parent[2]['instance']
            cur = (pg, pi)
        else:
            break
    merged: dict[int, tuple[str, int, Any]] = {}
    for layer in reversed(layers):
        merged.update(layer)
    return merged, chain


def _va_to_offset(buf: bytes, va: int, base: int = EXE_BASE) -> int | None:
    """Resolve x86 virtual address in a disk PE, a mapped PE image, or a flat 0x400000 dump."""
    if len(buf) >= 0x200 and buf[:2] == b'MZ':
        pe_off = struct.unpack_from('<I', buf, 0x3C)[0]
        if pe_off + 84 <= len(buf) and buf[pe_off : pe_off + 4] == b'PE\x00\x00':
            num_sec = struct.unpack_from('<H', buf, pe_off + 6)[0]
            opt_sz = struct.unpack_from('<H', buf, pe_off + 20)[0]
            img_base = struct.unpack_from('<I', buf, pe_off + 52)[0]
            size_of_image = struct.unpack_from('<I', buf, pe_off + 80)[0]
            rva = va - img_base
            # Memory-mapped PE dump: sections already reside at their VirtualAddress (RVA).
            if size_of_image > 0 and len(buf) >= size_of_image:
                return rva if 0 <= rva < len(buf) else None
            sec_off = pe_off + 24 + opt_sz
            for idx in range(num_sec):
                sh = sec_off + idx * 40
                vsize, vaddr, raw_sz, raw_ptr = struct.unpack_from('<IIII', buf, sh + 8)
                span = max(vsize, raw_sz)
                if vaddr <= rva < vaddr + span:
                    off = raw_ptr + (rva - vaddr)
                    return off if 0 <= off < len(buf) else None
    off = va - base
    return off if 0 <= off < len(buf) else None


def audit_snap_exe_sites(exe_path: Path) -> dict[str, Any]:
    """Verify byte-exact machine-code signatures at all 15 snap / ZoningLot / placement VAs."""
    buf = exe_path.read_bytes()
    results = []
    matched = 0
    for site in EXE_SNAP_AUDIT_SITES:
        expected = bytes.fromhex(site['expectedBytesHex'])
        off = _va_to_offset(buf, site['va'])
        actual = buf[off : off + len(expected)] if off is not None else b''
        ok = actual == expected
        if ok:
            matched += 1
        results.append(
            {
                'id': site['id'],
                'va': f"0x{site['va']:08X}",
                'expectedBytesHex': site['expectedBytesHex'],
                'actualBytesHex': actual.hex(),
                'matched': ok,
                'subsystem': site['subsystem'],
                'role': site['role'],
            }
        )
    radius_off = _va_to_offset(buf, 0x00D2921C)
    radius_pad = (
        round(struct.unpack_from('<f', buf, radius_off)[0], 4)
        if radius_off is not None and radius_off + 4 <= len(buf)
        else None
    )
    return {
        'binaryPath': str(exe_path),
        'sha256': hashlib.sha256(buf).hexdigest(),
        'matchedCount': matched,
        'totalSites': len(EXE_SNAP_AUDIT_SITES),
        'allMatched': matched == len(EXE_SNAP_AUDIT_SITES),
        'searchRadiusPadFloatAt0xD2921C': radius_pad,
        'sites': results,
    }


def classify_facility_contract(
    unit_id: int,
    name: str,
    sim_eff: dict[int, tuple[str, int, Any]],
    nonsim_eff: dict[int, tuple[str, int, Any]],
) -> dict[str, Any]:
    """Derive exact cToolPlop snap dispatch mode, search radius, and CheckPlacement gates."""
    roadside = bool(nonsim_eff.get(PROP_ROADSIDE_SNAP, ('Scalar', 1, False))[2])
    zone_snap = bool(nonsim_eff.get(PROP_ZONE_SNAP, ('Scalar', 1, False))[2])
    module_snap = bool(nonsim_eff.get(PROP_MODULE_SNAP, ('Scalar', 1, False))[2])
    point_snap = bool(nonsim_eff.get(PROP_POINT_SNAP, ('Scalar', 1, False))[2])
    inpath_snap = bool(nonsim_eff.get(PROP_INPATH_SNAP, ('Scalar', 1, False))[2])
    disable_snap = bool(nonsim_eff.get(PROP_DISABLE_SNAP, ('Scalar', 1, False))[2])

    explicit_modes = []
    if roadside:
        explicit_modes.append('RoadsideSnap (0x02)')
    if zone_snap:
        explicit_modes.append('ZoneSnap (0x04)')
    if module_snap:
        explicit_modes.append('ModuleSnap (0x08)')
    if point_snap:
        explicit_modes.append('PointSnap (0x10)')
    if inpath_snap:
        explicit_modes.append('InPathSnap (0x20)')
    if disable_snap:
        explicit_modes.append('NoSnap (0x100)')

    # 0x79F558: if zero explicit snap bits are set, cToolPlop forces RoadsideSnap (0x02).
    if not explicit_modes:
        effective_mode = 'RoadsideSnapFallback (0x02 via 0x79F558)'
        snap_generator = 'GetRoadsideSnapPoints (0x7A5030)'
    elif inpath_snap or zone_snap:
        effective_mode = '+'.join(explicit_modes)
        snap_generator = 'GetInPathSnapPoints (0x7A5270 -> ZoningLot table [ZoningLotMgr+0xE8])'
    elif module_snap or point_snap:
        effective_mode = '+'.join(explicit_modes)
        snap_generator = 'GetModuleOrPointSnapPoints (0x7A8C20 -> parent unit module slots)'
    else:
        effective_mode = '+'.join(explicit_modes)
        snap_generator = 'GetRoadsideSnapPoints (0x7A5030)'

    path_cat_prop = sim_eff.get(PROP_SIM_SNAP_PATH_CATEGORY)
    path_filter_category = (
        f"0x{path_cat_prop[2]['instance']:08X}"
        if path_cat_prop and path_cat_prop[0] == 'Scalar' and path_cat_prop[1] == 32
        else None
    )

    lot_size = nonsim_eff.get(PROP_LOT_SIZE, ('Scalar', 48, (0.0, 0.0)))[2]
    lot_offset = nonsim_eff.get(PROP_LOT_OFFSET, ('Scalar', 48, (0.0, 0.0)))[2]
    bbox_arr = nonsim_eff.get(PROP_BBOX_ARRAY, ('Array', 57, []))[2]
    if bbox_arr:
        bx0, by0, _, bx1, by1, _ = bbox_arr[0]
        bbox_diag = round(math.hypot(bx1 - bx0, by1 - by0), 4)
    else:
        bbox_diag = round(math.hypot(lot_size[0], lot_size[1]), 4)
    lot_diag = round(math.hypot(lot_size[0], lot_size[1]), 4)

    check_parent_dist = bool(nonsim_eff.get(PROP_CHECK_PARENT_DISTANCE, ('Scalar', 1, False))[2])
    max_parent_dist = (
        float(nonsim_eff[PROP_MAX_PARENT_DISTANCE][2])
        if check_parent_dist and PROP_MAX_PARENT_DISTANCE in nonsim_eff
        else None
    )
    endpoint_clearance = (
        float(nonsim_eff[PROP_INPATH_ENDPOINT_CLEARANCE][2])
        if PROP_INPATH_ENDPOINT_CLEARANCE in nonsim_eff
        else 0.0
    )
    subpaths = [
        f"0x{item['instance']:08X}"
        for item in nonsim_eff.get(PROP_EMBEDDED_SUBPATHS, ('Array', 32, []))[2]
        if isinstance(item, dict)
    ]
    module_groups = [
        f'0x{val:08X}' for val in nonsim_eff.get(PROP_MODULE_PALETTE_GROUPS, ('Array', 10, []))[2]
    ]
    slot_tags = nonsim_eff.get(PROP_PROP_SLOT_TAGS, ('Array', 18, []))[2]
    dock_slot_count = sum(1 for t in slot_tags if t == 'module_dock')
    module_snap_pts = len(nonsim_eff.get(PROP_MODULE_SNAP_POINTS_2D, ('Array', 48, []))[2])
    host_snap_pts = len(nonsim_eff.get(PROP_HOST_SNAP_POINTS_2D, ('Array', 48, []))[2])

    return {
        'unitId': f'0x{unit_id:08X}',
        'name': name,
        'effectiveSnapMode': effective_mode,
        'snapGenerator': snap_generator,
        'simPathFilterCategory_0x0D2E72D9': path_filter_category,
        'lotSize': list(lot_size),
        'lotOffset': list(lot_offset),
        'bbox2DDiagonalMeters': bbox_diag,
        'lotDiagonalMeters': lot_diag,
        'callerSearchRadiusMeters': round(bbox_diag + SNAP_SEARCH_RADIUS_PAD_METERS, 4),
        'inPathEndpointClearanceMeters_0x0DC08E55': endpoint_clearance,
        'checkParentModuleDistance_0x0C8EE89B': check_parent_dist,
        'maxParentModuleDistanceMeters_0x0C8EE92F': max_parent_dist,
        'slopeLimits_0x0C070D16_17': [
            nonsim_eff.get(PROP_SLOPE_LIMIT_PRIMARY, ('Scalar', 13, 7.7))[2],
            nonsim_eff.get(PROP_SLOPE_LIMIT_SECONDARY, ('Scalar', 13, 7.7))[2],
        ],
        'requireTerrainClear_0x0E93DE7A': bool(
            nonsim_eff.get(PROP_REQUIRE_TERRAIN_CLEAR, ('Scalar', 1, True))[2]
        ),
        'requireWaterClear_0x0E93DE7B': bool(
            nonsim_eff.get(PROP_REQUIRE_WATER_CLEAR, ('Scalar', 1, True))[2]
        ),
        'embeddedSubPaths_0x0CC8FE7A': subpaths,
        'modulePaletteGroups_0x0CAFBDC3': module_groups,
        'moduleDockTagSlots': dock_slot_count,
        'moduleSnapPointCount_0x0A14EDB3': module_snap_pts,
        'hostSnapPointCount_0x0A14EDB6': host_snap_pts,
    }


def classify_ecopath_contract(
    path_id: int,
    name: str,
    sim_eff: dict[int, tuple[str, int, Any]],
    nonsim_eff: dict[int, tuple[str, int, Any]],
) -> dict[str, Any]:
    """Derive ZoningLot generation eligibility (0xB0861DD7 gate) and navigation categories."""
    sim_cats = [
        item['instance']
        for item in sim_eff.get(PROP_PATH_CATEGORIES, ('Array', 32, []))[2]
        if isinstance(item, dict)
    ]
    nonsim_cats = [
        item['instance']
        for item in nonsim_eff.get(PROP_PATH_CATEGORIES, ('Array', 32, []))[2]
        if isinstance(item, dict)
    ]
    all_cats = list(dict.fromkeys(sim_cats + nonsim_cats))
    blocks_zoning_lots = CAT_NO_ZONING_LOTS in all_cats
    parcel_depth = float(sim_eff.get(PROP_PARCEL_DEPTH, ('Scalar', 13, 25.0))[2])
    parcel_cats = [
        f"0x{item['instance']:08X}"
        for item in sim_eff.get(PROP_PATH_PARCEL_CATEGORIES, ('Array', 32, []))[2]
        if isinstance(item, dict)
    ]
    return {
        'pathId': f'0x{path_id:08X}',
        'name': name,
        'parcelDepthMeters_0x09E6794C': parcel_depth,
        'pathCategories_0x0D6498E8': [f'0x{c:08X}' for c in all_cats],
        'parcelCategories_0x0BD81A2D': parcel_cats,
        'hasNoZoningLotsFlag_0xB0861DD7': blocks_zoning_lots,
        'generatesZoningLotsAt0x6F5354': not blocks_zoning_lots,
        'waterNavigationRole': (
            'nearshore_dock_snap_and_ferry_lane'
            if CAT_MARITIME_NEARSHORE in all_cats
            else (
                'offshore_regional_shipping_corridor_only'
                if CAT_MARITIME_OFFSHORE in all_cats
                else 'land_or_rail_network'
            )
        ),
    }


def simulate_facility_snap_pipeline(
    facility: dict[str, Any],
    authored_paths: list[dict[str, Any]],
    cursor_xy: tuple[float, float],
    world_bounds_xy: tuple[float, float, float, float] = (-4096.0, -4096.0, 4096.0, 4096.0),
    placed_ferry_terminal_xy: tuple[float, float] | None = None,
    placed_trade_port_xy: tuple[float, float] | None = None,
    max_corner_slope: float = 0.25,
) -> dict[str, Any]:
    """Deterministic replay of SimCity.exe cToolPlop 3-stage snap & placement pipeline."""
    mode = facility['effectiveSnapMode']
    cx, cy = cursor_xy
    min_x, min_y, max_x, max_y = world_bounds_xy

    # Case A: ModuleSnap (Cruise Ship Dock 0x31A5448E)
    if 'ModuleSnap' in mode:
        if placed_ferry_terminal_xy is None:
            return {
                'unitId': facility['unitId'],
                'name': facility['name'],
                'stage1_pathFilterPassed': None,
                'stage2_candidateCount': 0,
                'stage3_validCount': 0,
                'eliminatedAtStage': 'stage2_module_snap_requires_placed_ferry_terminal',
                'reason': (
                    '0x0C899F2F (ModuleSnap) dispatches to GetModuleOrPointSnapPoints (0x7A8C20), '
                    'not GetInPathSnapPoints; requires an already-placed Ferry Terminal (0xC6C4E7D7).'
                ),
            }
        dist = math.hypot(cx - placed_ferry_terminal_xy[0], cy - placed_ferry_terminal_xy[1])
        limit = facility['maxParentModuleDistanceMeters_0x0C8EE92F'] or 72.0
        ok = dist <= limit
        return {
            'unitId': facility['unitId'],
            'name': facility['name'],
            'stage1_pathFilterPassed': None,
            'stage2_candidateCount': 1,
            'stage3_validCount': 1 if ok else 0,
            'eliminatedAtStage': None if ok else 'stage3_check_placement_parent_distance_0x7B0143',
            'reason': (
                f'Snaps to Ferry Terminal dock slot (dist={dist:.2f}m <= {limit:.2f}m).'
                if ok
                else f'Rejected by 0x7B0143 (err |= 0x40): dist={dist:.2f}m > {limit:.2f}m.'
            ),
        }

    # Case B: RoadsideSnapFallback (Passenger Train Station 0x8357B87F)
    if 'RoadsideSnap' in mode:
        has_road = any(p['pathId'] not in ('0x04F90CCD', '0xF2C46AA3', '0x7B7A0394') for p in authored_paths)
        has_rail = any(p['pathId'] in ('0x7B7A0394', '0x7BCA0112') for p in authored_paths)
        ok = has_road and has_rail
        return {
            'unitId': facility['unitId'],
            'name': facility['name'],
            'stage1_pathFilterPassed': has_road,
            'stage2_candidateCount': 1 if has_road else 0,
            'stage3_validCount': 1 if ok else 0,
            'eliminatedAtStage': (
                None
                if ok
                else (
                    'stage2_roadside_snap_requires_city_road'
                    if not has_road
                    else 'stage3_rear_rail_subpath_requires_0x7B7A0394'
                )
            ),
            'reason': (
                'Front snaps to city road via 0x79F558 RoadsideSnap; rear connects to 0x7B7A0394 rail.'
                if ok
                else 'Requires both a city road for front RoadsideSnap and 0x7B7A0394 rail tracks for rear sub-path.'
            ),
        }

    # Case C: InPathSnap (Ferry Terminal 0xC6C4E7D7 & Cargo Ship Dock 0xE0D7286F)
    search_r = facility['callerSearchRadiusMeters']
    clearance = facility['inPathEndpointClearanceMeters_0x0DC08E55']

    # Stage 1: spatial + path-mask filter [0xFE9C1C..0xFE9C3B]
    stage1_paths = []
    for p in authored_paths:
        px0, py0 = p['startXY']
        px1, py1 = p['endXY']
        seg_dx, seg_dy = px1 - px0, py1 - py0
        seg_len_sq = seg_dx * seg_dx + seg_dy * seg_dy
        t = 0.0 if seg_len_sq == 0.0 else max(0.0, min(1.0, ((cx - px0) * seg_dx + (cy - py0) * seg_dy) / seg_len_sq))
        proj_x = px0 + t * seg_dx
        proj_y = py0 + t * seg_dy
        dist = math.hypot(cx - proj_x, cy - proj_y)
        if dist <= search_r:
            stage1_paths.append((p, proj_x, proj_y, dist, math.sqrt(seg_len_sq), t))

    if not stage1_paths:
        return {
            'unitId': facility['unitId'],
            'name': facility['name'],
            'stage1_pathFilterPassed': False,
            'stage2_candidateCount': 0,
            'stage3_validCount': 0,
            'eliminatedAtStage': 'stage1_spatial_or_path_mask_search',
            'reason': f'No EcoPath within caller searchRadius={search_r:.2f}m of cursor {cursor_xy}.',
        }

    # Stage 2: GetInPathSnapPoints (0x7A5270) iterates ZoningLots (blocked by 0xB0861DD7 at 0x6F5354!)
    stage2_candidates = []
    blocked_by_no_zoning_lots = []
    blocked_by_endpoint_clearance = []
    for p, proj_x, proj_y, dist, total_len, t in stage1_paths:
        if not p['generatesZoningLots']:
            blocked_by_no_zoning_lots.append(p['pathId'])
            continue
        dist_start = t * total_len
        dist_end = (1.0 - t) * total_len
        if dist_start <= clearance or dist_end <= clearance:
            blocked_by_endpoint_clearance.append(p['pathId'])
            continue
        stage2_candidates.append((p, proj_x, proj_y))

    if not stage2_candidates:
        elim = (
            'stage2_zoning_lot_table_empty_due_to_0xB0861DD7_at_0x6F5354'
            if blocked_by_no_zoning_lots
            else 'stage2_inpath_endpoint_clearance_0x7A58A1'
        )
        reason = (
            f"Path(s) {blocked_by_no_zoning_lots} passed Stage 1 path filter, but carry 0xB0861DD7 in "
            f"0x0D6498E8 so ZoningLotMgr (0x6F5354) skipped 0x6F4D30 ZoningLot creation (even when "
            f"cParcels exist); GetInPathSnapPoints (0x7A5471) found 0 ZoningLots."
            if blocked_by_no_zoning_lots
            else f'Candidate within {clearance:.1f}m of path endpoint (rejected at 0x7A58A1).'
        )
        return {
            'unitId': facility['unitId'],
            'name': facility['name'],
            'stage1_pathFilterPassed': True,
            'stage2_candidateCount': 0,
            'stage3_validCount': 0,
            'eliminatedAtStage': elim,
            'reason': reason,
        }

    # Stage 3: FilterSnapPoints (0x7A4DC0) -> CheckPlacement (0x7B1A10 -> 0x7AFD30)
    half_w = facility['lotSize'][0] * 0.5
    half_h = facility['lotSize'][1] * 0.5
    off_x, off_y = facility['lotOffset']
    slope_lim = min(facility['slopeLimits_0x0C070D16_17'])
    valid = []
    last_err = None
    for p, sx, sy in stage2_candidates:
        if facility['checkParentModuleDistance_0x0C8EE89B']:
            limit = facility['maxParentModuleDistanceMeters_0x0C8EE92F'] or 600.0
            if placed_trade_port_xy is None:
                last_err = ('stage3_missing_parent_trade_port_0x5EB0017E', 'Requires placed parent Trade Port.')
                continue
            pdist = math.hypot(sx - placed_trade_port_xy[0], sy - placed_trade_port_xy[1])
            if pdist > limit:
                last_err = (
                    'stage3_check_placement_parent_distance_0x7B0143',
                    f'Parent Trade Port distance {pdist:.2f}m > {limit:.2f}m (err |= 0x40).',
                )
                continue
        corners = [
            (sx + off_x - half_w, sy + off_y - half_h),
            (sx + off_x + half_w, sy + off_y - half_h),
            (sx + off_x + half_w, sy + off_y + half_h),
            (sx + off_x - half_w, sy + off_y + half_h),
        ]
        if any(not (min_x <= x <= max_x and min_y <= y <= max_y) for x, y in corners):
            last_err = (
                'stage3_check_placement_world_bounds_0x7B0203',
                f'4-corner lot footprint exceeds GetWorldBounds {world_bounds_xy} (err |= 0x08).',
            )
            continue
        if max_corner_slope > slope_lim:
            last_err = (
                'stage3_check_placement_slope_0x7B055D',
                f'Corner slope {max_corner_slope:.2f} > limit {slope_lim:.2f} (err |= 0x20).',
            )
            continue
        valid.append({'pathId': p['pathId'], 'snapXY': [round(sx, 2), round(sy, 2)]})

    return {
        'unitId': facility['unitId'],
        'name': facility['name'],
        'stage1_pathFilterPassed': True,
        'stage2_candidateCount': len(stage2_candidates),
        'stage3_validCount': len(valid),
        'eliminatedAtStage': None if valid else (last_err[0] if last_err else 'stage3_unknown'),
        'reason': (
            f'Valid InPathSnap on {[v["pathId"] for v in valid]}.'
            if valid
            else (last_err[1] if last_err else 'Rejected in CheckPlacement.')
        ),
    }


def parse_egb_transport_summary(egb_bytes: bytes) -> dict[str, Any]:
    """Parse units and EcoPathSet v6 spline geometry from a decompressed .egb buffer."""
    pos = 0

    def u32() -> int:
        nonlocal pos
        val = struct.unpack_from('>I', egb_bytes, pos)[0]
        pos += 4
        return val

    def i32() -> int:
        nonlocal pos
        val = struct.unpack_from('>i', egb_bytes, pos)[0]
        pos += 4
        return val

    def f32() -> float:
        nonlocal pos
        val = struct.unpack_from('>f', egb_bytes, pos)[0]
        pos += 4
        return val

    def slots() -> tuple[int, set[int]]:
        cnt = u32()
        nf = u32()
        return cnt, {u32() for _ in range(nf)}

    ver = u32()
    pos += 8
    addons = u32()
    pos += addons * 8
    env = u32()
    skills = u32()
    pos += skills * 8
    pos += 8
    if ver <= 18:
        u32()
    nmaps = u32()
    mver = u32()
    for _ in range(nmaps):
        _mid = u32()
        mcnt = u32()
        pos += mcnt * 4 + (8 if mver == 4 else 4)

    unit_cnt = u32()
    _max_slots = u32()
    _uver = u32()
    units = []
    for _ in range(unit_cnt):
        slot = u32()
        uid_prop = u32()
        inst_uid = u32()
        pos += 16
        fl = struct.unpack_from('>H', egb_bytes, pos)[0]
        pos += 2
        if fl & 1:
            pos += 4
        if fl & 2:
            pos += 36
        upos = (round(f32(), 2), round(f32(), 2), round(f32(), 2)) if (fl & 4) else (0.0, 0.0, 0.0)
        pos += 16
        nbins = u32()
        pos += nbins * 8
        nconns = u32()
        conns = [u32() for _ in range(nconns)]
        units.append({'slot': slot, 'entryId': f'0x{uid_prop:08X}', 'uid': inst_uid, 'pos': list(upos), 'connections': conns})

    _pver = u32()
    npts, _fpts = slots()
    pts = [(f32(), f32(), f32()) for _ in range(npts)]
    ntans, _ftans = slots()
    pos += ntans * 12
    nsegs, fsegs = slots()
    segs = []
    for idx in range(nsegs):
        if idx in fsegs:
            continue
        segs.append([i32() for _ in range(7)])
    pdata = u32()
    pos += pdata * 16
    npaths, fpaths = slots()
    paths = {}
    for idx in range(npaths):
        if idx in fpaths:
            continue
        pid = u32()
        pos += 20
        paths[idx] = pid

    path_summaries = []
    for slot_idx, pid in sorted(paths.items()):
        psegs = [s for s in segs if s[6] == slot_idx]
        if not psegs:
            continue
        xs = [pts[s[0]][0] for s in psegs] + [pts[s[1]][0] for s in psegs]
        ys = [pts[s[0]][1] for s in psegs] + [pts[s[1]][1] for s in psegs]
        zs = [pts[s[0]][2] for s in psegs] + [pts[s[1]][2] for s in psegs]
        path_summaries.append(
            {
                'slot': slot_idx,
                'entryId': f'0x{pid:08X}',
                'segmentCount': len(psegs),
                'xRange': [round(min(xs), 2), round(max(xs), 2)],
                'yRange': [round(min(ys), 2), round(max(ys), 2)],
                'zRange': [round(min(zs), 2), round(max(zs), 2)],
                'startPoint': [round(v, 2) for v in pts[psegs[0][0]]],
                'endPoint': [round(v, 2) for v in pts[psegs[-1][1]]],
            }
        )

    portal_ids = {
        f'0x{UNIT_TRADING_CITY_CONN:08X}',
        f'0x{UNIT_PORTAL_ROAD:08X}',
        f'0x{UNIT_PORTAL_RAIL:08X}',
        f'0x{UNIT_PORTAL_BOAT:08X}',
        f'0x{UNIT_PORTAL_AIR:08X}',
    }
    return {
        'version': ver,
        'environment': f'0x{env:08X}',
        'unitCount': len(units),
        'portalUnits': [u for u in units if u['entryId'] in portal_ids],
        'hasNearshoreSnapLane_0x04F90CCD': any(p['entryId'] == '0x04F90CCD' for p in path_summaries),
        'hasOffshoreShippingLane_0xF2C46AA3': any(p['entryId'] == '0xF2C46AA3' for p in path_summaries),
        'hasTrainTracks_0x7B7A0394': any(p['entryId'] == '0x7B7A0394' for p in path_summaries),
        'paths': path_summaries,
    }


def audit_retail_packages(game_root: Path) -> dict[str, Any]:
    """Load facility/path contracts and Cape Trinity East (031BDB87) layout from retail SimCity."""
    pkg_candidates = [
        game_root / 'SimCityData' / 'SimCity_Game.package',
        game_root / 'SimCityData' / 'SimCityDataEP1.package',
        game_root / 'SimCityUserData' / 'EcoGame' / 'SimCity-Scripts_287520926.package',
        game_root / 'SimCityUserData' / 'EcoGame' / 'SimCityDLCEP1-Scripts_287520926.package',
    ]
    bags: dict[tuple[int, int], dict[int, tuple[str, int, Any]]] = {}
    cape_trinity_east_egb: bytes | None = None

    for pkg_path in pkg_candidates:
        if not pkg_path.exists():
            continue
        wanted = {PROP_TYPE_ID, EGB_RESOURCE_TYPE_ID} if pkg_path.name == 'SimCityDataEP1.package' else {PROP_TYPE_ID}
        for t, g, inst, dec in iter_dbpf_entries(pkg_path.read_bytes(), wanted):
            if t == PROP_TYPE_ID:
                bags[(g, inst)] = parse_property_bag(dec)
            elif (
                t == EGB_RESOURCE_TYPE_ID
                and g == CAPE_TRINITY_META_GROUP
                and inst == CAPE_TRINITY_EAST_EGB_INSTANCE
            ):
                cape_trinity_east_egb = gzip.decompress(dec)

    facilities = []
    for uid, label in (
        (UNIT_FERRY_TERMINAL, 'Ferry Terminal'),
        (UNIT_CARGO_SHIP_DOCK, 'Cargo Ship Dock'),
        (UNIT_CRUISE_SHIP_DOCK, 'Cruise Ship Dock'),
        (UNIT_PASSENGER_TRAIN_STATION, 'Passenger Train Station'),
    ):
        sim_eff, _ = resolve_effective_bag(bags, 0x40E0C000, uid)
        nonsim_eff, _ = resolve_effective_bag(bags, 0x40E1C000, uid)
        facilities.append(classify_facility_contract(uid, label, sim_eff, nonsim_eff))

    ecopaths = []
    for pid, label in (
        (PATH_NEARSHORE_FERRY_SNAP_LANE, 'Nearshore Ferry / Dock Snap Lane'),
        (PATH_OFFSHORE_SHIPPING_LANE, 'Offshore Regional Shipping Lane'),
        (PATH_TRAIN_TRACKS, 'Train Tracks'),
        (PATH_TRAIN_BRIDGE_TUNNEL, 'Train Bridge / Tunnel'),
    ):
        sim_eff, _ = resolve_effective_bag(bags, 0x40E0C400, pid)
        nonsim_eff, _ = resolve_effective_bag(bags, 0x40E1C400, pid)
        ecopaths.append(classify_ecopath_contract(pid, label, sim_eff, nonsim_eff))

    # Replay R1 (only 0xF2C46AA3 at X=-220) vs R2 (0x04F90CCD nearshore + 0xF2C46AA3 offshore + 0x7B7A0394 rail)
    r1_paths = [
        {
            'pathId': '0x017A430A',
            'startXY': (2048.0, -4096.0),
            'endXY': (2048.0, 4096.0),
            'generatesZoningLots': False,
        },
        {
            'pathId': '0xF2C46AA3',
            'startXY': (-220.0, -3500.0),
            'endXY': (-220.0, 3500.0),
            'generatesZoningLots': False,
        },
    ]
    r2_paths = [
        *r1_paths,
        {
            'pathId': '0x04F90CCD',
            'startXY': (-160.0, -3500.0),
            'endXY': (-160.0, 3500.0),
            'generatesZoningLots': True,
        },
        {
            'pathId': '0x06191B6F',
            'startXY': (1800.0, -500.0),
            'endXY': (1800.0, 500.0),
            'generatesZoningLots': True,
        },
        {
            'pathId': '0x7B7A0394',
            'startXY': (2112.0, -4096.0),
            'endXY': (2112.0, 4096.0),
            'generatesZoningLots': True,
        },
    ]

    r1_replay = [
        simulate_facility_snap_pipeline(
            f,
            r1_paths,
            cursor_xy=(-180.0, 0.0),
            placed_ferry_terminal_xy=None,
            placed_trade_port_xy=(120.0, 0.0),
        )
        for f in facilities
    ]
    r2_replay = [
        simulate_facility_snap_pipeline(
            f,
            r2_paths,
            cursor_xy=(1800.0, 0.0) if f['unitId'] == '0x8357B87F' else (-160.0, 0.0),
            placed_ferry_terminal_xy=(-160.0, 0.0),
            placed_trade_port_xy=(120.0, 0.0),
        )
        for f in facilities
    ]

    return {
        'gameRoot': str(game_root),
        'facilityContracts': facilities,
        'ecoPathContracts': ecopaths,
        'capeTrinityEast031BDB87': (
            parse_egb_transport_summary(cape_trinity_east_egb) if cape_trinity_east_egb else None
        ),
        'halfCoastR1Replay': r1_replay,
        'halfCoastR2Replay': r2_replay,
        'cityCardUiRegistryNote': {
            'launcherRegistryTgi': '0x67771F5C:0x40464200:0x696447EA (SimCity_App.package)',
            'gameUiRegistryTgi': '0x67771F5C:0x40464200:0x7CCC548C (SimCity_Game.package)',
            'currentHalfCoastFields': {'rail': 'false', 'shipping': 'false'},
            'requiredR2Fields': {'rail': 'true', 'shipping': 'true'},
        },
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--game-root', type=Path, help='Retail SimCity installation directory')
    parser.add_argument('--exe', type=Path, help='Unpacked SimCity.exe or 0x400000 memory image')
    parser.add_argument('--egb', type=Path, help='Optional standalone .egb (raw or gzipped) to inspect')
    parser.add_argument('--out', type=Path, help='Optional JSON output path')
    args = parser.parse_args()

    report: dict[str, Any] = {}
    if args.exe:
        report['exeAudit'] = audit_snap_exe_sites(args.exe)
    if args.game_root:
        report['retailAudit'] = audit_retail_packages(args.game_root)
    if args.egb:
        raw = args.egb.read_bytes()
        egb_bytes = gzip.decompress(raw) if raw[:2] == b'\x1f\x8b' else raw
        report['egbAudit'] = parse_egb_transport_summary(egb_bytes)

    rendered = json.dumps(report, indent=2, ensure_ascii=False) + '\n'
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(rendered, encoding='utf-8', newline='\n')
    else:
        print(rendered, end='')


if __name__ == '__main__':
    main()

"""Static behavior assembly, SpecialiseUnitRule evaluator, and multi-edge closure slicer.

Reconstructs SimCity (2013) unit behavior assemblies directly from retail DBPF
packages (PropertyFile 0x00B1B104 + ERZ/AEB 5.2.14 0x08068AEB), evaluates
dynamic bin capacities/initial amounts (including the 0x00622694 [0, capacity]
clamp) and SpecialiseUnitRule (0x00601180 / ApplyData8 0x005FBA70), and slices
forward/backward behavioral closures across continuation, bin, flag, and
transport/sink edges.
"""
from __future__ import annotations

import argparse
from collections import defaultdict, deque
import json
import math
from pathlib import Path
import struct
from typing import Any
import zlib

IMAGE_BASE = 0x00400000
PROP_TYPE_ID = 0x00B1B104
AEB_TYPE_ID = 0x08068AEB

PROP_PARENT = 0x00B2CCCB
PROP_BUNDLES = (0x0A0209A2, 0x0A0209A3, 0x0A0209A4, 0x0A0209A5)
PROP_EXCLUDED_BUNDLES = 0x0A0209B2
PROP_INITIAL_UNIT_FLAGS = 0x0A88D179

PROP_PERIODIC_RULES = (0x08080D58, 0x08080D59, 0x08080D5A)
PROP_LIFECYCLE_BASE = 0x08327D48
PROP_LIFECYCLE_COUNT = 22  # 0x08327D48 ..= 0x08327D5D (cmp esi, 0x16 at 0x00621092)
PROP_PLAYER_CALLBACK_RULES = 0x0C614160

PROP_SINK_IDS = 0x0A2725CE
PROP_SINK_RULES = 0x0A2725CF
PROP_SINK_KEY_RESOURCES = 0x0AF38802
PROP_MAP_EMIT_BINS = 0x0A8E93B1
PROP_MAP_EMIT_MAPS = 0x0A8E93B2

PROP_FIXED_BIN_IDS = 0x07E0AD23
PROP_FIXED_BIN_CAPS = 0x07E0AD24
PROP_FIXED_BIN_INITS = 0x08635E12

PROP_DYN_CAP_BINS = 0x0A6FE749
PROP_DYN_CAP_PROPS = 0x0A6FE74A
PROP_DYN_CAP_MULTS = 0x0A6FE74D

PROP_DYN_INIT_BINS = 0x0A6FE74B
PROP_DYN_INIT_PROPS = 0x0A6FE74C
PROP_DYN_INIT_MULTS = 0x0A6FE74E

SCOPE_NAMES = ("local", "nearby", "map", "global")

# Binary-verified cEcoUnitRule (sizeof = 0x9C at 0x005FFD30) serialized in AEB 5.2.14:
# raw[0..32] = bytes 0x00..0x83, raw[33] = transport_ops.size() (@0x84),
# raw[34] = transport_id (@0x94), raw[35] = handler_id (@0x98).
UNIT_RULE_RAW_LAYOUT: dict[str, Any] = {
    "sizeofInMemory": 0x9C,
    "copyCtorVa": "0x005FFD30",
    "words": {
        0: "rule_id (+0x00)",
        1: "rule_flags (+0x04)",
        2: "schedule_phase (+0x08)",
        3: "local_ops_pool_offset (+0x0C)",
        4: "local_ops_count (+0x10)",
        5: "nearby_ops_pool_offset (+0x14)",
        6: "nearby_ops_count (+0x18)",
        7: "map_ops_pool_offset (+0x1C)",
        8: "map_ops_count (+0x20)",
        9: "global_ops_pool_offset (+0x24)",
        10: "global_ops_count (+0x28)",
        11: "from_bin_ops_pool_offset (+0x2C)",
        12: "from_bin_ops_count (+0x30)",
        13: "flags_payload_pool_offset (+0x34)",
        14: "map_quadrant (+0x38, op=15 clamped 0..3)",
        15: "min_scale (+0x3C, op=5)",
        16: "max_scale (+0x40, op=6)",
        17: "dynamic_scale_source_id (+0x44, bits 18..19)",
        18: "success_delay (+0x48, op=18)",
        19: "success_rule_id (+0x4C)",
        22: "fail_delay (+0x58, op=19)",
        23: "fail_rule_id (+0x5C)",
        26: "spawn_unit_id (+0x68, op=28, bits 20..21)",
        27: "spawn_offset_x (+0x6C, op=17)",
        28: "spawn_offset_y (+0x70, op=17)",
        29: "spawn_offset_z (+0x74, op=17)",
        30: "model_state (+0x78 -> [unit+0x2AC])",
        31: "rate_limit_or_gate (+0x7C, checked at 0x006208A4)",
        33: "transport_ops_count (+0x84 vector<TransportOp>)",
        34: "transport_id (+0x94, op=29)",
        35: "handler_id (+0x98)",
    },
}

EXE_BEHAVIOR_SITES: tuple[dict[str, Any], ...] = (
    {
        "name": "cEcoUnitTemplate_Init_BundleOrder_0x622280",
        "va": 0x00622280,
        "expectedHex": "75e08b4d003bcb742f8b118b52288d44241050682f527109ffd285c0741a8b44",
        "role": "Loads Main Unit Bag before 0x0A0209A2..A5 bundles minus 0x0A0209B2 exclusions",
    },
    {
        "name": "cEcoUnitTemplate_Init_ClampInitial_0x622694",
        "va": 0x00622694,
        "expectedHex": "8b4c24288b118b4432048d0c328b51088bf82bfac1ff1f8bda33d823fbf7d833",
        "role": "Clamps every bin initial amount to [0, capacity] after fixed + dynamic bin tables",
    },
    {
        "name": "cEcoUnitTemplate_LoadFromBag_Events22_0x621088",
        "va": 0x00621088,
        "expectedHex": "feffff8b7d0c8b5c241c33f68b55088d8e487d3208515257568bcbe8f8ceffff",
        "role": "Iterates all 22 lifecycle/custom event slots 0x08327D48..0x08327D5D (cmp esi, 0x16)",
    },
    {
        "name": "cEcoUnitTemplate_LoadFromBag_DynBins_0x621380",
        "va": 0x00621380,
        "expectedHex": "8401000020000000c784248c0100000bade007c784249001000031000000c784",
        "role": "Loads dynamic capacity (0x0A6FE749/4A/4D) and dynamic initial fill (0x0A6FE74B/4C/4E) tables",
    },
    {
        "name": "SpecialiseUnitRule_Entry_0x601180",
        "va": 0x00601180,
        "expectedHex": "83ec288b44244053558b6c244c5657508bcde899ebffff8b44244833ff3bc789",
        "role": "Clones cEcoUnitRule (0x5FFD30) and evaluates PropOp operations 0..29 against Main Unit Bag",
    },
    {
        "name": "SpecialiseUnitRule_ApplyData8_0x5FBA70",
        "va": 0x005FBA70,
        "expectedHex": "8b4424045683f8060f8705010000ff248588bb5f008b44240c8b4c2410394804",
        "role": "Applies PropOp.data8 modes 0..6 (input, output, both, neg-in, bitwise-not-out, in-and-not-out)",
    },
    {
        "name": "EvalRuleFlagsPayload_0x61E74D",
        "va": 0x0061E74D,
        "expectedHex": "8b50108b7814f7d723bb04020000f7d223d10b50180b781c89930002000089bb",
        "role": "Applies 64-byte FlagsPayload unit/global clear & set masks on rule commit",
    },
)

HOTEL_BUNDLES_W2: tuple[int, ...] = (
    0x5C74D18B,
    0xF90C8A94,
    0x37486456,
    0x44F5CF6C,
    0x0D19711A,
    0x234B6693,
    0x2B5A2BAF,
    0x362087BD,
    0x94480760,
    0xE62ECB66,
    0xC3EC8B4D,
    0x9957A6A5,
    0x7424049C,
    0xD07C5A04,
    0xF236BB93,
    0x729A6626,
    0x8748B5A5,
)

HOTEL_EXCLUDED_BUNDLES: tuple[int, ...] = (
    0xBC7613A3,
    0x30645625,
    0xBE47F5A2,
    0x7424049F,
    0x5D5EF1FE,
    0x5D5EF1FF,
    0xE15369A2,
    0x75D22FD2,
    0x75D22FD1,
    0x75D22FD0,
    0x352F4263,
    0x3A8263E0,
    0x3A8263E1,
    0x3A8263E2,
    0x3A8263E3,
    0x6827D125,
    0x6827D126,
    0x6827D127,
    0x6EA8E701,
    0x265FB8DD,
    0x265FB8DE,
    0x265FB8DF,
    0xC0672F54,
    0xC0672F55,
    0xC0672F57,
    0xC0672F56,
)

RESIDENCE_D3_BUNDLES: tuple[int, ...] = (
    0xD4C30C02,
    0x73782B22,
    0x568CCCA3,
    0xCC2A40B6,
    0xE64841C9,
    0x7C37AF27,
    0x4E7D5743,
    0xBAC96038,
    0x3B7284AB,
    0xEE66978E,
    0x351E43C1,
    0x999F8484,
    0x927C3F79,
    0x5D5EF1FF,
    0xA3F554BD,
    0xE2381694,
    0xCC2B572E,
    0x933F0FBF,
)


def hex32(val: int) -> str:
    return f"0x{val & 0xFFFFFFFF:08X}"


def unwrap_id(val: Any) -> int:
    if isinstance(val, tuple) and len(val) == 4 and val[0] == "Key":
        return int(val[3]) & 0xFFFFFFFF
    return int(val) & 0xFFFFFFFF


def decompress_refpack(data: bytes) -> bytes:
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
            start = len(out) - ref_off
            for i in range(ref_len):
                out.append(out[start + i])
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
            start = len(out) - ref_off
            for i in range(ref_len):
                out.append(out[start + i])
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
            start = len(out) - ref_off
            for i in range(ref_len):
                out.append(out[start + i])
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


def iter_dbpf_entries(pkg_path: Path):
    buf = pkg_path.read_bytes()
    if len(buf) < 68 or buf[:4] != b"DBPF":
        return
    index_count = struct.unpack_from("<I", buf, 36)[0]
    index_off = struct.unpack_from("<I", buf, 64)[0] or struct.unpack_from("<I", buf, 40)[0]
    pos = index_off
    flags = struct.unpack_from("<I", buf, pos)[0]
    pos += 4
    const_t = struct.unpack_from("<I", buf, pos)[0] if (flags & 1) else None
    if flags & 1:
        pos += 4
    const_g = struct.unpack_from("<I", buf, pos)[0] if (flags & 2) else None
    if flags & 2:
        pos += 4
    const_ih = struct.unpack_from("<I", buf, pos)[0] if (flags & 4) else None
    if flags & 4:
        pos += 4
    for _ in range(index_count):
        t = const_t if const_t is not None else struct.unpack_from("<I", buf, pos)[0]
        if const_t is None:
            pos += 4
        g = const_g if const_g is not None else struct.unpack_from("<I", buf, pos)[0]
        if const_g is None:
            pos += 4
        if const_ih is None:
            pos += 4
        inst = struct.unpack_from("<I", buf, pos)[0]
        pos += 4
        foff, csz_raw, msz = struct.unpack_from("<III", buf, pos)
        pos += 12
        ctype = struct.unpack_from("<H", buf, pos)[0]
        pos += 4
        csz = csz_raw & 0x7FFFFFFF
        yield t, g, inst, foff, csz, msz, ctype, buf


def extract_dbpf_payload(foff: int, csz: int, msz: int, ctype: int, buf: bytes) -> bytes:
    raw = buf[foff : foff + csz]
    if ctype == 0xFFFF or (len(raw) >= 2 and raw[1] == 0xFB and csz != msz):
        return decompress_refpack(raw)
    if ctype != 0 and csz != msz:
        try:
            return zlib.decompress(raw)
        except Exception:
            return decompress_refpack(raw)
    return raw


def parse_property_file(data: bytes) -> dict[int, tuple[str, int, Any]]:
    if len(data) < 4:
        return {}
    claimed_count = struct.unpack_from(">I", data, 0)[0]
    if claimed_count > 65536:
        return {}
    pos = 4
    n = len(data)
    props: dict[int, tuple[str, int, Any]] = {}

    def read_val(vtype: int, pflags: int, p: int) -> tuple[Any, int]:
        if vtype == 1:
            return (data[p] != 0), p + 1
        if vtype == 9:
            return struct.unpack_from(">i", data, p)[0], p + 4
        if vtype == 10:
            return struct.unpack_from(">I", data, p)[0], p + 4
        if vtype == 13:
            return struct.unpack_from(">f", data, p)[0], p + 4
        if vtype == 18:
            ln = struct.unpack_from(">I", data, p)[0]
            p += 4
            if ln == 0 and (pflags & 0x100):
                ln = data[p]
                p += 1
            return data[p : p + ln].decode("utf-8", errors="replace"), p + ln
        if vtype == 19:
            cnt = struct.unpack_from(">i", data, p)[0]
            p += 4
            return data[p : p + cnt * 2].decode("utf-16-be", errors="replace"), p + cnt * 2
        if vtype == 32:
            inst, tid, grp = struct.unpack_from(">III", data, p)
            return ("Key", tid, grp, inst), p + 12
        if vtype == 34:
            tbl, inst = struct.unpack_from(">II", data, p)
            return ("Text", tbl, inst), p + 8
        if vtype == 48:
            return struct.unpack_from(">2f", data, p), p + 8
        if vtype in (49, 50):
            return struct.unpack_from(">3f", data, p), p + 12
        if vtype in (51, 52):
            return struct.unpack_from(">4f", data, p), p + 16
        if vtype == 57:
            return struct.unpack_from(">6f", data, p), p + 24
        if vtype == 56:
            tf = struct.unpack_from(">H", data, p)[0]
            p += 2
            cnt = 3 if tf == 0x0C else (4 if tf == 0x0D else 12)
            unk = None
            if tf == 15:
                unk = struct.unpack_from(">f", data, p)[0]
                p += 4
            mat = struct.unpack_from(f">{cnt}f", data, p)
            p += cnt * 4
            return ("Transform", tf, unk, mat), p
        return None, -1

    parsed = 0
    while parsed < claimed_count and pos + 8 <= n:
        phash, ftype, pflags = struct.unpack_from(">IHH", data, pos)
        pos += 8
        if (pflags & 0x30) == 0:
            val, nxt = read_val(ftype, pflags, pos)
            if nxt < 0:
                break
            props[phash] = ("Scalar", ftype, val)
            pos = nxt
        elif (pflags & 0x40) == 0:
            acnt, _ = struct.unpack_from(">ii", data, pos)
            pos += 8
            vals = []
            ok = True
            for _ in range(acnt):
                val, nxt = read_val(ftype, 0, pos)
                if nxt < 0:
                    ok = False
                    break
                vals.append(val)
                pos = nxt
            if not ok:
                break
            props[phash] = ("Array", ftype, vals)
        else:
            props[phash] = ("Empty", ftype, [])
        parsed += 1
    return props


def decode_rule_flags(rule_flags: int) -> list[str]:
    tags: list[str] = []
    if rule_flags & (1 << 0):
        tags.append("phase_or_once_bit0")
    if rule_flags & ((1 << 3) | (1 << 4)):
        tags.append("map_scope_active")
    if rule_flags & ((1 << 5) | (1 << 6)):
        tags.append("implicit_rubble_slot4")
    if rule_flags & ((1 << 7) | (1 << 8)):
        tags.append("implicit_abandon_slot2")
    if rule_flags & (1 << 17):
        tags.append("nearby_single_target_61FE10")
    if rule_flags & ((1 << 18) | (1 << 19)):
        mode = (rule_flags >> 18) & 0x3
        tags.append(f"dynamic_scale_mode_{mode}")
    if rule_flags & ((1 << 20) | (1 << 21)):
        tags.append("spawn_unit")
    if rule_flags & (1 << 22):
        tags.append("sink_or_alert")
    if rule_flags & (1 << 23):
        tags.append("creates_transport")
    if rule_flags & (1 << 24):
        tags.append("requires_active_carrier")
    if rule_flags & (1 << 25):
        tags.append("nearby_scope_uses_active_carrier")
    if rule_flags & (1 << 27):
        tags.append("global_scope_uses_module_parent")
    if rule_flags & ((1 << 28) | (1 << 29)):
        tags.append("implicit_destroy_slot5")
    if rule_flags & (1 << 31):
        tags.append("nearby_scope_uses_connected_units")
    return tags


def decode_flags_payload(eight_u64: tuple[int, ...]) -> dict[str, int]:
    um, ue, uc, us, gm, ge, gc, gs = eight_u64
    return {
        "unitMask": um,
        "unitExpected": ue,
        "unitClear": uc,
        "unitSet": us,
        "globalMask": gm,
        "globalExpected": ge,
        "globalClear": gc,
        "globalSet": gs,
    }


def parse_aeb_5_2_14(data: bytes) -> dict[int, dict[str, Any]] | None:
    if len(data) < 17:
        return None
    pos = 0

    def ru32() -> int:
        nonlocal pos
        val = struct.unpack_from(">I", data, pos)[0]
        pos += 4
        return val

    def take(length: int) -> bytes:
        nonlocal pos
        end = pos + length
        if end > len(data):
            raise ValueError("AEB_TRUNCATED")
        chunk = data[pos:end]
        pos = end
        return chunk

    if (ru32(), ru32(), ru32()) != (5, 2, 14):
        return None
    if take(1)[0] != 0:
        return None
    unit_count = ru32()
    raw_rules: list[tuple[list[int], list[dict[str, Any]]]] = []
    for _ in range(unit_count):
        raw = list(struct.unpack_from(">34I", take(136), 0))
        t_ops = []
        for _ in range(raw[33]):
            sink_id, life, speed = struct.unpack_from(">Iff", take(12), 0)
            t_ops.append({"sink": sink_id, "life": life, "speed": speed})
        raw.append(ru32())  # raw[34]: transport_id
        raw.append(ru32())  # raw[35]: handler_id
        raw_rules.append((raw, t_ops))

    if ru32() != 5:
        raise ValueError("AEB_MAP_TAG")
    take(ru32() * 72)
    if ru32() != 8:
        raise ValueError("AEB_GLOBAL_TAG")
    take(ru32() * 104)
    if ru32() != 2:
        raise ValueError("AEB_ZONE_TAG")
    for _ in range(ru32()):
        take(21)
        for w in (12, 12, 8):
            take(ru32() * w)

    map_count = ru32()
    mappings: dict[int, int] = {}
    for _ in range(map_count):
        rid = ru32()
        mappings[rid] = ru32()

    sets: list[list[dict[str, Any]]] = []
    for _ in range(ru32()):
        ops = []
        for _ in range(ru32()):
            prop, mult, add, d32, d16, d8, op = struct.unpack_from(">IffIHBB", take(20), 0)
            ops.append(
                {
                    "property": prop,
                    "multiplier": mult,
                    "addend": add,
                    "data32": d32,
                    "data16": d16,
                    "data8": d8,
                    "operation": op,
                }
            )
        sets.append(ops)

    for _ in range(ru32()):
        take(ru32() * 20)

    pool = take(ru32())
    if pos != len(data):
        raise ValueError("AEB_TRAILING_BYTES")

    def pool_rows(off: int, cnt: int, width: int) -> bytes:
        if cnt == 0:
            return b""
        if off == 0xFFFFFFFF or off + cnt * width > len(pool):
            raise ValueError("AEB_POOL_BOUNDS")
        return pool[off : off + cnt * width]

    rules: dict[int, dict[str, Any]] = {}
    for raw, t_ops in raw_rules:
        rid = raw[0]
        res_ops_by_scope: list[list[dict[str, int]]] = [[], [], [], []]
        for scope in range(4):
            chunk = pool_rows(raw[3 + scope * 2], raw[4 + scope * 2], 12)
            for off in range(0, len(chunk), 12):
                res_id, inp, outp = struct.unpack_from("<Iii", chunk, off)
                res_ops_by_scope[scope].append(
                    {"scope": scope, "resource": res_id, "input": inp, "output": outp}
                )
        fb_ops = []
        fb_chunk = pool_rows(raw[11], raw[12], 8)
        for off in range(0, len(fb_chunk), 8):
            sf, tf, top, sres = struct.unpack_from("<BBHI", fb_chunk, off)
            fb_ops.append(
                {
                    "sourceFlags": sf,
                    "targetFlags": tf,
                    "sourceScope": sf & 0x0F,
                    "readRemainingCapacity": bool(sf & 0x10),
                    "targetScope": tf & 0x0F,
                    "writeMode": tf >> 4,
                    "targetOperation": top,
                    "sourceResource": sres,
                }
            )
        fp_decoded = None
        if raw[13] != 0xFFFFFFFF and raw[13] + 64 <= len(pool):
            fp_decoded = decode_flags_payload(struct.unpack_from("<8Q", pool, raw[13]))

        spawn_off = tuple(struct.unpack("<3f", struct.pack("<3I", raw[27], raw[28], raw[29])))
        rules[rid] = {
            "id": rid,
            "raw": raw,
            "ruleFlags": raw[1],
            "ruleFlagTags": decode_rule_flags(raw[1]),
            "phase": raw[2],
            "resOpsByScope": res_ops_by_scope,
            "fromBinOps": fb_ops,
            "flagsPayload": fp_decoded,
            "mapQuadrant": raw[14],
            "minScale": struct.unpack("<i", struct.pack("<I", raw[15]))[0],
            "maxScale": struct.unpack("<i", struct.pack("<I", raw[16]))[0],
            "dynamicScaleSource": raw[17],
            "successDelay": raw[18],
            "successRuleId": raw[19],
            "failDelay": raw[22],
            "failRuleId": raw[23],
            "spawnUnitId": raw[26],
            "spawnOffset": spawn_off,
            "modelState": raw[30],
            "transportOps": t_ops,
            "transportId": raw[34],
            "handlerId": raw[35],
            "propOps": [dict(op) for op in sets[mappings[rid]]] if rid in mappings else [],
        }
    return rules


def round_simcity_float_to_int(val: float) -> int:
    """Matches SimCity.exe magic-float rounding (+ 12582912.0f / 0x4B400000, sub 0xB4C00000) at 0x0060137B."""
    return int(round(val))


def apply_data8(res_op: dict[str, int], data8: int, value: int) -> bool:
    """Exact port of ApplyData8 (0x005FBA70, jump table 0x005FBB88)."""
    before = (res_op["input"], res_op["output"])
    if data8 == 0:
        res_op["input"] = value
    elif data8 == 1:
        res_op["output"] = value
    elif data8 == 2:
        res_op["input"] = value
        res_op["output"] = value
    elif data8 == 3:
        res_op["input"] = -value
        res_op["output"] = 0
    elif data8 == 4:
        res_op["input"] = 0
        res_op["output"] = -1 - value  # bitwise ~value in two's complement
    elif data8 in (5, 6):
        res_op["input"] = value
        res_op["output"] = -1 - value
    return (res_op["input"], res_op["output"]) != before


def specialise_unit_rule(
    rule: dict[str, Any], effective_props: dict[int, tuple[str, int, Any]]
) -> dict[str, Any]:
    """Exact port of SpecialiseUnitRule (0x00601180..0x00601594)."""
    cloned = {
        **rule,
        "resOpsByScope": [[dict(op) for op in sc] for sc in rule["resOpsByScope"]],
        "transportOps": [dict(t) for t in rule["transportOps"]],
        "appliedSpecializations": [],
    }
    for pop in rule.get("propOps", ()):
        prop_id = pop["property"]
        op = pop["operation"]
        d8 = pop["data8"]
        d16 = pop["data16"]
        mult = pop["multiplier"]
        add = pop["addend"]
        entry = effective_props.get(prop_id)
        if entry is None:
            cloned["appliedSpecializations"].append(
                {"property": hex32(prop_id), "operation": op, "status": "missing_preserves_default"}
            )
            continue
        kind, ftype, raw_val = entry
        scalar_val = raw_val[0] if (kind == "Array" and raw_val) else (None if kind != "Scalar" else raw_val)
        if scalar_val is None:
            continue

        changed = False
        if op in (0, 1, 2, 3, 4) and ftype == 13:
            scaled = float(scalar_val) * mult + add
            cloned["appliedSpecializations"].append(
                {
                    "property": hex32(prop_id),
                    "operation": op,
                    "status": "applied_condition_threshold",
                    "value": round_simcity_float_to_int(scaled) if op == 0 else scaled,
                }
            )
            continue

        if op in (5, 6, 7, 8, 9, 10) and ftype == 13:
            ival = round_simcity_float_to_int(float(scalar_val) * mult + add)
            if op == 5:
                changed = cloned["minScale"] != ival
                cloned["minScale"] = ival
            elif op == 6:
                changed = cloned["maxScale"] != ival
                cloned["maxScale"] = ival
            else:
                scope_idx = op - 7
                scope_ops = cloned["resOpsByScope"][scope_idx]
                if d16 < len(scope_ops):
                    changed = apply_data8(scope_ops[d16], d8, ival)
            cloned["appliedSpecializations"].append(
                {"property": hex32(prop_id), "operation": op, "data8": d8, "data16": d16, "value": ival, "changed": changed}
            )
        elif op in (11, 12, 13, 14, 27, 28, 29) and ftype == 32:
            kid = unwrap_id(scalar_val)
            if 11 <= op <= 14:
                scope_idx = op - 11
                scope_ops = cloned["resOpsByScope"][scope_idx]
                if d16 < len(scope_ops):
                    changed = scope_ops[d16]["resource"] != kid
                    scope_ops[d16]["resource"] = kid
            elif op == 27 and d16 < len(cloned["transportOps"]):
                changed = cloned["transportOps"][d16]["sink"] != kid
                cloned["transportOps"][d16]["sink"] = kid
            elif op == 28:
                changed = cloned["spawnUnitId"] != kid
                cloned["spawnUnitId"] = kid
            elif op == 29:
                changed = cloned["transportId"] != kid
                cloned["transportId"] = kid
            cloned["appliedSpecializations"].append(
                {"property": hex32(prop_id), "operation": op, "data16": d16, "key": hex32(kid), "changed": changed}
            )
        elif op in (15, 18, 19) and ftype == 9:
            ival = int(scalar_val)
            if op == 15:
                clamped_q = ival if 0 <= ival < 4 else 0
                changed = cloned["mapQuadrant"] != clamped_q
                cloned["mapQuadrant"] = clamped_q
            elif op == 18:
                changed = cloned["successDelay"] != ival
                cloned["successDelay"] = ival
            elif op == 19:
                changed = cloned["failDelay"] != ival
                cloned["failDelay"] = ival
            cloned["appliedSpecializations"].append(
                {"property": hex32(prop_id), "operation": op, "value": ival, "changed": changed}
            )
        elif op == 17 and ftype in (49, 50):
            vec = tuple(float(c) * mult + add for c in scalar_val)
            changed = cloned["spawnOffset"] != vec
            cloned["spawnOffset"] = vec
            cloned["appliedSpecializations"].append(
                {"property": hex32(prop_id), "operation": op, "value": vec, "changed": changed}
            )
        elif op == 26 and ftype == 48:
            v0 = float(scalar_val[0]) * mult + add
            v1 = float(scalar_val[1]) * mult + add
            if d16 < len(cloned["transportOps"]):
                top_entry = cloned["transportOps"][d16]
                changed = (top_entry["life"], top_entry["speed"]) != (v0, v1)
                top_entry["life"] = v0
                top_entry["speed"] = v1
            cloned["appliedSpecializations"].append(
                {"property": hex32(prop_id), "operation": op, "data16": d16, "value": [v0, v1], "changed": changed}
            )
    return cloned


def evaluate_unit_bins(
    ordered_bags: list[tuple[str, dict[int, tuple[str, int, Any]]]],
    main_unit_props: dict[int, tuple[str, int, Any]],
) -> dict[int, dict[str, Any]]:
    """Evaluates cEcoUnitTemplate::LoadFromBag + Init [0, capacity] clamp (0x00620DF0 / 0x00622694)."""
    bins: dict[int, dict[str, Any]] = {}

    def ensure_bin(res_id: int, owner: str) -> dict[str, Any]:
        if res_id not in bins:
            bins[res_id] = {
                "resource": res_id,
                "declaredBy": owner,
                "capacity": 0,
                "initialRaw": 0,
                "initialClamped": 0,
                "clamped": False,
                "sources": [],
            }
        return bins[res_id]

    def lookup_numeric_prop(prop_id: int) -> float | None:
        ent = main_unit_props.get(prop_id)
        if ent is None:
            return None
        kind, ftype, val = ent
        if kind == "Scalar" and ftype in (9, 10, 13):
            return float(val)
        if kind == "Array" and val and ftype in (9, 10, 13):
            return float(val[0])
        return None

    for bag_label, bag in ordered_bags:
        if PROP_FIXED_BIN_IDS in bag:
            r_ids = [unwrap_id(v) for v in bag[PROP_FIXED_BIN_IDS][2]]
            caps = list(bag.get(PROP_FIXED_BIN_CAPS, ("Empty", 9, []))[2])
            inits = list(bag.get(PROP_FIXED_BIN_INITS, ("Empty", 9, []))[2])
            for idx, r_id in enumerate(r_ids):
                b = ensure_bin(r_id, bag_label)
                if idx < len(caps):
                    b["capacity"] = int(caps[idx])
                if idx < len(inits):
                    b["initialRaw"] = int(inits[idx])
                b["sources"].append({"bag": bag_label, "kind": "fixed", "capacity": b["capacity"], "initial": b["initialRaw"]})

        if PROP_DYN_CAP_BINS in bag and PROP_DYN_CAP_PROPS in bag:
            r_ids = [unwrap_id(v) for v in bag[PROP_DYN_CAP_BINS][2]]
            p_ids = [unwrap_id(v) for v in bag[PROP_DYN_CAP_PROPS][2]]
            mults = list(bag.get(PROP_DYN_CAP_MULTS, ("Empty", 13, []))[2])
            for idx, r_id in enumerate(r_ids):
                if idx >= len(p_ids):
                    break
                prop_id = p_ids[idx]
                mult = float(mults[idx]) if idx < len(mults) else 1.0
                pval = lookup_numeric_prop(prop_id)
                if pval is not None:
                    b = ensure_bin(r_id, bag_label)
                    dcap = round_simcity_float_to_int(pval * mult)
                    b["capacity"] = dcap
                    b["sources"].append(
                        {"bag": bag_label, "kind": "dynamic_capacity", "property": hex32(prop_id), "multiplier": mult, "value": dcap}
                    )

        if PROP_DYN_INIT_BINS in bag and PROP_DYN_INIT_PROPS in bag:
            r_ids = [unwrap_id(v) for v in bag[PROP_DYN_INIT_BINS][2]]
            p_ids = [unwrap_id(v) for v in bag[PROP_DYN_INIT_PROPS][2]]
            mults = list(bag.get(PROP_DYN_INIT_MULTS, ("Empty", 13, []))[2])
            for idx, r_id in enumerate(r_ids):
                if idx >= len(p_ids):
                    break
                prop_id = p_ids[idx]
                mult = float(mults[idx]) if idx < len(mults) else 1.0
                pval = lookup_numeric_prop(prop_id)
                if pval is not None:
                    b = ensure_bin(r_id, bag_label)
                    dinit = round_simcity_float_to_int(pval * mult)
                    b["initialRaw"] = dinit
                    b["sources"].append(
                        {"bag": bag_label, "kind": "dynamic_initial", "property": hex32(prop_id), "multiplier": mult, "value": dinit}
                    )

    # 0x00622694..0x006226C5: clamp initial amount to [0, capacity]
    for b in bins.values():
        cap = max(0, int(b["capacity"]))
        raw_init = int(b["initialRaw"])
        clamped_val = min(max(0, raw_init), cap)
        b["initialClamped"] = clamped_val
        b["clamped"] = clamped_val != raw_init

    return bins


def collect_bag_roots(bag_label: str, bag: dict[int, tuple[str, int, Any]]) -> list[dict[str, Any]]:
    roots: list[dict[str, Any]] = []
    for ph in PROP_PERIODIC_RULES:
        if ph in bag:
            vals = bag[ph][2] if bag[ph][0] == "Array" else [bag[ph][2]]
            for v in vals:
                rid = unwrap_id(v)
                if rid:
                    roots.append({"bag": bag_label, "kind": "periodic", "property": hex32(ph), "ruleId": rid})

    for slot in range(PROP_LIFECYCLE_COUNT):
        ph = PROP_LIFECYCLE_BASE + slot
        if ph in bag:
            vals = bag[ph][2] if bag[ph][0] == "Array" else [bag[ph][2]]
            for v in vals:
                rid = unwrap_id(v)
                if rid:
                    roots.append(
                        {"bag": bag_label, "kind": f"lifecycle_slot_{slot}", "property": hex32(ph), "ruleId": rid}
                    )

    if PROP_PLAYER_CALLBACK_RULES in bag:
        vals = bag[PROP_PLAYER_CALLBACK_RULES][2] if bag[PROP_PLAYER_CALLBACK_RULES][0] == "Array" else [bag[PROP_PLAYER_CALLBACK_RULES][2]]
        for v in vals:
            rid = unwrap_id(v)
            if rid:
                roots.append({"bag": bag_label, "kind": "player_callback", "property": hex32(PROP_PLAYER_CALLBACK_RULES), "ruleId": rid})

    if PROP_SINK_IDS in bag and PROP_SINK_RULES in bag:
        s_ids = [unwrap_id(v) for v in bag[PROP_SINK_IDS][2]]
        s_rules = [unwrap_id(v) for v in bag[PROP_SINK_RULES][2]]
        s_keys = [unwrap_id(v) for v in bag.get(PROP_SINK_KEY_RESOURCES, ("Empty", 32, []))[2]]
        for idx, sid in enumerate(s_ids):
            rid = s_rules[idx] if idx < len(s_rules) else 0
            kres = s_keys[idx] if idx < len(s_keys) else 0
            if rid:
                roots.append(
                    {
                        "bag": bag_label,
                        "kind": "sink_receiver",
                        "sinkId": sid,
                        "keyResource": kres,
                        "ruleId": rid,
                    }
                )
    return roots


# Host-owned lifecycle unit_flags bits that act as host-to-component interface boundaries
# unless --expand-host-flags is requested:
# 11=Abandoned, 13=UnderConstruction, 14=Occupied/Active, 15=Rubble,
# 19=Powered/OpenToggle, 20=PlopProtected, 22=Vacant, 29=Operating/ShiftOpen.
HOST_LIFECYCLE_FLAG_BITS: frozenset[int] = frozenset({11, 13, 14, 15, 19, 20, 22, 29})
HOST_INTERFACE_BINS: frozenset[int] = frozenset(
    {
        0x7A19A243,  # ActiveBuilding
        0x5C74D18B,  # Density
        0xEBACEF66,  # UnderConstruction
        0x2BF942CF,  # Abandoned
        0x11161837,  # Rubble
    }
)


def slice_behavior_closure(
    rules: dict[int, dict[str, Any]],
    roots: list[dict[str, Any]],
    bins: dict[int, dict[str, Any]],
    target_resources: set[int] | None = None,
    target_rules: set[int] | None = None,
    initial_unit_flags: int = 0,
    expand_host_flags: bool = False,
    cut_bins: set[int] | None = None,
) -> dict[str, Any]:
    """Computes forward reachable closure and multi-edge backward/bidirectional slice."""
    root_ids = [r["ruleId"] for r in roots if r["ruleId"]]
    sink_to_rules: dict[int, list[int]] = defaultdict(list)
    rule_to_bags: dict[int, set[str]] = defaultdict(set)
    for r in roots:
        rid = r["ruleId"]
        if rid:
            rule_to_bags[rid].add(r["bag"])
        if r["kind"] == "sink_receiver" and r.get("sinkId") and rid:
            sink_to_rules[int(r["sinkId"])].append(rid)

    # 1. Forward continuation reachability from mounted roots
    forward_reached: list[int] = []
    seen_fwd: set[int] = set()
    missing_rules: set[int] = set()
    dq: deque[int] = deque(root_ids)
    while dq:
        rid = dq.popleft()
        if not rid or rid == 0xFFFFFFFF or rid in seen_fwd:
            continue
        if rid not in rules:
            missing_rules.add(rid)
            continue
        seen_fwd.add(rid)
        forward_reached.append(rid)
        r = rules[rid]
        for nxt in (r["successRuleId"], r["failRuleId"]):
            if nxt and nxt != 0xFFFFFFFF and nxt not in seen_fwd:
                rule_to_bags[nxt].update(rule_to_bags[rid])
                dq.append(nxt)

    # 2. Index writers/readers across forward-reachable rules
    bin_writers: dict[tuple[int, int], set[int]] = defaultdict(set)
    bin_readers: dict[tuple[int, int], set[int]] = defaultdict(set)
    flag_setters: dict[int, set[int]] = defaultdict(set)
    flag_waiters: dict[int, set[int]] = defaultdict(set)

    for rid in forward_reached:
        r = rules[rid]
        for scope_idx, sc_ops in enumerate(r["resOpsByScope"]):
            for op in sc_ops:
                res = op["resource"]
                inp, outp = op["input"], op["output"]
                if inp != 0 or outp < 0:
                    bin_readers[(scope_idx, res)].add(rid)
                if outp > 0 and outp != inp:
                    bin_writers[(scope_idx, res)].add(rid)
                elif inp > 0 and outp == 0:
                    bin_writers[(scope_idx, res)].add(rid)
        for fb in r["fromBinOps"]:
            bin_readers[(fb["sourceScope"], fb["sourceResource"])].add(rid)
        if (r["ruleFlags"] & ((1 << 18) | (1 << 19))) and r["dynamicScaleSource"]:
            if ((r["ruleFlags"] >> 18) & 0x3) in (0, 1):
                bin_readers[(0, r["dynamicScaleSource"])].add(rid)

        fp = r.get("flagsPayload")
        if fp:
            u_mod = fp["unitSet"] | fp["unitClear"]
            u_req = fp["unitMask"]
            bit = 0
            tmp = u_mod
            while tmp:
                if tmp & 1:
                    flag_setters[bit].add(rid)
                tmp >>= 1
                bit += 1
            bit = 0
            tmp = u_req
            while tmp:
                if tmp & 1:
                    flag_waiters[bit].add(rid)
                tmp >>= 1
                bit += 1

    # Directed edges u -> v ("u enables or continues into v")
    forward_edges: dict[int, set[tuple[int, str]]] = defaultdict(set)
    reverse_edges: dict[int, set[tuple[int, str]]] = defaultdict(set)

    def add_edge(src: int, dst: int, kind: str) -> None:
        if src != dst:
            forward_edges[src].add((dst, kind))
            reverse_edges[dst].add((src, kind))

    for rid in forward_reached:
        r = rules[rid]
        if r["successRuleId"] in seen_fwd:
            add_edge(rid, r["successRuleId"], "continuation_success")
        if r["failRuleId"] in seen_fwd:
            add_edge(rid, r["failRuleId"], "continuation_fail")
        for top in r["transportOps"]:
            sid = top["sink"]
            for s_rule in sink_to_rules.get(sid, ()):
                if s_rule in seen_fwd:
                    add_edge(rid, s_rule, f"local_sink:{hex32(sid)}")

    t_res = target_resources or set()
    t_rul = target_rules or set()
    c_bins = cut_bins or set()

    for key, writers in bin_writers.items():
        if key[0] == 0:  # Local unit bin coupling
            if key[1] in c_bins:
                continue
            if not expand_host_flags and key[1] in HOST_INTERFACE_BINS and key[1] not in t_res:
                continue
            for w in writers:
                for rd in bin_readers.get(key, ()):
                    add_edge(w, rd, f"local_bin:{hex32(key[1])}")

    for bit, setters in flag_setters.items():
        for s in setters:
            for wt in flag_waiters.get(bit, ()):
                same_bundle = bool(rule_to_bags.get(s, set()) & rule_to_bags.get(wt, set()))
                if not expand_host_flags and (bit in HOST_LIFECYCLE_FLAG_BITS or not same_bundle):
                    continue
                add_edge(s, wt, f"unit_flag_bit:{bit}")

    # 3. Seed target set
    seed_rules: set[int] = set()
    for rid in forward_reached:
        if rid in t_rul:
            seed_rules.add(rid)
            continue
        r = rules[rid]
        if any(op["resource"] in t_res for sc in r["resOpsByScope"] for op in sc):
            seed_rules.add(rid)
        elif any(fb["sourceResource"] in t_res for fb in r["fromBinOps"]):
            seed_rules.add(rid)

    if not seed_rules and not t_res and not t_rul:
        seed_rules = set(forward_reached)

    # Backward slice (all upstream prerequisites, relay gates, bin initializers/producers)
    slice_set: set[int] = set(seed_rules)
    bdq: deque[int] = deque(seed_rules)
    while bdq:
        cur = bdq.popleft()
        for prev_id, _kind in reverse_edges.get(cur, ()):
            if prev_id not in slice_set:
                slice_set.add(prev_id)
                bdq.append(prev_id)

    # Forward continuation completion from sliced rules (keep cleanup/return/release tails)
    cdq: deque[int] = deque(slice_set)
    while cdq:
        cur = cdq.popleft()
        r = rules[cur]
        for nxt in (r["successRuleId"], r["failRuleId"]):
            if nxt in seen_fwd and nxt not in slice_set:
                slice_set.add(nxt)
                cdq.append(nxt)

    # Identify required local bins, external contracts, and unclosed paths
    required_local_bins: set[int] = set()
    external_contracts: list[dict[str, Any]] = []
    unclosed_paths: list[dict[str, Any]] = []
    retained_bags: set[str] = set()

    for rid in sorted(slice_set):
        retained_bags.update(rule_to_bags.get(rid, set()))
        r = rules[rid]
        for op in r["resOpsByScope"][0]:
            required_local_bins.add(op["resource"])
            if op["resource"] not in bins:
                unclosed_paths.append(
                    {"rule": hex32(rid), "kind": "undeclared_local_bin", "resource": hex32(op["resource"])}
                )
        for fb in r["fromBinOps"]:
            if fb["sourceScope"] == 0:
                required_local_bins.add(fb["sourceResource"])
        for sc_idx in (1, 2, 3):
            for op in r["resOpsByScope"][sc_idx]:
                external_contracts.append(
                    {
                        "rule": hex32(rid),
                        "kind": f"scope_{SCOPE_NAMES[sc_idx]}_resource",
                        "resource": hex32(op["resource"]),
                        "input": op["input"],
                        "output": op["output"],
                    }
                )
        for top in r["transportOps"]:
            sid = top["sink"]
            if sid and sid not in sink_to_rules:
                external_contracts.append(
                    {
                        "rule": hex32(rid),
                        "kind": "external_transport_sink",
                        "sink": hex32(sid),
                        "transport": hex32(r["transportId"]),
                        "handler": hex32(r["handlerId"]),
                    }
                )
        fp = r.get("flagsPayload")
        if fp and fp["unitMask"]:
            req_mask = fp["unitMask"]
            exp_mask = fp["unitExpected"]
            for bit in range(64):
                if (req_mask >> bit) & 1:
                    want_one = bool((exp_mask >> bit) & 1)
                    init_one = bool((initial_unit_flags >> bit) & 1)
                    has_setter = any(s in slice_set for s in flag_setters.get(bit, set()))
                    if want_one and not init_one and not has_setter:
                        external_contracts.append(
                            {
                                "rule": hex32(rid),
                                "kind": "external_unit_flag_required",
                                "bit": bit,
                                "mask": f"0x{1 << bit:X}",
                            }
                        )

    for res_id in sorted(required_local_bins):
        if res_id in bins:
            retained_bags.add(bins[res_id]["declaredBy"])
            if bins[res_id]["clamped"]:
                unclosed_paths.append(
                    {
                        "kind": "clamped_initial_bin_amount",
                        "resource": hex32(res_id),
                        "capacity": bins[res_id]["capacity"],
                        "initialRaw": bins[res_id]["initialRaw"],
                        "initialClamped": bins[res_id]["initialClamped"],
                    }
                )

    for m_rid in sorted(missing_rules):
        unclosed_paths.append({"kind": "missing_rule_definition", "rule": hex32(m_rid)})

    zero_res_op_relays = [
        hex32(rid)
        for rid in sorted(slice_set)
        if all(len(sc) == 0 for sc in rules[rid]["resOpsByScope"])
    ]

    return {
        "forwardReachableCount": len(forward_reached),
        "slicedRuleCount": len(slice_set),
        "slicedRules": [hex32(x) for x in sorted(slice_set)],
        "zeroResOpRelaysPreserved": zero_res_op_relays,
        "retainedBundles": sorted(retained_bags),
        "requiredLocalBins": [
            {
                "resource": hex32(res_id),
                "declaredBy": bins[res_id]["declaredBy"] if res_id in bins else None,
                "capacity": bins[res_id]["capacity"] if res_id in bins else None,
                "initialClamped": bins[res_id]["initialClamped"] if res_id in bins else None,
                "clamped": bins[res_id]["clamped"] if res_id in bins else None,
            }
            for res_id in sorted(required_local_bins)
        ],
        "externalContracts": external_contracts,
        "unclosedPaths": unclosed_paths,
    }


def _va_to_offset(buf: bytes, va: int) -> int | None:
    if len(buf) < 0x200 or buf[:2] != b"MZ":
        off = va - IMAGE_BASE
        return off if 0 <= off < len(buf) else None
    pe_off = struct.unpack_from("<I", buf, 0x3C)[0]
    if pe_off + 24 > len(buf) or buf[pe_off : pe_off + 4] != b"PE\x00\x00":
        off = va - IMAGE_BASE
        return off if 0 <= off < len(buf) else None
    num_sections = struct.unpack_from("<H", buf, pe_off + 6)[0]
    opt_size = struct.unpack_from("<H", buf, pe_off + 20)[0]
    image_base = struct.unpack_from("<I", buf, pe_off + 24 + 28)[0]
    size_of_image = struct.unpack_from("<I", buf, pe_off + 24 + 56)[0]
    rva = va - image_base
    if rva < 0:
        return None
    if len(buf) >= size_of_image:
        return rva if rva < len(buf) else None
    sec_base = pe_off + 24 + opt_size
    for idx in range(num_sections):
        sh = sec_base + idx * 40
        vsize, vaddr, raw_size, raw_ptr = struct.unpack_from("<IIII", buf, sh + 8)
        span = max(vsize, raw_size)
        if vaddr <= rva < vaddr + span:
            cand = raw_ptr + (rva - vaddr)
            return cand if 0 <= cand < len(buf) else None
    return None


def audit_behavior_exe_sites(exe_path: Path) -> dict[str, Any]:
    buf = exe_path.read_bytes()
    checks = []
    matched = 0
    for site in EXE_BEHAVIOR_SITES:
        exp = bytes.fromhex(site["expectedHex"])
        off = _va_to_offset(buf, site["va"])
        actual = buf[off : off + len(exp)] if (off is not None and off + len(exp) <= len(buf)) else b""
        ok = actual == exp
        if ok:
            matched += 1
        checks.append(
            {
                "name": site["name"],
                "va": hex32(site["va"]),
                "matched": ok,
                "expectedHex": site["expectedHex"],
                "actualHex": actual.hex(),
                "role": site["role"],
            }
        )
    return {
        "binaryPath": str(exe_path),
        "matchedCount": matched,
        "totalChecks": len(checks),
        "allMatched": matched == len(checks),
        "unitRuleBinaryLayout": UNIT_RULE_RAW_LAYOUT,
        "sites": checks,
    }


class RetailBehaviorStore:
    """Loads retail Scripts + SimCity_Game/EP1 DBPF packages for static assembly & slicing."""

    def __init__(self, game_root: Path, catalog_path: Path | None = None) -> None:
        self.game_root = game_root
        self.records: dict[tuple[int, int, int], tuple[str, dict[int, tuple[str, int, Any]]]] = {}
        self.by_instance: dict[int, list[tuple[str, tuple[int, int, int], dict[int, tuple[str, int, Any]]]]] = defaultdict(list)
        self.rules: dict[int, tuple[str, dict[str, Any]]] = {}
        self.bin_names: dict[int, str] = {}

        if catalog_path and catalog_path.exists():
            cat = json.loads(catalog_path.read_text(encoding="utf-8"))
            for k, v in cat.get("names", {}).items():
                self.bin_names[int(k, 10)] = str(v)

        eco_dir = game_root / "SimCityUserData" / "EcoGame"
        data_dir = game_root / "SimCityData"
        latest_scripts: dict[str, tuple[int, Path]] = {}
        if eco_dir.exists():
            for pkg in eco_dir.glob("*-Scripts_*.package"):
                stem = pkg.name[: -len(".package")]
                prefix, ver_s = stem.rsplit("-Scripts_", 1)
                ver = int(ver_s)
                if prefix not in latest_scripts or ver > latest_scripts[prefix][0]:
                    latest_scripts[prefix] = (ver, pkg)

        pkg_list = [
            (prefix, path)
            for prefix, (_, path) in sorted(latest_scripts.items(), key=lambda x: (x[0] != "SimCity", x[0]))
        ]
        for extra in ("SimCity_Game.package", "SimCityDataEP1.package"):
            ep = data_dir / extra
            if ep.exists():
                pkg_list.append((extra, ep))

        for owner, ppath in pkg_list:
            for t, g, inst, foff, csz, msz, ctype, buf in iter_dbpf_entries(ppath):
                if t == AEB_TYPE_ID:
                    parsed_rules = parse_aeb_5_2_14(extract_dbpf_payload(foff, csz, msz, ctype, buf))
                    if parsed_rules:
                        for rid, r in parsed_rules.items():
                            self.rules[rid] = (owner, r)
                elif t == PROP_TYPE_ID:
                    pf = parse_property_file(extract_dbpf_payload(foff, csz, msz, ctype, buf))
                    if pf:
                        tgi = (t, g, inst)
                        self.records[tgi] = (owner, pf)
                        self.by_instance[inst].append((owner, tgi, pf))

    def bin_label(self, res_id: int) -> str:
        return f"{hex32(res_id)}({self.bin_names[res_id]})" if res_id in self.bin_names else hex32(res_id)

    def effective_props(self, tgi: tuple[int, int, int]) -> dict[int, tuple[str, int, Any]]:
        chain: list[dict[int, tuple[str, int, Any]]] = []
        seen: set[tuple[int, int, int]] = set()
        cur: tuple[int, int, int] | None = tgi
        while cur and cur in self.records and cur not in seen:
            seen.add(cur)
            _, pf = self.records[cur]
            chain.append(pf)
            parent = pf.get(PROP_PARENT)
            if not parent:
                break
            _, _, (_, pt, pg, pi) = parent
            cur = (pt or PROP_TYPE_ID, pg, pi)
        merged: dict[int, tuple[str, int, Any]] = {}
        for pf in reversed(chain):
            merged.update(pf)
        return merged

    def resolve_unit_tgi(self, spec: str) -> tuple[int, int, int]:
        parts = [int(p, 16) if not p.lower().startswith("0x") else int(p, 0) for p in spec.split(":")]
        if len(parts) == 3:
            tgi = (parts[0], parts[1], parts[2])
            if tgi in self.records:
                return tgi
        elif len(parts) == 2:
            tgi = (PROP_TYPE_ID, parts[0], parts[1])
            if tgi in self.records:
                return tgi
        elif len(parts) == 1:
            inst = parts[0]
            cands = [tgi for _o, tgi, _pf in self.by_instance.get(inst, ()) if (tgi[1] & 0xFFFF) == 0xC000]
            if not cands:
                cands = [tgi for _o, tgi, _pf in self.by_instance.get(inst, ())]
            if len(cands) == 1:
                return cands[0]
            if cands:
                # Prefer base/EP1 simulation groups (40E0C000 / 48E0C000 / 61EFC000) over graphics/UI
                cands.sort(key=lambda k: (k[1] not in (0x40E0C000, 0x48E0C000, 0x61EFC000), k[1]))
                return cands[0]
        raise ValueError(f"Unable to resolve unit TGI for '{spec}'")

    def slice_retail_unit(
        self,
        unit_spec: str,
        target_resources: set[int] | None = None,
        target_rules: set[int] | None = None,
        expand_host_flags: bool = False,
        extra_excluded_bundles: set[int] | None = None,
        cut_bins: set[int] | None = None,
    ) -> dict[str, Any]:
        unit_tgi = self.resolve_unit_tgi(unit_spec)
        unit_owner, _ = self.records[unit_tgi]
        main_props = self.effective_props(unit_tgi)

        excluded: set[int] = set(extra_excluded_bundles or set())
        if PROP_EXCLUDED_BUNDLES in main_props:
            excluded.update(unwrap_id(v) for v in main_props[PROP_EXCLUDED_BUNDLES][2])

        init_flags = 0
        if PROP_INITIAL_UNIT_FLAGS in main_props:
            for bit in main_props[PROP_INITIAL_UNIT_FLAGS][2]:
                b_int = int(bit)
                if 0 <= b_int < 64:
                    init_flags |= 1 << b_int

        ordered_bags: list[tuple[str, dict[int, tuple[str, int, Any]]]] = [
            (f"unit:{hex32(unit_tgi[1])}:{hex32(unit_tgi[2])}@{unit_owner}", main_props)
        ]
        mounted_bundles: list[str] = []
        for col_ph in PROP_BUNDLES:
            if col_ph not in main_props:
                continue
            for v in main_props[col_ph][2]:
                bid = unwrap_id(v)
                if bid in excluded:
                    continue
                for b_owner, b_tgi, _bpf in self.by_instance.get(bid, ()):
                    if (b_tgi[1] & 0xFFFF) == 0xC700:
                        lbl = f"{hex32(bid)}@{b_owner}"
                        ordered_bags.append((lbl, self.effective_props(b_tgi)))
                        mounted_bundles.append(lbl)

        bins = evaluate_unit_bins(ordered_bags, main_props)
        roots: list[dict[str, Any]] = []
        for lbl, bag in ordered_bags:
            roots.extend(collect_bag_roots(lbl, bag))

        specialized_rules: dict[int, dict[str, Any]] = {}
        dq: deque[int] = deque(r["ruleId"] for r in roots if r["ruleId"])
        while dq:
            rid = dq.popleft()
            if not rid or rid == 0xFFFFFFFF or rid in specialized_rules or rid not in self.rules:
                continue
            _, raw_rule = self.rules[rid]
            spec_rule = specialise_unit_rule(raw_rule, main_props)
            specialized_rules[rid] = spec_rule
            dq.extend([spec_rule["successRuleId"], spec_rule["failRuleId"]])

        closure = slice_behavior_closure(
            specialized_rules,
            roots,
            bins,
            target_resources=target_resources,
            target_rules=target_rules,
            initial_unit_flags=init_flags,
            expand_host_flags=expand_host_flags,
            cut_bins=cut_bins,
        )
        return {
            "unitTgi": f"{hex32(unit_tgi[0])}:{hex32(unit_tgi[1])}:{hex32(unit_tgi[2])}",
            "unitOwner": unit_owner,
            "initialUnitFlagsMask": f"0x{init_flags:X}",
            "mountedBundles": mounted_bundles,
            "excludedBundles": [hex32(x) for x in sorted(excluded)],
            "closure": closure,
        }

    def audit_plop_state_933f0fbf(self) -> dict[str, Any]:
        pf_933 = next(pf for _, (_, g, _), pf in self.by_instance[0x933F0FBF] if (g & 0xFFFF) == 0xC700)
        pf_182 = next(pf for _, (_, g, _), pf in self.by_instance[0x182D2924] if (g & 0xFFFF) == 0xC700)
        bins_933 = [unwrap_id(v) for v in pf_933[PROP_FIXED_BIN_IDS][2]]
        caps_933 = list(pf_933[PROP_FIXED_BIN_CAPS][2])
        inits_933 = list(pf_933[PROP_FIXED_BIN_INITS][2])
        bset = set(bins_933)

        cross_bundle_users: list[dict[str, Any]] = []
        for bid in RESIDENCE_D3_BUNDLES:
            for owner, tgi, _pf in self.by_instance.get(bid, ()):
                if (tgi[1] & 0xFFFF) != 0xC700:
                    continue
                eff = self.effective_props(tgi)
                roots = collect_bag_roots(hex32(bid), eff)
                dq: deque[int] = deque(r["ruleId"] for r in roots)
                seen: set[int] = set()
                while dq:
                    rid = dq.popleft()
                    if not rid or rid == 0xFFFFFFFF or rid in seen or rid not in self.rules:
                        continue
                    seen.add(rid)
                    _, rule = self.rules[rid]
                    dq.extend([rule["successRuleId"], rule["failRuleId"]])
                    hits = []
                    for sc_idx, sc_ops in enumerate(rule["resOpsByScope"]):
                        for op in sc_ops:
                            if op["resource"] in bset:
                                hits.append(
                                    {
                                        "kind": "ResOp",
                                        "scope": SCOPE_NAMES[sc_idx],
                                        "resource": self.bin_label(op["resource"]),
                                        "input": op["input"],
                                        "output": op["output"],
                                    }
                                )
                    for fb in rule["fromBinOps"]:
                        if fb["sourceResource"] in bset:
                            hits.append({"kind": "FromBinOp", "resource": self.bin_label(fb["sourceResource"])})
                    if hits:
                        cross_bundle_users.append(
                            {"bundle": hex32(bid), "owner": owner, "rule": hex32(rid), "touches": hits}
                        )

        roots_933 = collect_bag_roots("0x933F0FBF", pf_933)
        rule_partition = []
        dq933: deque[int] = deque(r["ruleId"] for r in roots_933)
        seen933: set[int] = set()
        while dq933:
            rid = dq933.popleft()
            if not rid or rid == 0xFFFFFFFF or rid in seen933 or rid not in self.rules:
                continue
            seen933.add(rid)
            _, r = self.rules[rid]
            dq933.extend([r["successRuleId"], r["failRuleId"]])
            fp = r["flagsPayload"]
            req_mask = fp["unitMask"] if fp else 0
            classification = (
                "passive_abandon_follower_bit11"
                if (req_mask & 0x800)
                else (
                    "passive_rubble_follower_bit15"
                    if (req_mask & 0x8000)
                    else "occupancy_or_reopen_state"
                )
            )
            rule_partition.append(
                {
                    "rule": hex32(rid),
                    "classification": classification,
                    "unitMask": f"0x{req_mask:X}",
                    "unitExpected": f"0x{fp['unitExpected']:X}" if fp else "0x0",
                    "unitClear": f"0x{fp['unitClear']:X}" if fp else "0x0",
                    "successRule": hex32(r["successRuleId"]) if r["successRuleId"] else None,
                    "failRule": hex32(r["failRuleId"]) if r["failRuleId"] else None,
                    "localOps": [
                        {
                            "resource": self.bin_label(op["resource"]),
                            "input": op["input"],
                            "output": op["output"],
                        }
                        for op in r["resOpsByScope"][0]
                    ],
                }
            )

        return {
            "plopStateBundle": "0x933F0FBF",
            "growthStateBundle": "0x182D2924",
            "declaredBins": [
                {"resource": self.bin_label(b), "capacity": caps_933[i], "initial": inits_933[i]}
                for i, b in enumerate(bins_933)
            ],
            "growthStateInitializesUnderConstruction": [
                hex32(r["ruleId"]) for r in collect_bag_roots("0x182D2924", pf_182) if r["kind"] == "lifecycle_slot_1"
            ],
            "rulePartition": rule_partition,
            "crossBundleReadersWriters": cross_bundle_users,
        }

    def audit_hotel_parameter_linkage(self) -> dict[str, Any]:
        target_props = {0x0E2660C6, 0x0A7917CB, 0x0AB985AA, 0x0E5468F3, 0x0E5467E7}
        consumers: dict[str, list[dict[str, Any]]] = {hex32(p): [] for p in sorted(target_props)}
        ordered_bags: list[tuple[str, dict[int, tuple[str, int, Any]]]] = []

        for bid in HOTEL_BUNDLES_W2:
            for owner, tgi, _pf in self.by_instance.get(bid, ()):
                if (tgi[1] & 0xFFFF) != 0xC700:
                    continue
                eff = self.effective_props(tgi)
                bag_lbl = f"{hex32(bid)}@{owner}"
                ordered_bags.append((bag_lbl, eff))
                for bins_ph, props_ph, mults_ph, kind in (
                    (PROP_DYN_CAP_BINS, PROP_DYN_CAP_PROPS, PROP_DYN_CAP_MULTS, "dynamic_capacity"),
                    (PROP_DYN_INIT_BINS, PROP_DYN_INIT_PROPS, PROP_DYN_INIT_MULTS, "dynamic_initial"),
                ):
                    if props_ph in eff:
                        r_ids = [unwrap_id(v) for v in eff.get(bins_ph, ("Empty", 32, []))[2]]
                        p_ids = [unwrap_id(v) for v in eff[props_ph][2]]
                        mults = list(eff.get(mults_ph, ("Empty", 13, []))[2])
                        for idx, pid in enumerate(p_ids):
                            if pid in target_props and idx < len(r_ids):
                                consumers[hex32(pid)].append(
                                    {
                                        "bundle": bag_lbl,
                                        "bindingKind": kind,
                                        "resource": self.bin_label(r_ids[idx]),
                                        "multiplier": float(mults[idx]) if idx < len(mults) else 1.0,
                                    }
                                )
                roots = collect_bag_roots(bag_lbl, eff)
                dq: deque[int] = deque(r["ruleId"] for r in roots)
                seen: set[int] = set()
                while dq:
                    rid = dq.popleft()
                    if not rid or rid == 0xFFFFFFFF or rid in seen or rid not in self.rules:
                        continue
                    seen.add(rid)
                    r_owner, rule = self.rules[rid]
                    dq.extend([rule["successRuleId"], rule["failRuleId"]])
                    for pop in rule["propOps"]:
                        if pop["property"] in target_props:
                            consumers[hex32(pop["property"])].append(
                                {
                                    "bundle": bag_lbl,
                                    "bindingKind": "rule_prop_op",
                                    "rule": hex32(rid),
                                    "ruleOwner": r_owner,
                                    "operation": pop["operation"],
                                    "data8": pop["data8"],
                                    "data16": pop["data16"],
                                    "multiplier": pop["multiplier"],
                                }
                            )

        def eval_scenario(rooms: int, scale_profit_props: bool) -> dict[str, Any]:
            native_rooms = 68.0
            scale_base = float(rooms) if scale_profit_props else native_rooms
            props: dict[int, tuple[str, int, Any]] = {
                0x0E2660C6: ("Scalar", 13, float(rooms)),
                0x0A7917CB: ("Scalar", 13, native_rooms),
                0x0AB985AA: ("Scalar", 13, scale_base / 2.0),
                0x0E5468F3: ("Scalar", 13, scale_base * 8.0),
                0x0E5467E7: ("Scalar", 13, native_rooms * 8.0),
            }
            eval_bins = evaluate_unit_bins(ordered_bags, props)
            open_guests = eval_bins[0x4E35BFA5]
            profit_bin = eval_bins[0xCF526BAE]
            r_shift = specialise_unit_rule(self.rules[0x4F8F0BED][1], props)
            r_thresh = specialise_unit_rule(self.rules[0x9C6E4AD8][1], props)
            return {
                "roomsRequested": rooms,
                "scaleProfitPropsWithRooms": scale_profit_props,
                "openGuestsW2Capacity": open_guests["capacity"],
                "openGuestsW2InitialRaw": open_guests["initialRaw"],
                "openGuestsW2InitialClamped": open_guests["initialClamped"],
                "openGuestsW2ClampedBy1000": open_guests["clamped"],
                "profitTokenCapacity": profit_bin["capacity"],
                "shiftStartupProfitGrant_4F8F0BED": r_shift["resOpsByScope"][0][0]["output"],
                "desirabilityThreshold25Pct_9C6E4AD8": r_thresh["resOpsByScope"][0][0]["input"],
                "maxCheckInsBeforeProfitSaturationAt2PerGuest": profit_bin["capacity"] // 2,
            }

        scenarios = [
            eval_scenario(20, False),
            eval_scenario(20, True),
            eval_scenario(68, False),
            eval_scenario(500, False),
            eval_scenario(500, True),
            eval_scenario(1000, False),
            eval_scenario(1000, True),
            eval_scenario(1200, True),
        ]

        return {
            "nativeRoomsW2": 68,
            "consumersByProperty": consumers,
            "crossGroupOmegaCoHazardIn94480760": {
                "bundle": "0x94480760@SimCityDLCEP1",
                "rule": "0x03231C7F",
                "successContinuation": "0xCCF91580 -> 0x7362794B (sets unit_flags |= 0x800 Abandoned unless bit 20 is set)",
            },
            "scenarios": scenarios,
        }

    def audit_zero_resop_relays(self) -> dict[str, Any]:
        # Verify residential return-home relay 5102FDFA -> 363704B5 and EP1 mall return C2BF00DB
        r_510 = self.rules[0x5102FDFA][1]
        r_363 = self.rules[0x363704B5][1]
        r_c2b = self.rules[0xC2BF00DB][1]
        mall_props = {0x0ACFFA64: ("Scalar", 48, (20.0, 20.0))}
        r_c2b_spec = specialise_unit_rule(r_c2b, mall_props)
        mini_rules = {0x5102FDFA: r_510, 0x363704B5: r_363}
        mini_roots = [{"bag": "0x999F8484", "kind": "sink_receiver", "sinkId": 0xBBAAD3D1, "ruleId": 0x5102FDFA}]
        mini_bins = {
            0xC34CE87F: {"declaredBy": "0x999F8484", "capacity": 600, "initialRaw": 0, "initialClamped": 0, "clamped": False},
            0x0439AD84: {"declaredBy": "0xD4C30C02", "capacity": 1000, "initialRaw": 0, "initialClamped": 0, "clamped": False},
        }
        sliced = slice_behavior_closure(
            mini_rules, mini_roots, mini_bins, target_resources={0xC34CE87F}
        )
        return {
            "residentialWorkerReturnRelay": {
                "entryRule": "0x5102FDFA",
                "entryLocalResOpCount": len(r_510["resOpsByScope"][0]),
                "successorRule": hex32(r_510["successRuleId"]),
                "slicedRules": sliced["slicedRules"],
                "zeroResOpRelaysPreserved": sliced["zeroResOpRelaysPreserved"],
            },
            "ep1MallShopperReturnTransport": {
                "rule": "0xC2BF00DB",
                "localResOpCount": len(r_c2b["resOpsByScope"][0]),
                "rawTransportOps": r_c2b["transportOps"],
                "specializedWith0ACFFA64_20_20": r_c2b_spec["transportOps"],
            },
        }


def build_full_audit(
    game_root: Path | None,
    exe_path: Path | None,
    catalog_path: Path | None,
    slice_unit: str | None = None,
    target_resources: set[int] | None = None,
    target_rules: set[int] | None = None,
    expand_host_flags: bool = False,
    extra_excluded_bundles: set[int] | None = None,
    cut_bins: set[int] | None = None,
) -> dict[str, Any]:
    report: dict[str, Any] = {}
    if exe_path is not None:
        report["exeVerification"] = audit_behavior_exe_sites(exe_path)
    if game_root is not None:
        store = RetailBehaviorStore(game_root, catalog_path)
        report["retailCounts"] = {
            "propertyRecords": len(store.records),
            "unitRules": len(store.rules),
            "catalogBinNames": len(store.bin_names),
        }
        if slice_unit is not None:
            report["unitSlice"] = store.slice_retail_unit(
                slice_unit,
                target_resources=target_resources,
                target_rules=target_rules,
                expand_host_flags=expand_host_flags,
                extra_excluded_bundles=extra_excluded_bundles,
                cut_bins=cut_bins,
            )
        else:
            report["plopState933F0FBFAudit"] = store.audit_plop_state_933f0fbf()
            report["hotelParameterLinkageAudit"] = store.audit_hotel_parameter_linkage()
            report["zeroResOpRelayVerification"] = store.audit_zero_resop_relays()
    return report


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game-root", type=Path, help="Path to SimCity install root")
    parser.add_argument("--exe", type=Path, help="Path to SimCity.exe or memory-mapped image")
    parser.add_argument(
        "--catalog",
        type=Path,
        default=Path("src-tauri/resources/sc5/behavior-bin-catalog.json"),
        help="Path to behavior-bin-catalog.json",
    )
    parser.add_argument("--slice-unit", type=str, help="Optional unit instance hex or T:G:I to slice")
    parser.add_argument(
        "--target-resource",
        action="append",
        default=[],
        type=lambda s: int(s, 0),
        help="Target bin/resource ID (repeatable, e.g. 0x4E35BFA5)",
    )
    parser.add_argument(
        "--target-rule",
        action="append",
        default=[],
        type=lambda s: int(s, 0),
        help="Target rule ID (repeatable, e.g. 0x774570F5)",
    )
    parser.add_argument(
        "--exclude-bundle",
        action="append",
        default=[],
        type=lambda s: int(s, 0),
        help="Additional bundle ID to exclude during unit slicing (repeatable, e.g. 0xC0672F54)",
    )
    parser.add_argument(
        "--cut-bin",
        action="append",
        default=[],
        type=lambda s: int(s, 0),
        help="Local bin ID treated as external interface boundary during backward slicing (repeatable)",
    )
    parser.add_argument(
        "--expand-host-flags",
        action="store_true",
        help="Traverse across host lifecycle flags/bins instead of stopping at host interface contracts",
    )
    parser.add_argument("--out", type=Path, help="Optional JSON output path")
    args = parser.parse_args()

    if args.game_root is None and args.exe is None:
        parser.error("Provide at least one of --game-root or --exe")

    report = build_full_audit(
        args.game_root,
        args.exe,
        args.catalog,
        slice_unit=args.slice_unit,
        target_resources=set(args.target_resource) if args.target_resource else None,
        target_rules=set(args.target_rule) if args.target_rule else None,
        expand_host_flags=args.expand_host_flags,
        extra_excluded_bundles=set(args.exclude_bundle) if args.exclude_bundle else None,
        cut_bins=set(args.cut_bin) if args.cut_bin else None,
    )
    payload = json.dumps(report, indent=2, ensure_ascii=False) + "\n"
    if args.out is not None:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(payload, encoding="utf-8", newline="\n")
    else:
        print(payload, end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

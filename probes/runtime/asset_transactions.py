"""Read-only creator/source associations using the city_snapshot_dump layout."""
import struct

from school_resource_watch import vector
from school_timed_watch import rule_pointer


def snapshot(reader, game, tick, matches, resource_names=None):
    """None means an unstable/unavailable sample; never infer a disappearance from it."""
    if not matches:
        return {}
    try:
        start, end, header = vector(reader, game + 0x166C, 0xC8, 32768)
        stamps, stamp_end, stamp_header = vector(reader, game + 0x165C, 4, 32768)
        count = (end - start) // 0xC8
        if stamp_end - stamps != 4 * count:
            return None
        generations = reader.read(stamps, count * 4) if count else b""
        found = {}
        checks = []
        indices = None
        rule_ids = {}
        for first in range(0, count, 1024):
            size = min(1024, count - first)
            raw = reader.read(start + first * 0xC8, size * 0xC8)
            for index in range(size):
                slot = first + index
                stamp, = struct.unpack_from("<I", generations, slot * 4)
                if stamp & 1:
                    continue
                offset = index * 0xC8
                entry, handler, cs, ct, ss, st, rule = struct.unpack_from("<iIiIiIi", raw, offset)
                if (cs, ct) not in matches and (ss, st) not in matches:
                    continue
                checks.append((start + slot * 0xC8, raw[offset:offset + 36]))
                if indices is None:
                    scripts = reader.u32(game + 0x10)
                    rb, re, rh = vector(reader, scripts + 0x90, 8, 20000)
                    indices = {index: rid for rid, index in struct.iter_unpack("<Ii", reader.read(rb, re-rb))}
                    checks.extend(((scripts + 0x90, rh), (game + 0x10, struct.pack("<I", scripts))))
                if rule not in rule_ids:
                    rule_ids[rule] = None
                    try:
                        rb, re, rh = vector(reader, scripts + 0x5C, 4, 64)
                        offset_in_sets = (rule >> 20) * 4
                        if 0 <= offset_in_sets < re - rb:
                            rule_set = reader.u32(rb + offset_in_sets)
                            ptr = rule_pointer(reader, rule_set, rule & 0xfffff)
                            rid = reader.u32(ptr)
                            checks.extend(((scripts + 0x5C, rh), (rb + offset_in_sets, struct.pack("<I", rule_set)),
                                           (ptr, struct.pack("<I", rid))))
                            rule_ids[rule] = rid
                    except (ValueError, OSError):
                        pass  # The association remains readable independently of its configured rule.
                bins, finish = struct.unpack_from("<II", raw, offset + 28)
                cargo = []
                if bins != finish:
                    size_bytes = finish - bins
                    if bins < 0x10000 or not 0 < size_bytes <= 12*1024 or size_bytes % 12:
                        return None
                    data = reader.read(bins, size_bytes)
                    checks.append((bins, data))
                    for idx, _, amount, _capacity in struct.iter_unpack("<hHii", data):
                        if amount > 0:
                            if idx not in indices:
                                return None
                            rid = indices[idx]
                            cargo.append(dict(resourceId=rid, amount=amount,
                                              name=(resource_names or {}).get(rid, f"0x{rid:08X}")))
                for role, actor in (("creator", (cs, ct)), ("source", (ss, st))):
                    if actor in matches:
                        found[(slot, stamp, *actor, role)] = {
                            "unitEntryId": matches[actor],
                            "transportEntryIndex": entry, "handlerId": handler, "ruleIndex": rule,
                            "creatorRef": [cs, ct], "sourceRef": [ss, st],
                            "cargo": cargo,
                            "transportRuleId": rule_ids[rule],
                        }
        checks.extend(((game + 0x166C, header), (game + 0x165C, stamp_header)))
        if count:
            checks.append((stamps, generations))
        if any(reader.read(at, len(value)) != value for at, value in checks):
            return None
        return found if reader.u32(game + 0x17A0) == tick else None
    except (ValueError, OSError):
        return None


def association_changes(previous, current, iid, tick, clock):
    for key in sorted(previous.keys() | current.keys()):
        if previous.get(key) == current.get(key):
            continue
        slot, stamp, unit_slot, unit_stamp, role = key
        yield dict(channel="asset.transaction", metric="transactions", source="eco-game-transaction",
                   buildingEntryId=iid, unitSlot=unit_slot, unitStamp=unit_stamp, role=role,
                   transactionSlot=slot, transactionStamp=stamp, simTicks=tick,
                   gameClockSeconds=clock, gameClockSource="eco_game.day_period",
                   phase="unobserved" if key not in current else "changed" if key in previous else "observed",
                   **(current[key] if key in current else previous[key]))

"""Read the EA city's transport handlers, independent of transient draw batches.

Registry and EASTL chain layout: OpenSCP road-traffic-census (2026-11-18).
Transaction fields: traffic_tick_watch. Keys are reusable transaction slots,
not building keys or a guarantee of vehicle identity between samples.
"""
from collections import Counter
import math
import struct

from school_resource_watch import vector
from traffic_tick_watch import (
    VEHICLE_HASH_OFFSET, TRANSPORT_SHARED_OFFSET, TRANSACTIONS_BEGIN_OFFSET,
    TRANSACTION_STRIDE, TRANSACTION_TRANSPORT_ENTRY_OFFSET, TRANSACTION_POSITION_OFFSET,
    TRANSACTION_VELOCITY_OFFSET, TRANSACTION_AGE_OFFSET, SIM_TICK_OFFSET,
)

POOLS = (('vehicles', 0x54ABDF8C, 0x1DC), ('pedestrians', 0xE7565405, 0x160))
LIMIT = 64


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def handlers(reader, game):
    start, end, _ = vector(reader, game + 0x264, 4, 128)
    a, b, _ = vector(reader, game + 0x274, 8, 128)
    pairs = dict(struct.iter_unpack('<Ii', reader.read(a, b-a)))
    require(len(pairs)*8 == b-a, 'duplicate_handler')
    raw = reader.read(start, end-start)
    result = {}
    for name, ident, _ in POOLS:
        index = pairs.get(ident, -1)
        require(0 <= index < len(raw)//4, 'missing_'+name)
        result[name] = struct.unpack_from('<I', raw, index*4)[0]
    require(len(set(result.values())) == 2, 'duplicate_manager')
    return result


def pool(reader, module, manager, link):
    def image(word):
        return module['base'] <= word < module['base'] + module['size']

    require(image(reader.u32(manager)), 'handler_type')
    shared = reader.u32(manager + TRANSPORT_SHARED_OFFSET)
    table = shared + TRANSACTIONS_BEGIN_OFFSET
    begin, end, tx_header = vector(reader, table, TRANSACTION_STRIDE, 100000)
    index = manager + VEHICLE_HASH_OFFSET
    header = reader.read(index, 16)
    buckets, size, total = struct.unpack_from('<III', header, 4)
    require(1 <= size <= 65536 and total <= 20000, 'hash_header')
    heads = reader.read(buckets, size*4)
    rows = {}
    seen = set()
    kind = None
    for bucket, (node,) in enumerate(struct.iter_unpack('<I', heads)):
        while node and len(seen) < LIMIT:
            data = reader.read(node, link+4)
            slot, vtable = struct.unpack_from('<II', data)
            require(slot % size == bucket and slot not in seen and len(seen) < total, 'hash_chain')
            require(image(vtable) and (kind is None or vtable == kind), 'agent_type')
            kind = vtable
            seen.add(slot)
            at = begin + slot*TRANSACTION_STRIDE
            require(at + TRANSACTION_STRIDE <= end, 'transaction_slot')
            tx = reader.read(at, TRANSACTION_STRIDE)
            entry, = struct.unpack_from('<i', tx, TRANSACTION_TRANSPORT_ENTRY_OFFSET)
            xyz = struct.unpack_from('<3f', tx, TRANSACTION_POSITION_OFFSET)
            velocity = struct.unpack_from('<3f', tx, TRANSACTION_VELOCITY_OFFSET)
            age, = struct.unpack_from('<f', tx, TRANSACTION_AGE_OFFSET)
            if (0 <= entry < 65536 and all(abs(v) <= 16384 for v in xyz)
                    and all(abs(v) < 1e5 for v in velocity) and math.isfinite(age) and age >= 0):
                rows[slot] = (node, entry, age, xyz, velocity)
            node, = struct.unpack_from('<I', data, link)
        if len(seen) == LIMIT:
            require(not node or (total > LIMIT and node not in {v[0] for v in rows.values()}), 'hash_tail')
            break
    require(len(seen) == min(total, LIMIT), 'hash_count')
    require(reader.read(index, 16) == header and reader.read(buckets, size*4) == heads
            and reader.u32(manager + TRANSPORT_SHARED_OFFSET) == shared
            and reader.read(table, 8) == tx_header, 'pool_changed')
    return total, rows


class Traffic:
    def __init__(self, module):
        self.module = module
        self.previous = {}
        self.last_tick = None
        self.stats = {name: Counter() for name, _, _ in POOLS}

    def sample(self, reader, game, tick):
        if self.last_tick == tick:
            return None
        result = {}
        current = {}
        try:
            require(reader.u32(game + SIM_TICK_OFFSET) == tick, 'tick_changed')
            registry = handlers(reader, game)
            for name, _, link in POOLS:
                try:
                    total, rows = pool(reader, self.module, registry[name], link)
                    points = []
                    moved = 0
                    for slot, (node, entry, age, xyz, velocity) in rows.items():
                        key = (name, registry[name], slot, node, entry)
                        old = self.previous.get(key)
                        current[key] = (age, xyz)
                        if old and age >= old[0] and .01 < math.dist(old[1], xyz) <= 128:
                            moved += 1
                        points.append([slot, entry, *xyz, *velocity])
                    result[name] = dict(total=total, sampled=len(points), moved=moved, points=points)
                except (ValueError, OSError) as exc:
                    result[name] = dict(error=str(exc))
            require(handlers(reader, game) == registry, 'registry_changed')
            require(reader.u32(game + SIM_TICK_OFFSET) == tick, 'tick_changed')
        except (ValueError, OSError) as exc:
            return dict(error=str(exc))
        for name, row in result.items():
            if 'error' in row:
                self.stats[name]['rejected'] += 1
            else:
                self.stats[name].update(ticks=1, points=row['sampled'], moved=row['moved'])
        self.previous = current
        self.last_tick = tick
        return result

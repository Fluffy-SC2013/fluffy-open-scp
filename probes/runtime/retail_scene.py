"""Read-only city identity for the verified EA build, scoped to one saved scene."""
from dataclasses import dataclass
import struct
import sys
import time

from asset_watch import day_clock, find_aligned, private_blocks
from school_resource_watch import vector


@dataclass(frozen=True)
class City:
    game: int
    graphics: int
    signature: tuple

    def check(self, reader, environment):
        if (reader.u32(self.game + 0x3D4) != environment
                or reader.u32(self.graphics + 12) != self.game
                or identity(reader, self.game, self.graphics) != self.signature):
            raise ValueError('asset_city_changed')


def identity(reader, game, graphics):
    scripts = reader.u32(game + 16)
    table = reader.u32(scripts)
    return (reader.u32(game), reader.u32(graphics), table,
            reader.u32(table + 0xD0), scripts)


def discover(reader, module, scene, stop, *, stats):
    """Use the saved environment as a hint only. Never select by environment alone."""
    stats.update(blocks=0, unreadable=0, environments=0, scripts=0, clocks=0,
                 units=0, owners=0, renderers=0)
    deadline = time.monotonic() + 30
    base = module['base']

    def in_image(value):
        return base <= value < base + module['size']

    def matches(value):
        pattern = struct.pack('<I', value)
        for start, data in private_blocks(reader, stop, deadline, stats):
            for offset in find_aligned(data, pattern, start):
                yield start + offset
        if stop.exists():
            raise InterruptedError('capture cancelled')

    env = scene['environment']
    if not env:
        raise ValueError('missing saved environment')
    candidates = {}
    for addr in matches(env):
        stats['environments'] += 1
        game = addr - 0x3D4
        try:
            if not in_image(reader.u32(game)):
                continue
            table = reader.u32(reader.u32(game + 16))
            if not in_image(table) or not in_image(reader.u32(table + 0xD0)):
                continue
            stats['scripts'] += 1
            day_clock(reader, game)
            stats['clocks'] += 1
            begin, end, _ = vector(reader, game + 0x554, 0x380, 100000)
            first, last, _ = vector(reader, game + 0x584, 4, 100000)
            if begin == end or (end - begin) // 0x380 != (last - first) // 4:
                continue
            stats['units'] += 1
            candidates[game] = (end - begin) // 0x380
        except (ValueError, OSError):
            continue
    if not candidates:
        raise ValueError('asset_city_missing')
    if len(candidates) != 1:
        raise ValueError('asset_city_ambiguous')
    game, count = next(iter(candidates.items()))
    owners = []
    for addr in matches(game):
        graphics = addr - 12
        try:
            if not in_image(reader.u32(graphics)):
                continue
            stats['owners'] += 1
            begin, end, _ = vector(reader, graphics + 0x10C, 0x128, 100000)
            if begin == end:
                continue
            city = City(game, graphics, identity(reader, game, graphics))
            city.check(reader, env)
            owners.append(city)
            stats['renderers'] += 1
        except (ValueError, OSError):
            continue
    if len(owners) != 1:
        raise ValueError('no unique rendered city' if not owners else 'asset_city_ambiguous')
    print(f'live_env={env:08X} slots={count} counts={stats}', file=sys.stderr, flush=True)
    return owners[0]

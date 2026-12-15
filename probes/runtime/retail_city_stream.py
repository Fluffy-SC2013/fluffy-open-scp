"""Bounded read-only retail translation sampler for city_present --stream."""
import argparse
from contextlib import nullcontext
import hashlib
import json
import math
from pathlib import Path
import struct
import sys
import time

from map_resource_watch import Reader, TICK_OFFSET, assert_city, discover_game, vector
from retail_tick_sample import GAME, RETAIL
import retail_scene

STRIDE = 0x380
MAX_ROWS = 128


def calibrate(rows):
    """Require a single shared XYZ field, corroborated across distinct saved locations."""
    matches = {}
    for binding, raw, stamp in rows:
        key, entry, *_, matrix = binding
        if not key >> 32 or raw[0x65] or struct.unpack_from('<I', raw, 12)[0] != entry:
            continue
        xyz = matrix[12:15]
        if not all(math.isfinite(v) for v in xyz) or not any(xyz[:2]):
            continue
        needle = struct.pack('<3f', *xyz)
        offset = raw.find(needle)
        while offset >= 0:
            if offset % 4 == 0:
                matches.setdefault(offset, []).append((binding, stamp))
            offset = raw.find(needle, offset + 1)
    choices = [(at, group) for at, group in matches.items()
               if len({tuple(b[-1][12:15]) for b, _ in group}) >= 8]
    if len(choices) != 1:
        raise ValueError('no unique XYZ field confirmed by eight saved locations')
    at, group = choices[0]
    return at, sorted(group, key=lambda row: row[0][0])[:32]


def encode(scene, sequence, tick, samples, previous):
    if tick < scene['tick']:
        raise ValueError('older than saved city')
    edits = []
    current = {}
    for binding, xyz in samples:
        key, _, kind, group, instance, matrix = binding
        if key in current or not all(math.isfinite(v) and abs(v) <= 16384 for v in xyz):
            raise ValueError('invalid position sample')
        current[key] = xyz
        if previous.get(key, tuple(matrix[12:15])) != xyz:
            m = matrix[:12] + list(xyz) + [1.]
            edits.append(struct.pack('<QIII16f', key, kind, group, instance, *m))
    header = struct.pack('<4sIQQQIB', b'SCP1', scene['environment'], scene['tick'],
                         sequence, tick, len(edits), 0)
    return header + b''.join(edits), current


def snapshot(reader, city, scene, calibrated):
    game = city.game if isinstance(city, retail_scene.City) else city[1]

    def check():
        if isinstance(city, retail_scene.City):
            city.check(reader, scene['environment'])
        else:
            assert_city(reader, *city, scene['environment'])
        return reader.u32(game + TICK_OFFSET)

    tick = check()
    # Same retail vectors and active-entry guards as asset_watch.sample.
    ub, ue, units = vector(reader, game + 0x554, STRIDE, 100000)
    sb, se, stamps = vector(reader, game + 0x584, 4, 100000)
    count = (ue - ub) // STRIDE
    if count != (se - sb) // 4:
        return None
    initial = calibrated is None
    candidates = [(b, None) for b in scene['units']] if initial else calibrated[1]
    rows = []
    checks = []
    for binding, expected in candidates:
        slot = binding[0] & 0xffffffff
        if slot >= count:
            if initial:
                continue
            raise ValueError('slot disappeared')
        addr = ub + slot * STRIDE
        stamp_addr = sb + slot * 4
        stamp = reader.read(stamp_addr, 4)
        raw = reader.read(addr, STRIDE)
        if not initial and (stamp != expected or raw[0x65]
                            or struct.unpack_from('<I', raw, 12)[0] != binding[1]):
            raise ValueError('slot binding changed')
        checks.append((stamp_addr, stamp))
        rows.append((binding, raw, stamp))
    checks.extend([(game + 0x554, units), (game + 0x584, stamps)])
    if any(reader.read(addr, len(data)) != data for addr, data in checks) or check() != tick:
        return None
    if initial:
        return calibrate(rows)
    return tick, [(b, struct.unpack_from('<3f', raw, calibrated[0])) for b, raw, _ in rows]


def locate(reader, base, stop, attempts=1, *, saved=None):
    for attempt in range(1, attempts + 1):
        stats = {}
        try:
            if saved is not None:
                module, scene = saved
                return retail_scene.discover(reader, module, scene, stop, stats=stats)
            binding = discover_game(reader, base, stop, stats=stats)
            if binding is None:
                raise InterruptedError('capture cancelled')
            if binding[2]:
                return binding
            raise ValueError('no unique rendered city')
        except ValueError as exc:
            print(f'discovery attempt={attempt} error={exc} counts={stats}', file=sys.stderr, flush=True)
            if (str(exc) not in ('asset_city_missing', 'no unique rendered city')
                    or attempt == attempts or stop.exists()):
                raise
            time.sleep(4)
    raise ValueError('invalid discovery attempt count')


def capture(reader, scene, seconds, output, pipe=False, *, retry=False):
    module = next((m for m in reader.modules if Path(m['path']) == GAME), None)
    if module is None or hashlib.sha256(GAME.read_bytes()).hexdigest() != RETAIL:
        raise ValueError('unsupported retail build')
    city = locate(reader, module['base'], output.with_suffix('.stop'), 3 if retry else 1,
                  saved=(module, scene))
    calibrated = None
    previous = {}
    last = scene['tick']
    sequence = 0
    changed = 0
    deadline = time.monotonic() + seconds
    with (nullcontext(sys.stdout.buffer) if pipe else output.open('xb')) as stream:
        while time.monotonic() < deadline:
            result = snapshot(reader, city, scene, calibrated)
            if result is not None:
                if calibrated is None:
                    calibrated = result
                    print(f'confirmed={len(result[1])}', file=sys.stderr, flush=True)
                else:
                    tick, samples = result
                    if tick < last:
                        raise ValueError('simulation restarted')
                    packet, previous = encode(scene, sequence, tick, samples, previous)
                    stream.write(packet)
                    stream.flush()
                    changed += (len(packet) - 37) // 84
                    sequence += 1
                    last = tick
            time.sleep(0.05)
    if not sequence:
        raise ValueError('no coherent samples')
    print(f'frames={sequence} translations={changed} tick={last}', file=sys.stderr)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('pid', type=int)
    parser.add_argument('bindings', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--pipe', action='store_true', help='write binary packets to stdout instead of the output file')
    parser.add_argument('--seconds', type=int, choices=range(1, 121), default=10)
    args = parser.parse_args()
    scene = json.loads(args.bindings.read_text(encoding='utf-8-sig'))
    if not 8 <= len(scene['units']) <= MAX_ROWS:
        parser.error('expected 8..128 saved bindings')
    process = Reader(args.pid)
    try:
        capture(process, scene, args.seconds, args.output, args.pipe)
    finally:
        process.close()

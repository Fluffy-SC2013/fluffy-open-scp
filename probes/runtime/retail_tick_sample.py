"""Short read-only simulation throughput sample for the retail 8K graphics pilot."""
import argparse
import hashlib
from pathlib import Path
import time

from map_resource_watch import Reader, TICK_OFFSET, assert_city, discover_game

GAME = Path('D:/real-ea/SimCity/SimCity/SimCity.exe')
RETAIL = '4e5f136a7bf58a52c4b97ed9c9a615a118d4a696e13aa8caa6a0a51fd4516d35'


def capture(reader, seconds, output):
    module = next((m for m in reader.modules if Path(m['path']) == GAME), None)
    if module is None or hashlib.sha256(GAME.read_bytes()).hexdigest() != RETAIL:
        raise ValueError('unsupported retail build')
    base = module['base']
    binding = discover_game(reader, base, output.with_suffix('.stop'))
    if not binding or not binding[2]:
        raise ValueError('no unique rendered city')
    game, scripts, graphics = binding
    environment = reader.u32(game + 0x3D4)
    backend = any(m['name'].lower() == 'openscp-dxvk-x86.dll' for m in reader.modules)
    print(f'environment={environment:08X} dxvk_module_loaded={backend} source=EcoGame+0x{TICK_OFFSET:X}', flush=True)
    with output.open('x', encoding='ascii') as stream:
        start = time.monotonic_ns()
        while True:
            assert_city(reader, base, game, scripts, graphics, environment)
            tick = reader.u32(game + TICK_OFFSET)
            elapsed = time.monotonic_ns() - start
            assert_city(reader, base, game, scripts, graphics, environment)
            print(f'{elapsed},{tick}', file=stream)
            if elapsed >= seconds * 1_000_000_000:
                break
            time.sleep(0.1)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('pid', type=int)
    parser.add_argument('output', type=Path)
    parser.add_argument('--seconds', type=int, default=30, choices=range(1, 121))
    args = parser.parse_args()
    process = Reader(args.pid)
    try:
        capture(process, args.seconds, args.output)
    finally:
        process.close()

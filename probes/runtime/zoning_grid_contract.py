"""Offline zoning dependency inventory and legacy chunk-coordinate replay.

Reads the existing development source tree or a captured parcel-index JSON.
Never attaches to a process, changes an executable, or launches SimCity.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import struct


OPERATIONS = {
    "cZoningGrid": "construct-inline-storage",
    "Init": "reset-chunks-and-bounds",
    "Shutdown": "clear-chunks-and-deactivate",
    "dtor_cZoningGrid": "destroy-inline-storage",
    "AddOrUpdateParcel": "insert-update-and-mask-raster",
    "RemoveParcel": "release-chunk-or-unplaced-slot",
    "PointQuery": "point-to-neighbor-chunks-and-mask",
    "PolyQuery": "polygon-to-chunks-and-mask",
    "ParcelQuery": "decode-handle-temporary-insert-and-inline-cleanup",
}


def f32(value):
    return struct.unpack('<f', struct.pack('<f', value))[0]


def coordinate_replay(bounds, point, chunk_width=256.0):
    """Insertion anchor only; point is a parcel minimum corner, not its center.

    Mirrors AddOrUpdateParcel's float32 truncation and clamp-to-6. Does not
    reproduce polygon raster masks or assert runtime query/placement success.
    """
    values = [*bounds, *point, chunk_width]
    if len(bounds) != 4 or len(point) != 2 or not all(math.isfinite(v) for v in values):
        raise ValueError('invalid_coordinates')
    if bounds[0] >= bounds[2] or bounds[1] >= bounds[3] or chunk_width <= 0:
        raise ValueError('invalid_bounds')
    if not (bounds[0] <= point[0] < bounds[2] and bounds[1] <= point[1] < bounds[3]):
        raise ValueError('anchor_outside_play_area')
    local = [f32(f32(point[a]) - f32(bounds[a])) for a in range(2)]
    raw = [math.trunc(f32(f32(1.0 / f32(chunk_width)) * v)) for v in local]
    legacy = [min(6, max(0, v)) for v in raw]
    return {
        'point': point,
        'unclampedAnchorChunk': raw,
        'legacyInsertionChunk': legacy,
        'legacyLinearHandleChunk': legacy[0] + 7 * legacy[1],
        'anchorClamped': legacy != raw,
        'localMetersFromStoredChunk': [f32(local[a] - legacy[a] * chunk_width) for a in range(2)],
        'spatialCellsAtOriginalResolution': [math.ceil((bounds[a + 2] - bounds[a]) / chunk_width) for a in range(2)],
        'polygonAndMaskVerified': False,
    }


def inventory(source_dir):
    records = []
    for name, contract in OPERATIONS.items():
        path = source_dir / (name + '.c')
        if not path.is_file():
            records.append(dict(operation=name, contract=contract, present=False))
            continue
        data = path.read_bytes()
        lines = data.decode('utf-8-sig').splitlines()
        tokens = ('mChunks', 'mUnplacedParcels', 'mZoningGridChunk', 'mZoningGridSlot',
                  '49', '252', '0.03125', ' / 7', ' % 7', ' * 7', '7 *', '< 7', '<= 6')
        sites = [dict(line=i, text=line.strip()) for i, line in enumerate(lines, 1)
                 if any(token in line for token in tokens)]
        records.append(dict(operation=name, contract=contract, present=True,
                            path=str(path.resolve()), sha256=hashlib.sha256(data).hexdigest(),
                            sites=sites))
    return dict(sourceKind='existing-development-decompilation', operations=records,
                inventoryComplete=all(r['present'] for r in records),
                nativePatchReady=False, runtimeVerified=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source-dir', type=Path)
    parser.add_argument('--snapshot', type=Path, help='JSON output of half_coast_parcel_index.py')
    parser.add_argument('--point', type=float, nargs=2, action='append', default=[])
    parser.add_argument('--bounds', type=float, nargs=4)
    args = parser.parse_args()
    result = {}
    if args.source_dir:
        result['sourceInventory'] = inventory(args.source_dir)
    bounds = args.bounds
    width = 256.0
    if args.snapshot:
        if bounds:
            parser.error('choose snapshot or explicit bounds')
        raw = args.snapshot.read_bytes()
        snapshot = json.loads(raw)
        bounds, width = snapshot['playArea'], snapshot['chunkWidth']
        result['snapshotSource'] = dict(path=str(args.snapshot.resolve()),
                                        sha256=hashlib.sha256(raw).hexdigest())
    if args.point and bounds is None:
        parser.error('points require bounds or snapshot')
    result['coordinateReplay'] = [coordinate_replay(bounds, point, width) for point in args.point]
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()

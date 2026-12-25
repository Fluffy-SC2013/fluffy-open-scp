"""Locate six native H&V building/module identities by external memory reads.

Reuses the existing rendered-city selector. Never injects, launches, suspends,
calls game code, or changes a save/package. Snapshots are not atomic.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import struct

from asset_watch import Reader, EXE_HASH, vector, discover_game, day_clock
from hero_villain_capture import RESOURCE_NAMES
from hero_villain_source_audit import fnv1

ENTRIES = {
    0xAFA6EB12: 'DrVu HQ', 0xBB488695: 'DrVu Garage', 0x8741CA5F: 'DrVu Lab',
    0xF9CF2544: 'MaxisMan HQ', 0xEEE2131C: 'MaxisMan Garage', 0x72DEA62B: 'MaxisMan Reticulator',
}


def locate(reader, game, scripts):
    rb, re, _ = vector(reader, scripts + 0x90, 8, 100000)
    resources = {index: resource for resource, index in struct.iter_unpack('<Ii', reader.read(rb, re - rb))}
    names = {fnv1(name): name for name in RESOURCE_NAMES}
    ib, ie, _ = vector(reader, scripts + 0x194, 8, 100000)
    entries = dict(struct.iter_unpack('<Ii', reader.read(ib, ie - ib)))

    def bins(address):
        begin, end, header = vector(reader, address, 12, 65535)
        result = []
        for index, link, amount, capacity in struct.iter_unpack('<hHii', reader.read(begin, end - begin)):
            resource = resources.get(index)
            if resource in names:
                result.append(dict(id=f'{resource:08X}', name=names[resource], amount=amount, capacity=capacity))
        if reader.read(address, 8) != header:
            raise ValueError('bin_vector_changed')
        return result

    tick = reader.u32(game + 0x17a0)
    begin, end, unit_header = vector(reader, game + 0x554, 0x380, 100000)
    stamps, stamps_end, stamp_header = vector(reader, game + 0x584, 4, 100000)
    if (end - begin) // 0x380 != (stamps_end - stamps) // 4:
        raise ValueError('unit_stamp_size_mismatch')
    matches = []
    for slot in range((end - begin) // 0x380):
        unit = begin + slot * 0x380
        entry = reader.u32(unit + 12)
        if entry not in ENTRIES:
            continue
        stamp = reader.u32(stamps + slot * 4)
        raw = reader.read(unit, 0x70)
        if raw[0x65]:
            continue
        entry_index = struct.unpack_from('<i', raw)[0]
        if entries.get(entry) != entry_index:
            raise ValueError('unit_entry_registry_mismatch')
        row = dict(label=ENTRIES[entry], unitEntryId=f'{entry:08X}', unitEntryIndex=entry_index,
                   slot=slot, stamp=stamp, pointer=f'0x{unit:08X}',
                   position=list(struct.unpack_from('<3f', raw, 0x28)),
                   flags=f'{struct.unpack("<Q", reader.read(unit + 0x200, 8))[0]:016X}',
                   bins=bins(unit + 0x210))
        row['identityStable'] = reader.u32(unit + 12) == entry and reader.u32(stamps + slot * 4) == stamp
        if not row['identityStable']:
            raise ValueError('unit_identity_changed')
        matches.append(row)
    if reader.read(game + 0x554, 8) != unit_header or reader.read(game + 0x584, 8) != stamp_header:
        raise ValueError('city_unit_vectors_changed')
    return dict(tickBefore=tick, tickAfter=reader.u32(game + 0x17a0), matches=matches,
                globalBins=bins(game + 0x478), unitsScanned=(end-begin)//0x380)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--pid', type=int, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    status = dict(pid=args.pid, mode='external-read-only', utc=datetime.now(timezone.utc).isoformat(), errors=[])
    reader = Reader(args.pid)
    try:
        module = next(m for m in reader.modules if m['name'].lower() == 'simcity.exe')
        sha = hashlib.sha256(Path(module['path']).read_bytes()).hexdigest()
        if sha != EXE_HASH:
            raise ValueError('unsupported_exe')
        game, scripts, graphics = discover_game(reader, module['base'], args.out / 'stop')
        status.update(exeSha256=sha, game=game, scripts=scripts, graphicsGame=graphics)
        samples = [locate(reader, game, scripts), locate(reader, game, scripts)]
        identities = [{(r['slot'], r['stamp'], r['unitEntryId']) for r in s['matches']} for s in samples]
        status['sameIdentitiesAcrossReads'] = identities[0] == identities[1]
        status['clockSeconds'] = day_clock(reader, game)[0]
        status['samples'] = samples
    except Exception as exc:
        status['errors'].append(str(exc))
    finally:
        reader.close()
    (args.out / 'identity.json').write_text(json.dumps(status, indent=2), encoding='utf-8')
    print(json.dumps(status))
    return int(bool(status['errors']))


if __name__ == '__main__':
    raise SystemExit(main())

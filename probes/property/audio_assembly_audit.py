"""Read-only inventory of native audio properties and Wwise bank identities."""
import argparse
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import struct
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tools/sc5_asset_packager/runtime/engine'))
from package_io import index
from inspect_park_route import parse

FIELDS = {
    0x0BFF56D5: 'rolloverOn', 0x0BFF56DF: 'rolloverOff',
    0x0A8E881C: 'banks', 0x0A8E881D: 'modelStart', 0x0A8E881E: 'modelStop',
    0x0E4B014F: 'positionOffset', 0x0E7A6FDE: 'plop',
    0x825EAEF6: 'travelStart', 0x9FBAEB70: 'travelStop',
    0x69D716BE: 'leaveIntersection', 0x0D9BD95C: 'hornHeavy', 0x0D9BD96A: 'hornLight',
    216310729: 'simulationEvent', 216310754: 'wwiseEvent',
    238242896: 'bin', 238242901: 'binEvent', 238242906: 'threshold',
    238242910: 'loop', 238250125: 'absolute', 244207242: 'controlFlag',
    177116081: 'parameterBin', 177116082: 'parameterID',
    0x0DCA0D6A: 'vignetteAudio',
}


def music_clips(body):
    """Read the v65 source and clip prefix; remaining track settings stay opaque."""
    cursor = 0
    def read(fmt):
        nonlocal cursor
        values = struct.unpack_from(fmt, body, cursor)
        cursor += struct.calcsize(fmt)
        return values
    sources = []
    count, = read('<I')
    if count > 1000:
        raise ValueError('Oversized music source count')
    for _ in range(count):
        plugin, stream, source, file = read('<IIII')
        offset = memory = 0
        if stream != 1:
            offset, memory = read('<II')
        flags, = read('<B')
        if plugin & 15 in (2, 5):
            size, = read('<I')
            cursor += size
            if cursor > len(body):
                raise ValueError('Truncated plugin parameters')
        sources.append(dict(plugin=f'{plugin:08X}', stream=stream,
                            source=f'{source:08X}', file=f'{file:08X}',
                            offset=offset, memory=memory, flags=flags))
    clips = []
    count, = read('<I')
    if count > 10000:
        raise ValueError('Oversized clip count')
    for _ in range(count):
        track, source, play, begin, end, duration = read('<II4d')
        if not all(math.isfinite(v) for v in (play, begin, end, duration)):
            raise ValueError('Non-finite clip timing')
        clips.append(dict(track=track, source=f'{source:08X}', playAt=play,
                          beginTrim=begin, endTrim=end, sourceDuration=duration,
                          clipDuration=duration+end-begin))
    return dict(sources=sources, clips=clips)


def bank(data):
    chunks = []
    objects = []
    media = []
    version = bank_id = None
    cursor = 0
    while cursor < len(data):
        tag, size = struct.unpack_from('<4sI', data, cursor)
        cursor += 8
        body = data[cursor:cursor+size]
        if len(body) != size:
            raise ValueError('Truncated bank chunk')
        chunks.append([tag.decode('ascii'), size])
        if tag == b'BKHD':
            version, bank_id = struct.unpack_from('<II', body)
        elif tag == b'DIDX':
            media = [list(row) for row in struct.iter_unpack('<III', body)]
        elif tag == b'HIRC':
            count, = struct.unpack_from('<I', body)
            pos = 4
            for _ in range(count):
                kind, length, ident = struct.unpack_from('<BII', body, pos)
                if length < 4 or pos+5+length > len(body):
                    raise ValueError('Invalid HIRC object bounds')
                payload = body[pos+9:pos+5+length]
                obj = {'type': kind, 'id': f'{ident:08X}',
                       'payload': payload.hex() if kind in (3, 4) else None}
                if kind == 11:
                    obj['music'] = music_clips(payload)
                objects.append(obj)
                pos += 5+length
            if pos != len(body):
                raise ValueError('Unconsumed HIRC bytes')
        cursor += size
    return dict(version=version, bankID=f'{bank_id:08X}' if bank_id is not None else None,
                chunks=chunks, media=media, objects=objects,
                objectTypes=dict(Counter(row['type'] for row in objects)))


def main():
    p = argparse.ArgumentParser()
    p.add_argument('packages', nargs='+', type=Path)
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    result = {'packages': [], 'properties': [], 'banks': [], 'parseErrors': []}
    wanted = {f'{key:08X}' for key in FIELDS}
    for path in args.packages:
        entries = index(path)
        types = Counter(f'{e.key[0]:08X}' for e in entries)
        result['packages'].append(dict(path=str(path), sha256=hashlib.sha256(path.read_bytes()).hexdigest(), types=dict(types)))
        for entry in entries:
            t, g, i = entry.key
            if t == 0x00B1B104:
                try:
                    props = parse(entry.read())
                except (ValueError, struct.error) as error:
                    result['parseErrors'].append([path.name, f'{g:08X}:{i:08X}', str(error)])
                    continue
                found = {k: dict(name=FIELDS[int(k, 16)], **v) for k, v in props.items() if k in wanted}
                if found:
                    result['properties'].append(dict(package=path.name, tgi=f'{t:08X}:{g:08X}:{i:08X}', fields=found))
            elif t == 0x0A4D8D09:
                result['banks'].append(dict(package=path.name, tgi=f'{t:08X}:{g:08X}:{i:08X}', **bank(entry.read())))
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding='utf8')
    print(json.dumps(dict(properties=len(result['properties']), banks=len(result['banks']),
                          parseErrors=len(result['parseErrors']), output=str(args.output))))


if __name__ == '__main__':
    main()

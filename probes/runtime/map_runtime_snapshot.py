"""Bounded main-module snapshot for offline runtime adaptation. Read access only."""
import hashlib
import json
from pathlib import Path
import struct


def section_ranges(reader, module):
    base, size = module['base'], module['size']
    if not 0x10000 <= base < base + size <= 0x100000000 or size > 64*1024*1024:
        raise ValueError('Invalid module bounds')
    dos = reader.read(base, 64)
    offset = struct.unpack_from('<I', dos, 60)[0]
    if dos[:2] != b'MZ' or not 64 <= offset < min(size-24, 65536):
        raise ValueError('Invalid DOS header')
    header = reader.read(base+offset, 24)
    machine, count = struct.unpack_from('<HH', header, 4)
    optional = struct.unpack_from('<H', header, 20)[0]
    if header[:4] != b'PE\0\0' or machine != 0x14c or not 1 <= count <= 96:
        raise ValueError('Expected bounded x86 PE sections')
    table = offset + 24 + optional
    if table + 40*count > size:
        raise ValueError('Section table outside module')
    rows = reader.read(base+table, 40*count)
    ranges = []
    for i in range(count):
        name, virtual_size, rva, raw_size = struct.unpack_from('<8sIII', rows, i*40)
        flags = struct.unpack_from('<I', rows, i*40+36)[0]
        length = virtual_size or raw_size
        # Code plus read-only initialized constants; exclude writable game state.
        if flags & 0x80000000 or not flags & (0x20000000 | 0x40) or not length:
            continue
        if rva < table+40*count or rva + length > size:
            raise ValueError('Invalid section range')
        if any(rva < r['rva']+r['length'] and r['rva'] < rva+length for r in ranges):
            raise ValueError('Overlapping sections')
        ranges.append({'name': name.rstrip(b'\0').decode('ascii', errors='replace'),
            'rva': rva, 'address': base+rva, 'length': length,
            'executable': bool(flags & 0x20000000)})
    if not any(r['executable'] for r in ranges):
        raise ValueError('No readable code sections')
    return ranges


def capture(reader, module, directory):
    ranges = section_ranges(reader, module)
    output = Path(directory)
    output.mkdir(parents=True, exist_ok=False)
    for index, row in enumerate(ranges):
        data = bytearray()
        for offset in range(0, row['length'], 65536):
            size = min(65536, row['length']-offset)
            block = reader.read(row['address']+offset, size)
            if len(block) != size or reader.read(row['address']+offset, size) != block:
                raise ValueError('Section changed or was truncated during capture')
            data.extend(block)
        row['file'] = f'section-{index}.bin'
        row['sha256'] = hashlib.sha256(data).hexdigest()
        (output / row['file']).write_bytes(data)
    report = {'module': module, 'sections': ranges, 'mode': 'read-only-code-and-constants',
              'limitations': 'No heap or active city state; section capture is not atomic'}
    (output / 'metadata.json').write_text(json.dumps(report, indent=2), encoding='utf-8')
    return report

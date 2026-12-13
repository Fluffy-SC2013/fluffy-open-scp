"""Offline semantic anchors for the shared map runtime; never writes a process.

Addresses and executable hashes are not compatibility inputs. These anchors
identify candidate sites only: lifecycle hooks and relocation still need checks.
"""
import struct


def u32(data, offset):
    return struct.unpack_from('<I', data, offset)[0]


def rel32(data, offset, base):
    return base + offset + 5 + struct.unpack_from('<i', data, offset + 1)[0]


def masked_matches(data, pattern):
    tokens = pattern.split()
    values = [None if t == '??' else int(t, 16) for t in tokens]
    first = next(i for i, v in enumerate(values) if v is not None)
    start = 0
    while True:
        at = data.find(bytes([values[first]]), start)
        if at < 0:
            return
        start = at + 1
        offset = at - first
        if offset >= 0 and offset + len(values) <= len(data):
            if all(v is None or data[offset + i] == v for i, v in enumerate(values)):
                yield offset


def resolve(sections, read):
    """sections: [(loaded VA, executable bytes)]; read: bounded snapshot reader.

    Fail on missing/duplicate anchors; do not choose a first match. The caller
    must supply complete executable sections before trusting uniqueness.
    """
    found = {'projection': [], 'stamp': [], 'zoning_constructor': []}
    for base, code in sections:
        for at in masked_matches(code, 'D9 05 ?? ?? ?? ?? D9 1C 24 50 51 52 E8 ?? ?? ?? ??'):
            if at + 55 > len(code) or code[at+30:at+32] != b'\xd9\x05' or code[at+50] != 0xe8:
                continue
            address = u32(code, at+2)
            if u32(code, at+32) != address:
                continue
            if rel32(code, at+12, base) != rel32(code, at+50, base):
                continue
            if read(address, 4) != struct.pack('<f', 2048):
                continue
            found['projection'].append({'site': base+at, 'secondSite': base+at+30,
                'widthAddress': address, 'helper': rel32(code, at+12, base)})
        pattern = ('F3 0F 10 3D ?? ?? ?? ?? 0F 28 E0 F3 0F 58 C2 0F 28 D9 '
                   'F3 0F 5C E2 F3 0F 58 CA F3 0F 5C DA F3 0F 5C F7 '
                   '0F 28 D6 F3 0F 5C EF')
        for at in masked_matches(code, pattern):
            address = u32(code, at+4)
            if read(address, 4) == struct.pack('<f', 1024):
                found['stamp'].append({'site': base+at, 'halfWidthAddress': address})
        pattern = '56 68 ?? ?? ?? ?? 68 ?? ?? ?? ?? 6A 31 8B F1 6A 24 56 E8 ?? ?? ?? ??'
        for at in masked_matches(code, pattern):
            found['zoning_constructor'].append({'site': base+at, 'chunks': 49,
                'elementSize': 36, 'elementDestructor': u32(code, at+2),
                'elementConstructor': u32(code, at+7)})
    counts = {key: len(values) for key, values in found.items()}
    if any(n != 1 for n in counts.values()):
        raise ValueError(f'Unresolved or ambiguous runtime anchors: {counts}')
    return {key: values[0] for key, values in found.items()}

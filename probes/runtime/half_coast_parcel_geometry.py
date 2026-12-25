"""Read the retail parcel pool, preserving parent validity and world-space corners."""
import math
import struct

from half_coast_parcel_index import identity

# Retail FindLotContaining at 0x6d9805 / GetLotPoint at 0x6da108.
def _vector(header, offset, stride):
    begin, end = struct.unpack_from('<II', header, offset)
    count, rem = divmod(end - begin, stride)
    if rem or not 0 <= count <= 500000 or (count and begin < 65536):
        raise ValueError(f'invalid zoning vector at {offset:x}')
    return begin, count * stride


def _read(reader, begin, length):
    return b''.join(reader.read(begin + offset, min(length - offset, 65536))
                    for offset in range(0, length, 65536))


def parcel_geometry(reader, base):
    initial = identity(reader, base)
    zoning = initial[1]
    # No writes to the city. Compare both headers and payloads, since updating
    # a parent or a point does not require the engine to resize its vector.
    if reader.u32(base + 0xc87000) != zoning + 0xf8:
        raise ValueError('expanded owner unavailable')
    def snapshot():
        head = reader.read(zoning, 0xf0)
        vectors = [_vector(head, pos, step) for pos, step in (
            (0x44,4), (0x54,76), (0x98,4), (0xa8,12), (0xd8,4))]
        return vectors, [_read(reader, *r) for r in vectors]
    first = snapshot()
    if first != snapshot() or initial != identity(reader, base) or reader.u32(base + 0xc87000) != zoning + 0xf8:
        raise ValueError('parcel geometry changed during capture')
    _, (stamps, parcels, references, points, parents) = first
    if len(stamps)//4 != len(parcels)//76 or len(references)//4 != len(points)//12:
        raise ValueError('mismatched parcel or point vector sizes')
    rows = []
    for slot, (stamp,) in enumerate(struct.iter_unpack('<I', stamps)):
        if stamp & 1:
            continue
        offset=slot*76
        point_ids=struct.unpack_from('<4i',parcels,offset)
        own_slot, own_stamp, _, flags, parent, parent_stamp, path, path_stamp=struct.unpack_from('<iIiIiIiI',parcels,offset+16)
        if (own_slot,own_stamp)!=(slot,stamp):
            raise ValueError('parcel identity mismatch')
        corners=[]
        for p in point_ids:
            if not 0 <= p < len(points)//12 or struct.unpack_from('<i',references,p*4)[0]<=0:
                corners=[]
                break
            xyz=struct.unpack_from('<3f',points,p*12)
            if not all(map(math.isfinite,xyz)):
                raise ValueError('nonfinite lot corner')
            corners.append(xyz)
        valid=0<=parent<len(parents)//4 and struct.unpack_from('<I',parents,parent*4)[0]==parent_stamp
        chunk,index=struct.unpack_from('<ii',parcels,offset+68)
        rows.append(dict(slot=slot,flags=flags,parent=parent,parentValid=valid,path=path,
                         pathStamp=path_stamp,chunk=chunk,index=index,corners=corners))
    return rows

"""Optional read-only graphics observations for a previously verified EA city.

Development layout references: SC/cGraphicsGame_ord9224.h, SP/cViewer_ord4148.h,
SP/cViewer/UpdateTransformsInternal.c and SC/cGraphicsGame/UpdateTransports.c.
Retail layouts are hypotheses until the live checks and visual comparison pass.
"""
import math
import struct


def product(a, b):
    return tuple(sum(a[r+4*k]*b[k+4*c] for k in range(4))
                 for c in range(4) for r in range(4))


def close(a, b):
    return all(math.isclose(x, y, abs_tol=.005, rel_tol=.00005) for x, y in zip(a, b))


IDENTITY = tuple(float(i % 5 == 0) for i in range(16))


def viewer(data):
    # First four adjacent matrices in cViewer. Reject identity/orthographic
    # placeholders and require the engine's projection * view composition.
    matches = []
    for off in range(0, len(data)-255, 4):
        if data[off+60:off+64] != b'\0\0\x80?':
            continue
        world, view, projection, clip = (struct.unpack_from('<16f', data, off+i*64)
                                         for i in range(4))
        if not all(math.isfinite(x) and abs(x) < 1e6 for m in (world, view, projection, clip) for x in m):
            continue
        if not close(world[3::4], (0, 0, 0, 1)) or not close(view[3::4], (0, 0, 0, 1)):
            continue
        if not close(projection[3::4], (0, 1, 0, 0)):
            continue
        if not (.01 < abs(projection[0]) < 100 and .01 < abs(projection[9]) < 100):
            continue
        if not close(product(view, world), IDENTITY) or not close(product(projection, view), clip):
            continue
        if not close(clip[3::4][:3], world[4:7]) or abs(math.hypot(*world[4:7])-1) > .005:
            continue
        matches.append((off, clip))
    return matches


def agents(reader, graphics):
    # UpdateTransports resizes transforms, transaction slots and brake flags
    # together. Check both possible allocator sizes after mUnitModels.
    candidates = []
    for stride in (12, 16):
        at = graphics + 0x10c + 7*stride + 8
        header = reader.read(at, 3*stride)
        a, b, cap = struct.unpack_from('<3I', header)
        s, t, limit = struct.unpack_from('<3I', header, stride)
        f, g, end = struct.unpack_from('<3I', header, 2*stride)
        if (65536 <= a < b <= cap and 65536 <= s < t <= limit and 65536 <= f < g <= end
                and (b-a) % 56 == 0 and (t-s)*14 == b-a == (g-f)*56 and g-f <= 100000):
            candidates.append((at, header, a, s, g-f))
    if len(candidates) != 1:
        return None
    at, header, a, s, count = candidates[0]
    n = min(count, 128)
    slots = reader.read(s, n*4)
    raw = reader.read(a, n*56)
    if (reader.read(at, len(header)) != header or reader.read(s, n*4) != slots
            or reader.read(a, n*56) != raw):
        return None
    points = {}
    duplicate = set()
    for i, (slot,) in enumerate(struct.iter_unpack('<i', slots)):
        if slot in points:
            duplicate.add(slot)
        x, y, z, scale = struct.unpack_from('<4f', raw, i*56+4)
        if (0 <= slot < 100000 and 0 < scale < 100
                and all(abs(v) <= 16384 for v in (x, y, z)) and (x or y)):
            points[slot] = (x, y, z)
    for key in duplicate:
        points.pop(key, None)
    return count, points


class Observations:
    def __init__(self):
        self.offset = None
        self.previous = {}
        self.camera = None
        self.changes = 0
        self.moves = 0
        self.frames = 0
        self.pose = None

    def sample(self, reader, graphics, sequence, tick):
        record = dict(sequence=sequence, tick=tick)
        packet_camera = None
        try:
            if self.offset is None:
                matches = viewer(reader.read(graphics, 4096))
                record['viewer_candidates'] = len(matches)
                if len(matches) == 1:
                    self.offset = matches[0][0]
            if self.offset is not None:
                raw = reader.read(graphics+self.offset, 256)
                matches = viewer(raw)
                if matches and raw == reader.read(graphics+self.offset, 256):
                    clip = matches[0][1]
                    record['viewer_offset'] = self.offset
                    self.frames += 1
                    pose = struct.unpack_from('<16f', raw)
                    if self.pose is not None and not close(pose, self.pose):
                        self.changes += 1
                        record['pose_changed'] = True
                    self.pose = pose
                    if self.camera != clip:
                        packet_camera = self.camera = clip
                else:
                    self.offset = None
        except (OSError, ValueError):
            record['viewer_unavailable'] = True
            self.offset = None
        try:
            snapshot = agents(reader, graphics)
        except (OSError, ValueError):
            snapshot = None
        if snapshot is None:
            self.previous = {}
            record['agents_unavailable'] = True
        else:
            count, points = snapshot
            # These are transient transaction slots, not persistent unit keys.
            moved = sum(.01 < math.dist(value, self.previous[key]) <= 32
                        for key, value in points.items() if key in self.previous)
            self.moves += moved
            record.update(agent_rows=count, unique_sample=len(points), slot_deltas=moved)
            self.previous = points
        return packet_camera, record

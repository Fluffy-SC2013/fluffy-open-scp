"""Offline reference for zoning chunk routing; no polygon rasterizer or native patch.

Derived from cZoningGrid PointQuery/AddOrUpdateParcel/ParcelQuery. Spatial cells
overlap in 2x2 windows, so N cells need N-1 chunk anchors. Keep 256m/32m scales.
Masks must come from a separately verified rasterizer or captured native records.
"""
from dataclasses import dataclass
import math

from zoning_grid_contract import f32


MASK64 = (1 << 64) - 1


@dataclass(frozen=True)
class Layout:
    minimum: tuple
    cells: tuple

    def __post_init__(self):
        if len(self.minimum) != 2 or not all(math.isfinite(v) for v in self.minimum):
            raise ValueError('invalid_origin')
        if len(self.cells) != 2 or any(type(n) is not int or not 2 <= n <= 128 for n in self.cells):
            raise ValueError('invalid_cells')

    @property
    def chunks(self):
        return tuple(n - 1 for n in self.cells)

    def encode(self, xy):
        if len(xy) != 2 or any(type(v) is not int or not 0 <= v < n for v, n in zip(xy, self.chunks)):
            raise ValueError('chunk_outside_layout')
        return xy[0] + self.chunks[0] * xy[1]

    def decode(self, index):
        if type(index) is not int or not 0 <= index < math.prod(self.chunks):
            raise ValueError('invalid_chunk_handle')
        return index % self.chunks[0], index // self.chunks[0]

    def anchor(self, minimum):
        cell, _ = self.point_cell(minimum)
        return tuple(min(v, n - 1) for v, n in zip(cell, self.chunks))

    def point_cell(self, point):
        if len(point) != 2 or not all(math.isfinite(v) for v in point):
            raise ValueError('invalid_point')
        local = [f32(f32(p) - f32(o)) for p, o in zip(point, self.minimum)]
        # Native inclusive max/8-bit subcell endpoints need separate x86 evidence.
        # This reference deliberately handles only the half-open interior domain.
        if any(not 0 <= v < n * 256 for v, n in zip(local, self.cells)):
            raise ValueError('point_outside_half_open_domain')
        cell = tuple(math.trunc(f32(v / 256)) for v in local)
        sub = tuple(math.trunc(f32(f32(v - c * 256) / 32)) for v, c in zip(local, cell))
        return cell, sub

    def point_route(self, point):
        cell, sub = self.point_cell(point)
        candidates = []
        # PointQuery loops X outside, Y inside, searching cell-1 and cell anchors.
        for x in range(max(0, cell[0] - 1), min(cell[0], self.chunks[0] - 1) + 1):
            for y in range(max(0, cell[1] - 1), min(cell[1], self.chunks[1] - 1) + 1):
                candidates.append(self.encode((x, y)))
        return candidates, (cell[0] % 2) | (2 * (cell[1] % 2)), 1 << (sub[1] + 8 * sub[0])


class MaskIndex:
    """Dynamic offline storage keyed by parcel ID, with native-shaped masks.

    Not an ABI replacement: no native slot/free-list or polygon generation claim.
    Taking an explicit anchor keeps geometry/rasterizer assumptions at the edge.
    """
    def __init__(self, layout):
        self.layout = layout
        self.records = {}
        self.buckets = {}
        self.active = True

    def _active(self):
        if not self.active:
            raise ValueError('index_inactive')

    def upsert(self, parcel_id, anchor, masks):
        self._active()
        if type(parcel_id) is not int or parcel_id < 0:
            raise ValueError('invalid_parcel_id')
        if len(masks) != 4 or any(type(v) is not int or not 0 <= v <= MASK64 for v in masks):
            raise ValueError('invalid_masks')
        chunk = self.layout.encode(anchor)
        self.remove(parcel_id)
        self.records[parcel_id] = (chunk, tuple(masks))
        self.buckets.setdefault(chunk, {})[parcel_id] = tuple(masks)

    def remove(self, parcel_id):
        self._active()
        old = self.records.pop(parcel_id, None)
        if old is not None:
            bucket = self.buckets[old[0]]
            del bucket[parcel_id]
            if not bucket:
                del self.buckets[old[0]]

    def point_query(self, point, max_hits):
        self._active()
        if type(max_hits) is not int or max_hits <= 0:
            raise ValueError('invalid_hit_limit')
        candidates, quadrant, bit = self.layout.point_route(point)
        hits = []
        for chunk in candidates:
            for parcel_id, masks in self.buckets.get(chunk, {}).items():
                if masks[quadrant] & bit:
                    hits.append(parcel_id)
                    if len(hits) == max_hits:
                        return hits
        return hits

    def reset(self):
        # Explicit model reset, not a claim about native Init's unplaced table.
        self.records.clear()
        self.buckets.clear()
        self.active = True

    def shutdown(self):
        self.records.clear()
        self.buckets.clear()
        self.active = False

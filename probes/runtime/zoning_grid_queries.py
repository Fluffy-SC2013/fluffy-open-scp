"""Offline query stages after native polygon-to-mask rasterization.

Input masks are explicit: this does not guess missing native raster lookup tables.
Point/PolyQuery return broad-phase mask candidates, not exact polygon intersections.
"""
from zoning_grid_routing import MASK64


def _limit(index, max_hits):
    index._active()
    if type(max_hits) is not int or max_hits <= 0:
        raise ValueError('invalid_hit_limit')


def cell_mask_query(index, cells, max_hits):
    """PolyQuery's mask-consumption stage with per-query duplicate suppression.

    cells is an ordered sequence of ((cellX, cellY), uint64 mask). It is produced
    by a separately verified rasterizer; validate everything before querying.
    """
    _limit(index, max_hits)
    cells = list(cells)
    for cell, mask in cells:
        if len(cell) != 2 or any(type(v) is not int or not 0 <= v < n
                                 for v, n in zip(cell, index.layout.cells)):
            raise ValueError('invalid_query_cell')
        if type(mask) is not int or not 0 <= mask <= MASK64:
            raise ValueError('invalid_query_mask')
    hits, seen = [], set()
    for (cx, cy), mask in cells:
        if mask == 0:
            continue
        q = cx % 2 | (2 * (cy % 2))
        for x in range(max(0, cx - 1), min(cx, index.layout.chunks[0] - 1) + 1):
            for y in range(max(0, cy - 1), min(cy, index.layout.chunks[1] - 1) + 1):
                chunk = index.layout.encode((x, y))
                for parcel_id, masks in index.buckets.get(chunk, {}).items():
                    if parcel_id not in seen and masks[q] & mask:
                        seen.add(parcel_id)
                        hits.append(parcel_id)
                        if len(hits) == max_hits:
                            return hits
    return hits


def parcel_masks(index, parcel_id):
    """Decode a stored query parcel into its four absolute-cell masks."""
    chunk, masks = index.records[parcel_id]
    ax, ay = index.layout.decode(chunk)
    # ParcelQuery uses up to 3x3 neighboring chunk anchors. Expressing its four
    # absolute cells reuses the same routing while avoiding parity aliasing.
    return [((x, y), masks[x % 2 | (2 * (y % 2))])
            for x, y in ((ax, ay), (ax + 1, ay), (ax, ay + 1), (ax + 1, ay + 1))]


def parcel_mask_query(index, parcel_id, max_hits):
    """Stored parcel's broad-phase candidates; native code can include itself.

    Ordering follows cell_mask_query, not native ParcelQuery's chunk traversal.
    Thus capped ordered results are not claimed byte-equivalent to native.
    """
    return cell_mask_query(index, parcel_masks(index, parcel_id), max_hits)


def temporary_parcel_query(index, parcel_id, anchor, masks, max_hits):
    """Model the bounded query lifecycle, including cleanup on early return/error.

    Only new offline IDs are accepted. This is not a native slot allocation model.
    Oversized/unplaced native parcels require a separate path, not this function.
    """
    _limit(index, max_hits)
    if parcel_id in index.records:
        raise ValueError('temporary_id_already_exists')
    index.upsert(parcel_id, anchor, masks)
    try:
        return parcel_mask_query(index, parcel_id, max_hits)
    finally:
        index.remove(parcel_id)

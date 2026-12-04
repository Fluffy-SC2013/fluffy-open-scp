"""Development PolyQuery cell rasterization model from the recovered tables.

Preserves directed half-plane clipping; this is not a general polygon fill.
No original target execution, insertion rasterizer or production/native adapter.
"""
import json
import math

from zoning_grid_contract import f32
from zoning_grid_queries import cell_mask_query
from zoning_grid_routing import MASK64
from zoning_raster_evidence import EXPECTED_SHA256, validate_values


def load_tables(path):
    report = json.loads(path.read_text(encoding='utf-8'))
    if report['sha256'] != EXPECTED_SHA256:
        raise ValueError('raster_evidence_identity_mismatch')
    validate_values(report['tables'])
    return report['tables']


def add(a, b):
    return f32(f32(a) + f32(b))


def sub(a, b):
    return f32(f32(a) - f32(b))


def mul(a, b):
    return f32(f32(a) * f32(b))


def cell_mask(points, cell, tables):
    """points already in grid-local meters; cell is its absolute grid cell XY.

    Maps PolyQuery.c:367–535: edge=current-previous, short-edge skip, vertical
    stripe branch, negative-X Down and positive-X Up lookup branches.
    Assumes ordinary float32 rounding, not a proof of native FPU-state parity.
    """
    mask = MASK64
    cx, cy = cell
    for i, current in enumerate(points):
        previous = points[i - 1]
        dx, dy = sub(current[0], previous[0]), sub(current[1], previous[1])
        if add(mul(dx, dx), mul(dy, dy)) < f32(0.1):
            continue
        if -2**-23 <= dx <= 2**-23:
            relative_x = sub(current[0], mul(cx, 256))
            if dy <= 0:
                limit = math.trunc(mul(add(relative_x, 32), 1 / 32))
                columns = range(max(0, min(8, limit)))
            else:
                start = max(0, math.trunc(mul(relative_x, 1 / 32)))
                columns = range(min(8, start), 8)
            edge_mask = sum(255 << (8 * x) for x in columns)
        else:
            slope = f32(dy / dx)
            # The positive-X branch anchors on PREVIOUS and adds a whole subcell
            # to intercept. The negative-X branch anchors on CURRENT, no +32.
            base = previous if dx > 0 else current
            intercept = sub(sub(base[1], mul(base[0], slope)), mul(cy, 256))
            if dx > 0:
                intercept = add(intercept, 32)
            start_x = mul(cx, 256)
            if dy > 0:
                start_x = add(start_x, 32)
            table = tables['queryUp' if dx > 0 else 'queryDown']
            edge_mask = 0
            for x in range(8):
                value = mul(add(mul(add(mul(x, 32), start_x), slope), intercept), 1 / 32)
                threshold = min(8, max(0, math.trunc(value)))
                edge_mask |= table[threshold] << (8 * x)
        mask &= edge_mask
    return mask


def rasterize(layout, polygon, tables):
    """Bounded half-open cell iteration with native directed-edge masks.

    Whole polygon must lie inside the closed map bounds. Native outside-domain
    behavior remains separate. Cell order is X then Y, as in PolyQuery.
    """
    validate_values(tables)
    if not 3 <= len(polygon) <= 128:
        raise ValueError('invalid_polygon_vertex_count')
    points = []
    for point in polygon:
        if len(point) != 2 or not all(math.isfinite(v) for v in point):
            raise ValueError('invalid_polygon_vertex')
        local = tuple(sub(point[a], layout.minimum[a]) for a in range(2))
        if any(not 0 <= v <= layout.cells[a] * 256 for a, v in enumerate(local)):
            raise ValueError('polygon_outside_model_domain')
        points.append(local)
    first = tuple(math.trunc(min(p[a] for p in points) / 256) for a in range(2))
    last = tuple(min(layout.cells[a] - 1, math.trunc(max(p[a] for p in points) / 256)) for a in range(2))
    return [((x, y), mask) for x in range(first[0], last[0] + 1)
            for y in range(first[1], last[1] + 1)
            if (mask := cell_mask(points, (x, y), tables))]


def polygon_query(index, polygon, tables, max_hits):
    return cell_mask_query(index, rasterize(index.layout, polygon, tables), max_hits)

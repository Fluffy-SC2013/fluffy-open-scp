"""Offline nearshore geometry experiment. Never modifies a project or an installation.

Run with a built single-city 8K package, its saved editor JSON and an output
directory. Requires NumPy, SciPy, contourpy and Pillow. Output is a preview,
not a shipping graph: no portal or trunk junction is invented here.
"""
import argparse
import json
import struct
from pathlib import Path

import contourpy
import numpy as np
from PIL import Image, ImageDraw
from scipy.ndimage import label, map_coordinates
from scipy.spatial import cKDTree

from half_coast_shipping_rail_snap_audit import iter_dbpf_entries


def sample(line, step):
    s = np.r_[0, np.linalg.norm(np.diff(line, axis=0), axis=1).cumsum()]
    t = np.linspace(0, s[-1], max(2, int(np.ceil(s[-1] / step)) + 1))
    return np.stack([np.interp(t, s, col) for col in line.T], axis=1)


def generate(z, sea, mains, offset=32.0):
    if not np.isfinite(offset) or offset < 8:
        raise ValueError("Expected a finite offset of at least one terrain cell")
    n = len(z)
    x = (np.arange(n) + .5 - n / 2) * 8
    shore = contourpy.contour_generator(x=x, y=x, z=z).lines(sea)
    if not shore or not mains:
        return [], []
    # Distances to interpolated sea crossings, not to pixel centres.
    tree = cKDTree(np.concatenate([sample(line, 1) for line in shore]))
    def index(p):
        return ((p[:, ::-1] - x[0]) / 8).T
    def at(grid, p, order=1):
        return map_coordinates(grid, index(p), order=order, mode="constant", cval=0)
    # Never seed a disconnected lake just because it has a coastline.
    basin, _ = label(z <= sea - 1.5)
    ids = set(at(basin, np.concatenate([sample(m, 4) for m in mains]), 0)) - {0}
    if not ids:
        return [], []
    valid = np.isin(basin, list(ids)).astype(np.uint8)
    dist = np.zeros_like(z, dtype=float)
    y, i = np.where(valid)
    dist[y, i] = tree.query(np.c_[x[i], x[y]], distance_upper_bound=offset+16)[0]
    dist = np.minimum(dist, offset+16)
    paths, distances = [], []
    for line in contourpy.contour_generator(x=x, y=x, z=dist).lines(offset):
        # contourpy puts high values on the left. Deep water belongs on the right.
        p = sample(line[::-1], 24)
        # Validate along every chord, including around promontories and shallows.
        run, ds = [], []
        for a, b in zip(p, p[1:]):
            q = sample(np.stack([a, b]), 2)
            d = tree.query(q)[0]
            if (np.all(at(valid, q, 0))
                    and np.all(at(z, q) <= sea-1.5)
                    and np.all(abs(d-offset) <= 6)):
                if not run:
                    run.append(a)
                run.append(b)
                ds.extend(d)
            else:
                if len(run) >= 9:
                    paths.append(np.array(run))
                    distances.extend(ds)
                run, ds = [], []
        if len(run) >= 9:
            paths.append(np.array(run))
            distances.extend(ds)
    return paths, distances


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument("editor", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--offset", type=float, default=32)
    args = parser.parse_args()
    draft = json.loads(args.editor.read_text(encoding="utf-8"))
    sea = draft["seaLevel"]
    tiles = [b for _, _, i, b in iter_dbpf_entries(args.package.read_bytes(), {0x03E421F0})
             if i == 0x8238C400]
    if len(tiles) != 1 or struct.unpack_from(">5I", tiles[0])[1:3] != (1024, 1024):
        raise ValueError("Expected a single 1024-square city height field")
    if draft["sideMeters"] != 8192 or len(draft["cities"]) != 1:
        raise ValueError("Expected a single 8K city draft")
    z = np.frombuffer(tiles[0], "<u2", offset=20).reshape(1024, 1024) * (2048/65535) - 1024
    mains = [np.asarray(r["vertices"])[:, :2] for r in draft["routes"] if r["kind"] == "shipping"]
    paths, distances = generate(z, sea, mains, args.offset)
    result = dict(offset=args.offset, runs=len(paths),
                  lengthMeters=round(sum(np.linalg.norm(np.diff(p, axis=0), axis=1).sum() for p in paths)),
                  distanceP05P50P95=np.percentile(distances, [5,50,95]).round(2).tolist() if distances else [],
                  shippingRoutes=len(mains))
    print(json.dumps(result))
    args.output.mkdir(parents=True, exist_ok=True)
    result["linesXY"] = [p.round(3).tolist() for p in paths]
    (args.output/"candidate.json").write_text(json.dumps(result), encoding="utf-8")
    image = Image.fromarray(np.where((z >= sea)[:, :, None], [207,216,188], [26,64,86]).astype("uint8"))
    draw = ImageDraw.Draw(image)
    for lines, color in [(mains, "#78cdff"), (paths, "#ffb73e")]:
        for p in lines:
            draw.line([tuple(v) for v in (p/8+511.5)], fill=color, width=2)
    image.transpose(Image.Transpose.FLIP_TOP_BOTTOM).save(args.output/"preview.png")


if __name__ == "__main__":
    main()

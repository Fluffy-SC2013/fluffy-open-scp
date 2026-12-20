//! Depth-tested native trees and procedural canopy fallback.
use super::*;

use super::raster::{Canvas, ViewMetrics};
/// Low-detail triangle target per tree instance for region-scale renders.
const LOW_TREE_TRIS: usize = 420;
/// Sun direction used for tree shading (east, north, up).
const TREE_LIGHT: [f64; 3] = [-0.32, 0.54, 0.78];

/// One decoded native tree mesh: transformed vertices, texture and LOD index lists.
struct TreeModel {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    tris: Vec<[u32; 3]>,
    low_tris: Vec<[u32; 3]>,
    texture: DetailTexture,
    height: f32,
}

impl TreeModel {
    /// Decode one `MapModel` (mesh + base64 diffuse PNG) into a rasterisable tree.
    fn decode(model: &MapModel) -> Option<Self> {
        let vertices = model.positions.len() / 3;
        if vertices < 3
            || model.positions.len() != vertices * 3
            || model.normals.len() != vertices * 3
            || model.uvs.len() != vertices * 2
            || model.indices.len() < 3
            || !model.indices.len().is_multiple_of(3)
        {
            return None;
        }
        let png = decode_base64(&model.diffuse_png_base64)?;
        let texture = DetailTexture::decode(&png, 128, None)?;
        let positions: Vec<[f32; 3]> = model
            .positions
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| [c[0], c[1], c[2]])
            .collect();
        let normals: Vec<[f32; 3]> = model
            .normals
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| {
                let len = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
                if len > 1e-6 {
                    [c[0] / len, c[1] / len, c[2] / len]
                } else {
                    [0.0, 0.0, 1.0]
                }
            })
            .collect();
        let uvs: Vec<[f32; 2]> = model
            .uvs
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| [c[0], c[1]])
            .collect();
        let mut tris = Vec::with_capacity(model.indices.len() / 3);
        for tri in model.indices.as_chunks::<3>().0 {
            if tri.iter().all(|&i| (i as usize) < vertices) {
                tris.push(*tri);
            }
        }
        if tris.is_empty() {
            return None;
        }
        let stride = tris.len().div_ceil(LOW_TREE_TRIS).max(1);
        let low_tris = tris.iter().step_by(stride).copied().collect();
        let height = positions
            .iter()
            .map(|p| p[2])
            .fold(0.0f32, f32::max)
            .max(1.0);
        Some(Self {
            positions,
            normals,
            uvs,
            tris,
            low_tris,
            texture,
            height,
        })
    }
}

/// Decoded native tree model set; `None` means use the procedural canopy fallback.
struct NativeForest {
    models: Vec<TreeModel>,
}

impl NativeForest {
    /// Decode every valid native forest model from the appearance assets.
    fn decode(assets: &ArtworkAssets) -> Option<Self> {
        let models: Vec<TreeModel> = assets
            .forest_models
            .iter()
            .filter_map(TreeModel::decode)
            .collect();
        (!models.is_empty()).then_some(Self { models })
    }
}

/// Paint forest canopy: native tree meshes when available, otherwise the
/// procedural clump fallback. Returns `(trees, triangles, models_used, fallback)`.
pub(super) fn draw_forest(
    canvas: &mut Canvas,
    viewport: &Viewport,
    painter: &Painter<'_, '_>,
    assets: &ArtworkAssets,
    zbuf: &mut [f32],
    metrics: &ViewMetrics,
) -> (usize, usize, usize, bool) {
    if let Some(forest) = NativeForest::decode(assets) {
        let (trees, triangles, used) =
            draw_native_forest(canvas, viewport, painter, &forest, zbuf, metrics);
        return (trees, triangles, used, false);
    }
    draw_procedural_forest(canvas, viewport, painter);
    (0, 0, 0, true)
}

/// Rasterise deterministic native tree instances from the forest density mask.
///
/// Trees are scattered on a world-space hash grid, chosen from the loaded models
/// with random yaw/scale, projected with the Vanilla isometric camera and drawn
/// as sun-shaded textured triangles against a depth buffer pre-filled with the
/// terrain. Region renders use decimated LOD meshes and a larger grid; city zoom
/// renders use full meshes and a denser grid, both under instance/triangle caps.
fn draw_native_forest(
    canvas: &mut Canvas,
    viewport: &Viewport,
    painter: &Painter<'_, '_>,
    forest: &NativeForest,
    zbuf: &mut [f32],
    metrics: &ViewMetrics,
) -> (usize, usize, usize) {
    let field = painter.field;
    let Some(mask) = field.forest else {
        return (0, 0, 0);
    };
    let block = painter.block;
    let side_m = f64::from(field.side_meters);
    let zoom = block.half_w < 200.0;
    let m_per_px = metrics.extent_m / (2.0 * f64::from(block.half_w));
    let cell_m = (m_per_px * if zoom { 4.2 } else { 2.2 }).max(4.0);
    let max_trees = if zoom { 1600usize } else { 5000usize };
    let tri_budget = if zoom { 2_400_000usize } else { 2_800_000usize };
    let span_x = viewport.east_span * side_m;
    let span_y = viewport.north_span * side_m;
    let x_min = (viewport.east0 - 0.5) * side_m;
    let y_min = (viewport.north0 - 0.5) * side_m;
    let x_max = x_min + span_x;
    let y_max = y_min + span_y;
    let ix0 = (x_min / cell_m).floor() as i64;
    let ix1 = (x_max / cell_m).ceil() as i64;
    let iy0 = (y_min / cell_m).floor() as i64;
    let iy1 = (y_max / cell_m).ceil() as i64;
    let sea = f64::from(field.sea_level);
    let edge_px_per_m = (f64::from(block.half_w) / span_x).hypot(f64::from(block.half_h) / span_y);
    let scale_px = f64::from(SUPERSAMPLE);
    let models = &forest.models;
    let mut used = vec![false; models.len()];
    let mut trees = 0usize;
    let mut triangles = 0usize;
    let mut verts: Vec<(f32, f32, f32)> = Vec::new();
    let mut raster = TreeRaster { canvas, zbuf };
    for iy in iy0..iy1 {
        for ix in ix0..ix1 {
            if trees >= max_trees || triangles >= tri_budget {
                break;
            }
            let wx = (ix as f64 + 0.15 + 0.70 * hash2(ix as i32, iy as i32, 0x4a11)) * cell_m;
            let wy = (iy as f64 + 0.15 + 0.70 * hash2(ix as i32, iy as i32, 0x4a12)) * cell_m;
            if wx < x_min || wx > x_max || wy < y_min || wy > y_max {
                continue;
            }
            let ef = wx / side_m + 0.5;
            let nf = wy / side_m + 0.5;
            let le = (ef - viewport.east0) / viewport.east_span;
            let ln = (nf - viewport.north0) / viewport.north_span;
            let u = le - ln;
            let v = 1.0 - le - ln;
            if u.abs() + v.abs() > 0.985 {
                continue;
            }
            let density = layer_at(Some(mask), field.side, ef, nf).unwrap_or(0.0);
            if density < 0.10 {
                continue;
            }
            let z_base = painter.height(ef, nf);
            if z_base <= sea + 0.5 {
                continue;
            }
            let clump = fbm(wx / 85.0 + 3.1, wy / 80.0 - 1.7, 0x77aa);
            let chance = if zoom {
                density * (0.55 + 0.45 * clump)
            } else {
                density.sqrt() * density * (0.60 + 0.80 * clump)
            };
            if hash2(ix as i32, iy as i32, 0x4a13) >= chance.clamp(0.0, 0.98) {
                continue;
            }
            let model_idx = ((hash2(ix as i32, iy as i32, 0x4a14) * models.len() as f64) as usize)
                % models.len();
            let model = &models[model_idx];
            let tris: &[[u32; 3]] = if zoom && triangles + model.tris.len() <= tri_budget {
                &model.tris
            } else {
                &model.low_tris
            };
            if triangles + tris.len() > tri_budget {
                continue;
            }
            let yaw = hash2(ix as i32, iy as i32, 0x4a15) * std::f64::consts::TAU;
            let (sin_y, cos_y) = yaw.sin_cos();
            let scale =
                (if zoom { 1.0 } else { 0.78 }) + 0.35 * hash2(ix as i32, iy as i32, 0x4a16);
            let base_px = f64::from(block.cx) + f64::from(block.half_w) * u;
            let lift = painter.lift(z_base, u, v);
            let base_py = f64::from(block.cy) + f64::from(block.half_h) * v - lift;
            let shadow_r = (f64::from(model.height) * scale * edge_px_per_m * 0.42).clamp(0.7, 5.5);
            paint_tree_shadow(raster.canvas, raster.zbuf, base_px, base_py, shadow_r);
            verts.clear();
            for p in &model.positions {
                let rx = f64::from(p[0]) * cos_y - f64::from(p[1]) * sin_y;
                let ry = f64::from(p[0]) * sin_y + f64::from(p[1]) * cos_y;
                let de = rx * scale / span_x;
                let dn = ry * scale / span_y;
                let lz = f64::from(p[2]) * scale;
                let px = f64::from(block.cx) + f64::from(block.half_w) * (le + de - ln - dn);
                let py = f64::from(block.cy)
                    + f64::from(block.half_h) * (1.0 - (le + de) - (ln + dn))
                    - lz * metrics.z_px_per_m
                    - lift;
                let depth = (le + de + ln + dn - 1.0) - metrics.depth_k * (z_base + lz);
                verts.push(((px * scale_px) as f32, (py * scale_px) as f32, depth as f32));
            }
            let drawn =
                rasterise_tree(&mut raster, &verts, tris, model, (sin_y, cos_y), block.gain);
            if drawn == 0 {
                continue;
            }
            triangles += tris.len();
            trees += 1;
            used[model_idx] = true;
        }
    }
    let model_count = used.iter().filter(|&&value| value).count();
    (trees, triangles, model_count)
}

/// Scratch state for textured triangle rasterisation against the terrain z-buffer.
struct TreeRaster<'a> {
    canvas: &'a mut Canvas,
    zbuf: &'a mut [f32],
}

/// Soften the terrain under a tree with an elliptical contact shadow.
fn paint_tree_shadow(canvas: &mut Canvas, zbuf: &[f32], base_px: f64, base_py: f64, radius: f64) {
    let scale = f64::from(SUPERSAMPLE);
    let r = (radius * scale).max(1.0);
    let ry = (r * 0.78).max(1.0);
    let cx = (base_px + radius * 0.35) * scale;
    let cy = (base_py + radius * 0.28) * scale;
    let x0 = ((cx - r).floor() as i64).max(0) as u32;
    let x1 = ((cx + r).ceil() as i64).min(i64::from(canvas.width) - 1) as u32;
    let y0 = ((cy - ry).floor() as i64).max(0) as u32;
    let y1 = ((cy + ry).ceil() as i64).min(i64::from(canvas.height) - 1) as u32;
    for sy in y0..=y1 {
        for sx in x0..=x1 {
            let dx = (f64::from(sx) + 0.5 - cx) / r;
            let dy = (f64::from(sy) + 0.5 - cy) / ry;
            let d2 = dx * dx + dy * dy;
            if d2 >= 1.0 {
                continue;
            }
            let idx = (sy * canvas.width + sx) as usize;
            if zbuf[idx] <= -1.0e6 {
                continue;
            }
            let strength = (0.46 * (1.0 - d2)) as f32;
            let p = canvas.pixels[idx];
            canvas.pixels[idx] = Rgba([
                (f32::from(p[0]) * (1.0 - strength))
                    .round()
                    .clamp(0.0, 255.0) as u8,
                (f32::from(p[1]) * (1.0 - strength))
                    .round()
                    .clamp(0.0, 255.0) as u8,
                (f32::from(p[2]) * (1.0 - strength * 1.06))
                    .round()
                    .clamp(0.0, 255.0) as u8,
                255,
            ]);
        }
    }
}

/// Rasterise one tree's triangles with depth testing, alpha cutout, sun shading
/// and elevation lift; returns the number of written subpixels.
fn rasterise_tree(
    raster: &mut TreeRaster<'_>,
    verts: &[(f32, f32, f32)],
    tris: &[[u32; 3]],
    model: &TreeModel,
    yaw: (f64, f64),
    gain: f32,
) -> usize {
    let (sin_y, cos_y) = yaw;
    let width = raster.canvas.width as i32;
    let height = raster.canvas.height as i32;
    let mut written = 0usize;
    for tri in tris {
        let (ia, ib, ic) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if ia >= verts.len() || ib >= verts.len() || ic >= verts.len() {
            continue;
        }
        let a = verts[ia];
        let b = verts[ib];
        let c = verts[ic];
        let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        if area.abs() < 1.0e-4 {
            continue;
        }
        let inv = 1.0 / area;
        let min_x = (a.0.min(b.0).min(c.0).floor() as i32).max(0);
        let max_x = (a.0.max(b.0).max(c.0).ceil() as i32).min(width - 1);
        let min_y = (a.1.min(b.1).min(c.1).floor() as i32).max(0);
        let max_y = (a.1.max(b.1).max(c.1).ceil() as i32).min(height - 1);
        if min_x > max_x || min_y > max_y {
            continue;
        }
        let (ta, tb, tc) = (model.uvs[ia], model.uvs[ib], model.uvs[ic]);
        let (na, nb, nc) = (model.normals[ia], model.normals[ib], model.normals[ic]);
        let (za, zb, zc) = (
            model.positions[ia][2],
            model.positions[ib][2],
            model.positions[ic][2],
        );
        let inv_height = 1.0 / model.height;
        for sy in min_y..=max_y {
            let py = sy as f32 + 0.5;
            for sx in min_x..=max_x {
                let px = sx as f32 + 0.5;
                let w0 = ((b.0 - px) * (c.1 - py) - (b.1 - py) * (c.0 - px)) * inv;
                let w1 = ((c.0 - px) * (a.1 - py) - (c.1 - py) * (a.0 - px)) * inv;
                let w2 = 1.0 - w0 - w1;
                if w0 < -0.002 || w1 < -0.002 || w2 < -0.002 {
                    continue;
                }
                let depth = w0 * a.2 + w1 * b.2 + w2 * c.2;
                let idx = (sy as u32 * raster.canvas.width + sx as u32) as usize;
                if depth >= raster.zbuf[idx] {
                    continue;
                }
                let u = w0 * ta[0] + w1 * tb[0] + w2 * tc[0];
                let v = w0 * ta[1] + w1 * tb[1] + w2 * tc[1];
                let tex = model.texture.sample(f64::from(u), f64::from(v));
                if tex[3] < 110.0 {
                    continue;
                }
                let nx0 = f64::from(w0 * na[0] + w1 * nb[0] + w2 * nc[0]);
                let ny0 = f64::from(w0 * na[1] + w1 * nb[1] + w2 * nc[1]);
                let nz0 = f64::from(w0 * na[2] + w1 * nb[2] + w2 * nc[2]);
                let nx = nx0 * cos_y - ny0 * sin_y;
                let ny = nx0 * sin_y + ny0 * cos_y;
                let ndl = (nx * TREE_LIGHT[0] + ny * TREE_LIGHT[1] + nz0 * TREE_LIGHT[2]).max(0.0);
                let lift = f64::from(((w0 * za + w1 * zb + w2 * zc) * inv_height).clamp(0.0, 1.0));
                let shade = ((0.60 + 0.76 * ndl) * (0.80 + 0.30 * lift)) as f32;
                let factor = shade * gain;
                let r = (tex[0] * factor * 1.02).clamp(0.0, 255.0) as u8;
                let g = (tex[1] * factor * 1.06).clamp(0.0, 255.0) as u8;
                let btex = (tex[2] * factor * 0.94).clamp(0.0, 255.0) as u8;
                raster.canvas.pixels[idx] = Rgba([r.max(38), g.max(74), btex.max(24), 255]);
                raster.zbuf[idx] = depth;
                written += 1;
            }
        }
    }
    written
}

/// Paint deterministic canopy clumps over the top face from the authored forest
/// density mask. Trees are scattered on a screen-space grid so their clumps read
/// at both region and zoom scale; each tree gets a soft contact shadow, a shaded
/// canopy and fine speckle. This is the fallback when native forest models are
/// absent or invalid.
fn draw_procedural_forest(canvas: &mut Canvas, viewport: &Viewport, painter: &Painter<'_, '_>) {
    let field = painter.field;
    let Some(forest) = field.forest else {
        return;
    };
    let block = painter.block;
    let cell = f64::from(block.tree_cell).max(1.0);
    let radius = f64::from(block.tree_radius).max(0.5);
    let x_start = (f64::from(block.cx) - f64::from(block.half_w)).max(0.0);
    let y_start = (f64::from(block.cy) - f64::from(block.half_h)).max(0.0);
    let x_end = (f64::from(block.cx) + f64::from(block.half_w)).min(f64::from(block.width));
    let y_end = (f64::from(block.cy) + f64::from(block.half_h)).min(f64::from(block.height));
    let cols = ((x_end - x_start) / cell).ceil() as i32;
    let rows = ((y_end - y_start) / cell).ceil() as i32;
    let sea = f64::from(field.sea_level);
    for iy in 0..rows {
        for ix in 0..cols {
            let px = x_start + (f64::from(ix) + hash2(ix, iy, 0x7ee6)) * cell;
            let py = y_start + (f64::from(iy) + hash2(ix, iy, 0x7ee7)) * cell;
            let u = (px - f64::from(block.cx)) / f64::from(block.half_w);
            let v = (py - f64::from(block.cy)) / f64::from(block.half_h);
            if u.abs() + v.abs() > 0.97 {
                continue;
            }
            let east = (u - v + 1.0) * 0.5;
            let north = (1.0 - u - v) * 0.5;
            let (e, n) = viewport.field_uv(east, north);
            let Some(density) = layer_at(Some(forest), field.side, e, n) else {
                continue;
            };
            if density < 0.06 || painter.height(e, n) <= sea + 0.4 {
                continue;
            }
            let wx = (e.clamp(0.0, 1.0) - 0.5) * f64::from(field.side_meters);
            let wy = (n.clamp(0.0, 1.0) - 0.5) * f64::from(field.side_meters);
            let clump = fbm(wx / 95.0 + 3.1, wy / 85.0 - 1.7, 0x77aa);
            let probability = (density * (0.80 + 0.55 * clump)).clamp(0.0, 0.97);
            if hash2(ix, iy, 0x7ee5) >= probability {
                continue;
            }
            let size = radius * (0.72 + 0.55 * hash2(ix, iy, 0x7ee8));
            let variant = hash2(ix, iy, 0x7ee9);
            let lift = painter.lift(painter.height(e, n), u, v);
            paint_tree(
                canvas,
                &block,
                px,
                py - lift,
                size,
                &painter.palette,
                variant,
            );
        }
    }
}

/// Blend one canopy disc and its contact shadow onto the top face of the block.
fn paint_tree(
    canvas: &mut Canvas,
    block: &IsoBlock,
    cx: f64,
    cy: f64,
    radius: f64,
    palette: &Palette,
    variant: f64,
) {
    let gain = block.gain;
    let shadow = [16.0f32, 24.0, 12.0];
    let highlight = mix(
        palette.forest,
        palette.grass,
        (0.20 + 0.30 * variant) as f32,
    );
    let dark = scale(palette.forest, 0.58);
    paint_disc(
        canvas,
        block,
        cx + radius * 0.38,
        cy + radius * 0.50,
        radius * 0.92,
        0x7ef0,
        |d, _lx, _ly, _sp| (shadow, (0.30 * (1.0 - smoothstep(0.15, 1.0, d))) as f32),
    );
    paint_disc(canvas, block, cx, cy, radius, 0x7ef1, |d, lx, ly, sp| {
        let light = (0.55 * (0.5 - 0.5 * lx) + 0.45 * (0.5 - 0.5 * ly)).clamp(0.0, 1.0);
        let shade = (0.64 + 0.68 * light) as f32;
        let speck = (0.84 + 0.36 * sp) as f32;
        let base = mix(dark, highlight, (0.22 + 0.60 * sp) as f32);
        let alpha = (0.94 * (1.0 - smoothstep(0.68, 1.0, d))) as f32;
        (scale(base, shade * speck * gain), alpha)
    });
}

/// Blend a shaded disc of radius `radius` (native pixels) onto top-face subpixels.
fn paint_disc<F>(
    canvas: &mut Canvas,
    block: &IsoBlock,
    cx: f64,
    cy: f64,
    radius: f64,
    seed: u32,
    shade: F,
) where
    F: Fn(f64, f64, f64, f64) -> ([f32; 3], f32),
{
    let scale = f64::from(SUPERSAMPLE);
    let r = radius * scale;
    let scx = cx * scale;
    let scy = cy * scale;
    let x0 = ((scx - r).floor() as i64).max(0) as u32;
    let x1 = ((scx + r).ceil() as i64).min(i64::from(canvas.width) - 1) as u32;
    let y0 = ((scy - r).floor() as i64).max(0) as u32;
    let y1 = ((scy + r).ceil() as i64).min(i64::from(canvas.height) - 1) as u32;
    for sy in y0..=y1 {
        for sx in x0..=x1 {
            let dx = (f64::from(sx) + 0.5 - scx) / scale;
            let dy = (f64::from(sy) + 0.5 - scy) / scale;
            let d = dx.hypot(dy) / radius;
            if d > 1.0 {
                continue;
            }
            let px = (f64::from(sx) + 0.5) / scale;
            let py = (f64::from(sy) + 0.5) / scale;
            let u = (px - f64::from(block.cx)) / f64::from(block.half_w);
            let v = (py - f64::from(block.cy)) / f64::from(block.half_h);
            if u.abs() + v.abs() > 1.0 {
                continue;
            }
            let sp = hash2((sx / 2) as i32, (sy / 2) as i32, seed) as f32;
            let (color, alpha) = shade(d, dx / radius, dy / radius, f64::from(sp));
            if alpha <= 0.002 {
                continue;
            }
            let idx = (sy * canvas.width + sx) as usize;
            let dst = canvas.pixels[idx];
            if dst[3] == 0 {
                continue;
            }
            let inv = 1.0 - alpha;
            canvas.pixels[idx] = Rgba([
                (f32::from(dst[0]) * inv + color[0] * alpha)
                    .round()
                    .clamp(0.0, 255.0) as u8,
                (f32::from(dst[1]) * inv + color[1] * alpha)
                    .round()
                    .clamp(0.0, 255.0) as u8,
                (f32::from(dst[2]) * inv + color[2] * alpha)
                    .round()
                    .clamp(0.0, 255.0) as u8,
                255,
            ]);
        }
    }
}

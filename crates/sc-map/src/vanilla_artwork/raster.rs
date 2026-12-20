//! Supersampled projection, route overlay, shadow and PNG compositing.
use super::*;

/// Supersampled block canvas used while terrain, sides and routes are painted.
pub(super) struct Canvas {
    pub(super) pixels: Vec<Rgba<u8>>,
    pub(super) width: u32,
    pub(super) height: u32,
}

impl Canvas {
    /// Allocate a transparent supersampled canvas.
    fn new(block: &IsoBlock) -> Self {
        let width = block.width * SUPERSAMPLE;
        let height = block.height * SUPERSAMPLE;
        Self {
            pixels: vec![Rgba([0, 0, 0, 0]); (width * height) as usize],
            width,
            height,
        }
    }

    /// Stamp a filled disk clipped to the top face of the block.
    fn stamp(&mut self, block: &IsoBlock, x: f32, y: f32, radius: f32, color: [u8; 3]) {
        let scale = SUPERSAMPLE as f32;
        let cx = x * scale;
        let cy = y * scale;
        let r = radius * scale;
        let x0 = ((cx - r).floor() as i32).max(0);
        let x1 = ((cx + r).ceil() as i32).min(self.width as i32 - 1);
        let y0 = ((cy - r).floor() as i32).max(0);
        let y1 = ((cy + r).ceil() as i32).min(self.height as i32 - 1);
        for sy in y0..=y1 {
            for sx in x0..=x1 {
                let dx = sx as f32 + 0.5 - cx;
                let dy = sy as f32 + 0.5 - cy;
                if dx * dx + dy * dy > r * r {
                    continue;
                }
                let px = (sx as f32 + 0.5) / scale;
                let py = (sy as f32 + 0.5) / scale;
                let u = (px - block.cx) / block.half_w;
                let v = (py - block.cy) / block.half_h;
                if u.abs() + v.abs() <= 1.0 {
                    self.pixels[(sy as u32 * self.width + sx as u32) as usize] =
                        Rgba([color[0], color[1], color[2], 255]);
                }
            }
        }
    }
}

/// Per-view projection scale facts shared by terrain depth and tree rasterisation.
#[derive(Debug, Clone, Copy)]
pub(super) struct ViewMetrics {
    /// Screen pixels per metre of vertical world height.
    pub(super) z_px_per_m: f64,
    /// Depth-buffer slope per metre of world height.
    pub(super) depth_k: f64,
    /// World metres spanned by the sampled extent.
    pub(super) extent_m: f64,
}

impl ViewMetrics {
    /// Derive the vertical scale and depth slope from block geometry and extent.
    fn new(block: &IsoBlock, extent_m: f64) -> Self {
        let sin_t = (f64::from(block.half_h) / f64::from(block.half_w)).clamp(0.05, 0.95);
        let cos_t = (1.0 - sin_t * sin_t).max(0.05).sqrt();
        let diagonal = f64::from(block.half_w) * std::f64::consts::SQRT_2 / extent_m;
        Self {
            z_px_per_m: diagonal * cos_t,
            depth_k: (sin_t / cos_t) * std::f64::consts::SQRT_2 / extent_m,
            extent_m,
        }
    }
}

/// Render a block for one viewport; region images also overlay routes.
pub(super) fn render(
    field: &ArtworkField<'_>,
    viewport: &Viewport,
    routes: bool,
    assets: &ArtworkAssets,
) -> Result<Vec<u8>, String> {
    let block = viewport.block;
    let extent =
        (viewport.east_span.max(viewport.north_span) * f64::from(field.side_meters)).max(1.0);
    let metrics = ViewMetrics::new(&block, extent);
    let m_per_px = extent / (2.0 * f64::from(block.half_w));
    let detail_size = if block.half_w < 200.0 { 128 } else { 256 };
    let native = NativeTerrain::decode(assets, detail_size, field.biome);
    let foam = assets
        .water_foam
        .as_deref()
        .and_then(|png| DetailTexture::decode(png, 128, None));
    let painter = Painter {
        field,
        palette: Palette::for_biome(field.biome),
        block,
        native,
        foam,
        tile_m: (extent / 8.0).max(1.0),
        foam_tile_m: (m_per_px * 55.0).max(1.0),
    };
    let mut canvas = Canvas::new(&block);
    // Terrain depth for top-face pixels, -inf elsewhere; trees and shadows use it.
    let mut zbuf = vec![f32::NEG_INFINITY; (canvas.width * canvas.height) as usize];
    let ss = SUPERSAMPLE as f32;
    let x0 = ((block.cx - block.half_w) * ss).floor().max(0.0) as u32;
    let x1 = ((block.cx + block.half_w) * ss)
        .ceil()
        .min(canvas.width as f32) as u32;
    let y0 = ((block.cy - block.half_h) * ss).floor().max(0.0) as u32;
    let y1 = ((block.cy + block.half_h + block.side_px) * ss)
        .ceil()
        .min(canvas.height as f32) as u32;
    let side_v = block.side_px / block.half_h;
    // Traverse each column from far to near. A rising ridge hides earlier
    // samples; descending slopes cover every row between projected samples.
    for sx in x0..x1 {
        let mut previous = None;
        for sy in y0..y1 {
            let px = (sx as f32 + 0.5) / ss;
            let py = (sy as f32 + 0.5) / ss;
            let u = (px - block.cx) / block.half_w;
            let v = (py - block.cy) / block.half_h;
            let color = if u.abs() + v.abs() <= 1.0 {
                // Vanilla/launcher orientation: top=NE, right=SE, bottom=SW, left=NW.
                let east = f64::from((u - v + 1.0) * 0.5);
                let north = f64::from((1.0 - u - v) * 0.5);
                let (e, n) = viewport.field_uv(east, north);
                let surface = painter.surface(e, n);
                let depth = (east + north - 1.0) - metrics.depth_k * surface.z;
                let lift = painter.lift(surface.z, u.into(), v.into());
                let row = sy.saturating_sub((lift * f64::from(ss)).round() as u32);
                let start = previous.map_or(row, |last: u32| (last + 1).min(row));
                let [r, g, b] = painter.top_color(&surface);
                for y in start..=row {
                    let idx = (y * canvas.width + sx) as usize;
                    zbuf[idx] = depth as f32;
                    canvas.pixels[idx] = Rgba([r, g, b, 255]);
                }
                previous = Some(row);
                continue;
            } else if u.abs() <= 1.0 && v > 1.0 - u.abs() && v <= 1.0 - u.abs() + side_v {
                let is_left = u < 0.0;
                let depth_px = f64::from((v - (1.0 - u.abs())) * block.half_h);
                let (edge_e, edge_n) = if is_left {
                    (0.0, -f64::from(u))
                } else {
                    (f64::from(u), 0.0)
                };
                let (e, n) = viewport.field_uv(edge_e, edge_n);
                let edge_rel = painter.height(e, n) - f64::from(field.sea_level);
                painter.side_color(is_left, f64::from(u * block.half_w), depth_px, edge_rel)
            } else {
                continue;
            };
            canvas.pixels[(sy * canvas.width + sx) as usize] =
                Rgba([color[0], color[1], color[2], 255]);
        }
    }
    let forest_stats = draw_forest(&mut canvas, viewport, &painter, assets, &mut zbuf, &metrics);
    if std::env::var_os("VANILLA_ARTWORK_STATS").is_some() {
        eprintln!(
            "vanilla_artwork stats: trees={} triangles={} models_used={} fallback={}",
            forest_stats.0, forest_stats.1, forest_stats.2, forest_stats.3
        );
    }
    if routes {
        draw_routes(&mut canvas, &block, &painter);
    }
    let shadow = build_shadow(&block);
    composite(&canvas, &block, &shadow)
}

/// Paint roads (yellow) and rail (white) routes over the top face.
fn draw_routes(canvas: &mut Canvas, block: &IsoBlock, painter: &Painter<'_, '_>) {
    let field = painter.field;
    let side_m = f64::from(field.side_meters);
    for route in field.routes {
        let Some((color, radius)) = route_style(route.entry_id) else {
            continue;
        };
        let points = &route.vertices;
        let tangent = |i: usize, axis: usize| -> f64 {
            let a = i.saturating_sub(1);
            let b = (i + 1).min(points.len() - 1);
            let divisor = if a != i && b != i { 2.0 } else { 1.0 };
            f64::from(points[b][axis] - points[a][axis]) / divisor
        };
        let mut samples: Vec<(f32, f32)> = Vec::new();
        for i in 0..points.len().saturating_sub(1) {
            let (p0x, p0y) = project(block, side_m, points[i][0], points[i][1]);
            let (p1x, p1y) = project(block, side_m, points[i + 1][0], points[i + 1][1]);
            let (t0x, t0y) = project_delta(block, side_m, tangent(i, 0), tangent(i, 1));
            let (t1x, t1y) = project_delta(block, side_m, tangent(i + 1, 0), tangent(i + 1, 1));
            let approx = (p1x - p0x).abs()
                + (p1y - p0y).abs()
                + t0x.abs()
                + t0y.abs()
                + t1x.abs()
                + t1y.abs();
            let steps = (approx / 0.45).ceil().clamp(16.0, 16_384.0) as usize;
            for step in 0..=steps {
                let t = step as f32 / steps as f32;
                let t2 = t * t;
                let t3 = t2 * t;
                let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
                let h10 = t3 - 2.0 * t2 + t;
                let h01 = -2.0 * t3 + 3.0 * t2;
                let h11 = t3 - t2;
                let x = h00 * p0x + h10 * t0x + h01 * p1x + h11 * t1x;
                let y = h00 * p0y + h10 * t0y + h01 * p1y + h11 * t1y;
                let u = (x - block.cx) / block.half_w;
                let v = (y - block.cy) / block.half_h;
                if u.abs() + v.abs() <= 1.0 {
                    let z =
                        painter.height(((1.0 + u - v) * 0.5).into(), ((1.0 - u - v) * 0.5).into());
                    samples.push((x, y - painter.lift(z, u.into(), v.into()) as f32));
                }
            }
        }
        for &(x, y) in &samples {
            canvas.stamp(block, x, y, radius, color);
        }
    }
}

/// Map a route entry ID to artwork colour and brush radius, or `None` to skip.
pub(super) fn route_style(entry_id: u32) -> Option<([u8; 3], f32)> {
    let color = route_color(entry_id)?;
    Some((color, if is_rail_entry(entry_id) { 0.90 } else { 1.18 }))
}

/// Project a region-metre point to native region-image pixels.
fn project(block: &IsoBlock, side_m: f64, x: f32, y: f32) -> (f32, f32) {
    let east = f64::from(x) / side_m + 0.5;
    let north = f64::from(y) / side_m + 0.5;
    let u = east - north;
    let v = 1.0 - east - north;
    (
        (f64::from(block.cx) + f64::from(block.half_w) * u) as f32,
        (f64::from(block.cy) + f64::from(block.half_h) * v) as f32,
    )
}

/// Project a region-metre delta to native pixel space for Hermite tangents.
fn project_delta(block: &IsoBlock, side_m: f64, dx: f64, dy: f64) -> (f32, f32) {
    let u = (dx - dy) / side_m;
    let v = -(dx + dy) / side_m;
    (
        (f64::from(block.half_w) * u) as f32,
        (f64::from(block.half_h) * v) as f32,
    )
}

/// Test whether a continuous native point lies inside the top face or cut sides.
fn inside_block(block: &IsoBlock, px: f64, py: f64) -> bool {
    let u = (px - f64::from(block.cx)) / f64::from(block.half_w);
    let v = (py - f64::from(block.cy)) / f64::from(block.half_h);
    if u.abs() + v.abs() <= 1.0 {
        return true;
    }
    u.abs() <= 1.0
        && v > 1.0 - u.abs()
        && v <= 1.0 - u.abs() + f64::from(block.side_px) / f64::from(block.half_h)
}

/// Build the soft drop shadow as full-canvas alpha coverage in 0..=1.
fn build_shadow(block: &IsoBlock) -> Vec<f32> {
    let w = block.width as usize;
    let h = block.height as usize;
    let mut alpha = vec![0.0f32; w * h];
    let sigma = f64::from(block.shadow_sigma).max(0.1);
    let radius = (3.0 * sigma).ceil() as i32 + 1;
    let dx = f64::from(block.shadow_dx);
    let dy = f64::from(block.shadow_dy);
    let shape_x0 = ((f64::from(block.cx - block.half_w) + dx).floor() as i32).clamp(0, w as i32);
    let shape_x1 = ((f64::from(block.cx + block.half_w) + dx).ceil() as i32).clamp(0, w as i32);
    let shape_y0 = ((f64::from(block.cy - block.half_h) + dy).floor() as i32).clamp(0, h as i32);
    let shape_y1 = ((f64::from(block.cy + block.half_h + block.side_px) + dy).ceil() as i32)
        .clamp(0, h as i32);
    let ox0 = (shape_x0 - radius).clamp(0, w as i32) as usize;
    let ox1 = (shape_x1 + radius).clamp(0, w as i32) as usize;
    let oy0 = (shape_y0 - radius).clamp(0, h as i32) as usize;
    let oy1 = (shape_y1 + radius).clamp(0, h as i32) as usize;
    if ox0 >= ox1 || oy0 >= oy1 || shape_x0 >= shape_x1 || shape_y0 >= shape_y1 {
        return alpha;
    }
    let sx0 = shape_x0 as usize;
    let sx1 = shape_x1 as usize;
    let sy0 = shape_y0 as usize;
    let sy1 = shape_y1 as usize;
    let mut mask = vec![0.0f32; w * h];
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let sx = x as f64 + 0.5 - dx;
            let sy = y as f64 + 0.5 - dy;
            // Only the lower part of the block casts the ground shadow; the upper
            // top face would otherwise leak a halo above the diamond (Vanilla wraps
            // only the lower half of the sides).
            let cut = f64::from(block.cy) + 0.15 * f64::from(block.half_h);
            if sy >= cut && inside_block(block, sx, sy) {
                mask[y * w + x] = 1.0;
            }
        }
    }
    let r = radius as usize;
    let mut kernel = vec![0.0f32; 2 * r + 1];
    let mut total = 0.0f32;
    for (i, weight) in kernel.iter_mut().enumerate() {
        let k = i as f64 - r as f64;
        let value = (-0.5 * (k / sigma) * (k / sigma)).exp() as f32;
        *weight = value;
        total += value;
    }
    for weight in &mut kernel {
        *weight /= total;
    }
    let mut temp = vec![0.0f32; w * h];
    for y in sy0..sy1 {
        for x in ox0..ox1 {
            let mut sum = 0.0f32;
            for (i, weight) in kernel.iter().enumerate() {
                let xx = x as i32 + i as i32 - r as i32;
                if xx >= shape_x0 && xx < shape_x1 {
                    sum += mask[y * w + xx as usize] * weight;
                }
            }
            temp[y * w + x] = sum;
        }
    }
    let opacity = block.shadow_opacity;
    for y in oy0..oy1 {
        for x in ox0..ox1 {
            let mut sum = 0.0f32;
            for (i, weight) in kernel.iter().enumerate() {
                let yy = y as i32 + i as i32 - r as i32;
                if yy >= shape_y0 && yy < shape_y1 {
                    sum += temp[yy as usize * w + x] * weight;
                }
            }
            let value = sum * opacity;
            alpha[y * w + x] = if value > 0.006 { value.min(1.0) } else { 0.0 };
        }
    }
    alpha
}

/// Downsample the supersampled block and composite it over the drop shadow.
fn composite(canvas: &Canvas, block: &IsoBlock, shadow: &[f32]) -> Result<Vec<u8>, String> {
    let (w, h) = (block.width, block.height);
    let mut out = RgbaImage::new(w, h);
    let samples = f32::from(SUPERSAMPLE as u16).powi(2);
    for y in 0..h {
        for x in 0..w {
            let mut sr = 0u32;
            let mut sg = 0u32;
            let mut sb = 0u32;
            let mut sa = 0u32;
            for dy in 0..SUPERSAMPLE {
                for dx in 0..SUPERSAMPLE {
                    let p = canvas.pixels
                        [((y * SUPERSAMPLE + dy) * canvas.width + x * SUPERSAMPLE + dx) as usize];
                    if p[3] != 0 {
                        sr += u32::from(p[0]);
                        sg += u32::from(p[1]);
                        sb += u32::from(p[2]);
                        sa += u32::from(p[3]);
                    }
                }
            }
            let block_a = sa as f32 / (255.0 * samples);
            let shadow_a = shadow[(y * w + x) as usize];
            let alpha = block_a + shadow_a * (1.0 - block_a);
            if alpha <= 1e-4 {
                continue;
            }
            let count = sa / 255;
            let (r, g, b) = if count > 0 {
                (
                    sr as f32 / count as f32,
                    sg as f32 / count as f32,
                    sb as f32 / count as f32,
                )
            } else {
                (0.0, 0.0, 0.0)
            };
            let over = block_a / alpha;
            out.put_pixel(
                x,
                y,
                Rgba([
                    (r * over).round().clamp(0.0, 255.0) as u8,
                    (g * over).round().clamp(0.0, 255.0) as u8,
                    (b * over).round().clamp(0.0, 255.0) as u8,
                    (alpha * 255.0).round().clamp(0.0, 255.0) as u8,
                ]),
            );
        }
    }
    encode_png(out)
}

/// Encode RGBA pixels as a PNG byte vector.
fn encode_png(image: RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| format!("vanilla_artwork.encodeFailed: {e}"))?;
    Ok(out.into_inner())
}

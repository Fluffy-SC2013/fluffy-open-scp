//! Visible EcoMap layer. Brush events invalidate tiles; only render passes
//! create GPUI images. Keep one texel of neighboring data on each edge so
//! GPUI's filtered atlas sampling agrees at seams, including fractional DPI.
use super::{
    point_at,
    resources::{Grid, GridChange},
};
use glam::Vec2;
use gpui::{Bounds, ContentMask, Corners, RenderImage, Window, px, size};
use std::sync::Arc;

struct Tile {
    origin: [usize; 2],
    end: [usize; 2],
    image: Option<Arc<RenderImage>>,
    dirty: bool,
}

#[derive(Default)]
pub(super) struct Tiles {
    side: usize,
    edge: usize,
    columns: usize,
    tiles: Vec<Tile>,
    retired: Vec<Arc<RenderImage>>,
}

impl Tiles {
    pub fn new(side: usize) -> Self {
        // Bound draw calls even on large EGB snapshots. A typical 128² map
        // uses 16² tiles, and a small brush usually intersects 1–4 of them.
        let edge = side.div_ceil(8).max(16);
        let columns = side.div_ceil(edge);
        let mut tiles = Vec::with_capacity(columns * columns);
        for y in (0..side).step_by(edge) {
            for x in (0..side).step_by(edge) {
                tiles.push(Tile {
                    origin: [x, y],
                    end: [(x + edge).min(side), (y + edge).min(side)],
                    image: None,
                    dirty: true,
                })
            }
        }
        Self {
            side,
            edge,
            columns,
            tiles,
            retired: vec![],
        }
    }
    pub fn invalidate(&mut self, area: GridChange) {
        if self.side == 0 {
            return;
        }
        let [x0, y0] = area.min.map(|v| v.saturating_sub(1) / self.edge);
        let [x1, y1] = area.max.map(|v| ((v + 1).min(self.side - 1)) / self.edge);
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.tiles[y * self.columns + x].dirty = true
            }
        }
    }
    pub fn update(&mut self, grid: &Grid, color: u32) {
        debug_assert_eq!(self.side, grid.size);
        for tile in &mut self.tiles {
            if !tile.dirty {
                continue;
            }
            let current = tile_image(grid, color, tile.origin, tile.end);
            if let Some(old) = tile.image.replace(current) {
                self.retired.push(old)
            }
            tile.dirty = false
        }
    }
    pub fn release(&mut self) -> Vec<Arc<RenderImage>> {
        let previous = std::mem::take(self);
        let mut images = previous.retired;
        images.extend(previous.tiles.into_iter().filter_map(|tile| tile.image));
        images
    }
    pub fn paint(&mut self, w: &mut Window, top: Vec2, side: f32) {
        for old in self.retired.drain(..) {
            let _ = w.drop_image(old);
        }
        if self.tiles.is_empty() {
            return;
        }
        let scale = w.scale_factor();
        let unit = side / self.side as f32;
        for tile in &self.tiles {
            let Some(image) = &tile.image else { continue };
            let origin = top + Vec2::new(tile.origin[0] as f32, tile.origin[1] as f32) * unit;
            let end = top + Vec2::new(tile.end[0] as f32, tile.end[1] as f32) * unit;
            let snap = |v: Vec2| (v * scale).round() / scale;
            let rect = |a: Vec2, b: Vec2| {
                let span = b - a;
                Bounds::new(point_at(a), size(px(span.x), px(span.y)))
            };
            let mask = ContentMask {
                bounds: rect(snap(origin), snap(end)),
            };
            let padding = Vec2::splat(unit);
            let padded = rect(origin - padding, end + padding);
            w.with_content_mask(Some(mask), |w| {
                let _ = w.paint_image(padded, Corners::default(), image.clone(), 0, false);
            })
        }
    }
}

// GPUI uploads BGRA; preserve exactly the previous grid's 16-bit color ramp.
fn pixel(raw: i32, color: u32) -> [u8; 4] {
    let v = raw.clamp(0, 65535) as u32;
    let mix = |channel: u32, base: u32| ((base * (65535 - v) + channel * v) / 65535) as u8;
    [
        mix(color & 255, 45),
        mix((color >> 8) & 255, 32),
        mix(color >> 16, 20),
        255,
    ]
}
fn tile_image(
    grid: &Grid,
    color: u32,
    [x0, y0]: [usize; 2],
    [x1, y1]: [usize; 2],
) -> Arc<RenderImage> {
    let width = x1 - x0 + 2;
    let height = y1 - y0 + 2;
    let mut pixels = Vec::with_capacity(width * height * 4);
    let sample = |v: usize| v.saturating_sub(1).min(grid.size - 1);
    for y in y0..y1 + 2 {
        let start = sample(y) * grid.size;
        let row = &grid.values[start..start + grid.size];
        pixels.extend_from_slice(&pixel(row[sample(x0)], color));
        for &value in &row[x0..x1] {
            pixels.extend_from_slice(&pixel(value, color))
        }
        pixels.extend_from_slice(&pixel(row[x1.min(grid.size - 1)], color))
    }
    let frame = image::RgbaImage::from_raw(width as u32, height as u32, pixels)
        .expect("complete BGRA grid tile");
    Arc::new(RenderImage::new(vec![image::Frame::new(frame)]))
}

#[cfg(test)]
mod tests {
    use super::{Grid, GridChange, RenderImage, Tiles, pixel};
    use openscp_app::resources::{Brush, Document, WIND};
    use std::{sync::Arc, time::Instant};

    fn check_pixels(cache: &Tiles, grid: &Grid, color: u32) {
        for tile in &cache.tiles {
            let [x, y] = tile.origin;
            let [ex, ey] = tile.end;
            let pixels = tile.image.as_ref().unwrap().as_bytes(0).unwrap();
            assert_eq!(pixels.len(), 4 * (ex - x + 2) * (ey - y + 2));
            for row in y..ey + 2 {
                for col in x..ex + 2 {
                    let pos = 4 * ((row - y) * (ex - x + 2) + (col - x));
                    let index = |v: usize| v.saturating_sub(1).min(grid.size - 1);
                    let value = grid.values[index(row) * grid.size + index(col)];
                    assert_eq!(&pixels[pos..pos + 4], pixel(value, color));
                }
            }
        }
    }

    #[test]
    fn resource_tiles_drag_spacing_uses_both_world_axes() {
        use super::super::drag_steps;
        use glam::Vec2;
        let b = [-1500., 500., -476., 2548.];
        assert_eq!(drag_steps(b, Vec2::ZERO, Vec2::splat(0.01), 48.), 1);
        assert_eq!(drag_steps(b, Vec2::ZERO, Vec2::X * 0.5, 8.), 64);
        assert_eq!(drag_steps(b, Vec2::ZERO, Vec2::Y * 0.5, 8.), 128);
        assert_eq!(drag_steps(b, Vec2::ZERO, Vec2::splat(0.5), 8.), 144);
    }
    #[test]
    fn resource_tiles_preserve_gutters_and_reuse_clean_atlas_entries() {
        let mut grid = Grid {
            id: 42,
            size: 47,
            values: (0..47 * 47).map(|i| i * 30 - 7).collect(),
        };
        let color = 0xe9ba68;
        let mut cache = Tiles::new(grid.size);
        cache.update(&grid, color);
        check_pixels(&cache, &grid, color);
        let icons = cache
            .tiles
            .iter()
            .map(|tile| tile.image.as_ref().unwrap().id)
            .collect::<Vec<_>>();
        for x in [15, 16, 17] {
            grid.values[15 * grid.size + x] = 65534;
            cache.invalidate(GridChange {
                site: 0,
                layer: 42,
                min: [x, 15],
                max: [x, 15],
            });
        }
        assert!(cache.retired.is_empty());
        cache.update(&grid, color);
        assert_eq!(cache.retired.len(), 4);
        for (i, tile) in cache.tiles.iter().enumerate() {
            assert_eq!(
                tile.image.as_ref().unwrap().id != icons[i],
                matches!(i, 0 | 1 | 3 | 4)
            );
        }
        check_pixels(&cache, &grid, color);
        cache.update(&grid, color);
        assert_eq!(cache.retired.len(), 4);
        assert_eq!(cache.release().len(), 13);
        assert!(cache.release().is_empty())
    }
    fn old_frame(grid: &Grid, color: u32) -> Arc<RenderImage> {
        let size = grid.size as u32;
        let frame = image::RgbaImage::from_fn(size, size, |x, y| {
            image::Rgba(pixel(grid.values[(y * size + x) as usize], color))
        });
        Arc::new(RenderImage::new(vec![image::Frame::new(frame)]))
    }
    fn changed_bytes(tiles: &mut Tiles, grid: &Grid, color: u32) -> usize {
        let bytes = tiles
            .tiles
            .iter()
            .filter(|t| t.dirty)
            .map(|t| 4 * (t.end[0] - t.origin[0] + 2) * (t.end[1] - t.origin[1] + 2))
            .sum();
        tiles.update(grid, color);
        tiles.retired.clear();
        bytes
    }

    #[test]
    #[ignore = "requires RegionTerrain0"]
    fn resource_tiles_continuous_real_city() {
        let path = std::env::var("OPENSCP_TERRAIN_PACKAGE").unwrap();
        let start = Instant::now();
        let mut doc = Document::new(
            serde_json::json!({"packagePath":path,"group":"A0B60DDE"}),
            None,
        )
        .unwrap();
        let loaded = start.elapsed();
        let site = doc.sites.iter().position(|s| s.uid == "1031").unwrap();
        let layer = 0xd779c976;
        let color = 0xbba99a;
        let gidx = doc.sites[site]
            .grids
            .iter()
            .position(|g| g.id == layer)
            .unwrap();
        let size = doc.sites[site].grids[gidx].size;
        let before = doc.sites[site].grids[gidx].values.clone();
        let mut cache = Tiles::new(size);
        cache.update(&doc.sites[site].grids[gidx], color);
        let [x0, y0, x1, y1] = doc.sites[site].bounds;
        let mut prior_bytes = 0;
        let mut new_bytes = 0;
        let mut prior_time = std::time::Duration::ZERO;
        let mut frames = vec![];
        let mut elapsed = std::time::Duration::ZERO;
        for i in 0..256 {
            let t = i as f64 / 255.;
            let center = [
                x0 + (x1 - x0) * (0.04 + t * 0.92),
                y0 + (y1 - y0) * (0.5 + 0.32 * (t * 15.).sin()),
            ];
            let start = Instant::now();
            doc.stamp(
                Brush {
                    site,
                    layer,
                    center,
                    radius: 48.,
                    value: 32768,
                },
                0,
            )
            .unwrap();
            for area in doc.drain_changes() {
                cache.invalidate(area)
            }
            let grid = &doc.sites[site].grids[gidx];
            if i % 4 == 3 {
                new_bytes += changed_bytes(&mut cache, grid, color);
                elapsed += start.elapsed();
                frames.push(elapsed);
                elapsed = std::time::Duration::ZERO;
            } else {
                elapsed += start.elapsed()
            }
            let start = Instant::now();
            let frame = std::hint::black_box(old_frame(grid, color));
            prior_bytes += frame.as_bytes(0).unwrap().len();
            drop(frame);
            prior_time += start.elapsed();
            if i % 4 == 3 {
                check_pixels(&cache, grid, color)
            }
        }
        frames.sort();
        eprintln!(
            "eco benchmark load={loaded:?} grid={size}x{size} site=1031 width={}m samples=256 frames=64 old_image_only={prior_time:?} new_brush_plus_images={:?} new_p95={:?} max={:?} old_image_bytes={prior_bytes} new_image_bytes={new_bytes}",
            x1 - x0,
            frames.iter().sum::<std::time::Duration>(),
            frames[60],
            frames[63]
        );
        assert!(new_bytes < prior_bytes);
        let painted = doc.sites[site].grids[gidx].values.clone();
        assert_ne!(before, painted);
        let initial_wind = doc.sites[site].wind;
        doc.stamp(
            Brush {
                site,
                layer: WIND,
                center: [x0 + 10., y0 + 10.],
                radius: 0.,
                value: 217,
            },
            256,
        )
        .unwrap();
        assert_eq!(doc.sites[site].wind, Some(217));
        doc.undo();
        assert_eq!(doc.sites[site].wind, initial_wind);
        assert_eq!(doc.drain_changes().count(), 0);
        doc.undo();
        assert_eq!(doc.count(), 0);
        for patch in doc.drain_changes() {
            cache.invalidate(patch)
        }
        let grid = &doc.sites[site].grids[gidx];
        assert_eq!(before, grid.values);
        cache.update(grid, color);
        check_pixels(&cache, grid, color);
        doc.redo().unwrap();
        assert_eq!(doc.count(), 256);
        for patch in doc.drain_changes() {
            cache.invalidate(patch)
        }
        let grid = &doc.sites[site].grids[gidx];
        assert_eq!(painted, grid.values);
        cache.update(grid, color);
        check_pixels(&cache, grid, color);
        let center = [x0 + (x1 - x0) * 0.04, y0 + (y1 - y0) * 0.5];
        doc.stamp(
            Brush {
                site,
                layer,
                center,
                radius: 48.,
                value: 0,
            },
            256,
        )
        .unwrap();
        assert!(!doc.can_redo());
        assert!(doc.drain_changes().count() > 0);
        doc.stamp(
            Brush {
                site,
                layer,
                center,
                radius: 48.,
                value: 0,
            },
            257,
        )
        .unwrap();
        assert_eq!(doc.drain_changes().count(), 0);
    }
}

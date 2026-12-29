//! Sampling and smoothing operate on the authoritative CPU height buffer.
//! No viewport readback, resampling of the whole map or persistent state.
#[path = "terrain_flatten.rs"]
mod flatten;
use super::{Content, Editor, Rect, Tool, Vec2};

#[derive(Default)]
pub struct TerrainTools {
    reference: Option<u16>,
    area: flatten::Area,
    // Three rows of horizontal binomial sums, reused across dabs.
    rows: Vec<f32>,
}
impl TerrainTools {
    pub fn reference(&self) -> Option<u16> {
        self.reference
    }
    pub fn release(&mut self) {
        self.reference = None
    }
}

pub struct Reading {
    pub xy: Vec2,
    pub elevation: f32,
    pub grade: f32,
    raw: u16,
}

impl Editor {
    pub fn terrain_cell_meters(&self) -> f32 {
        self.doc.extent / self.doc.size[0].max(self.doc.size[1]) as f32
    }
    pub fn terrain_reading(&self) -> Option<Reading> {
        let Content::Height { data, .. } = &self.doc.content else {
            return None;
        };
        let p = self.cursor?;
        let dimensions = Vec2::from_array(self.doc.size.map(|v| v as f32));
        let cell = self.terrain_cell_meters();
        if !p.is_finite()
            || p.min_element() < 0.
            || p.cmpge(dimensions).any()
            || cell <= 0.
            || self.doc.scale <= 0.
        {
            return None;
        }
        let [w, h] = self.doc.size.map(|n| n as usize);
        let (x, y) = (p.x as usize, p.y as usize);
        let raw = data[y * w + x];
        // Centered differences inside the grid, one-sided on its four edges.
        let (left, right) = (x.saturating_sub(1), (x + 1).min(w - 1));
        let (below, above) = (y.saturating_sub(1), (y + 1).min(h - 1));
        let slope = |a, b, steps: usize| {
            (b as f32 - a as f32) / (self.doc.scale * cell * steps.max(1) as f32)
        };
        let dx = slope(data[y * w + left], data[y * w + right], right - left);
        let dy = slope(data[below * w + x], data[above * w + x], above - below);
        Some(Reading {
            xy: (p - dimensions * 0.5) * cell,
            raw,
            elevation: raw as f32 / self.doc.scale - 1024.,
            grade: dx.hypot(dy) * 100.,
        })
    }

    pub fn sample_terrain(&mut self) {
        let Some(reading) = self.terrain_reading() else {
            return;
        };
        self.finish();
        self.terrain.reference = Some(reading.raw.min(self.doc.limit));
        self.tool = Tool::Level;
    }

    pub(super) fn smooth_terrain(&mut self, p: Vec2, r: Rect, radius: f32) {
        if !matches!(self.doc.content, Content::Height { .. }) {
            return;
        }
        self.capture(r, 2);
        let Content::Height { data, .. } = &mut self.doc.content else {
            return;
        };
        let [w, h] = self.doc.size.map(|v| v as usize);
        let (x, y, n) = (r.x as usize, r.y as usize, r.w as usize);
        let rows = &mut self.terrain.rows;
        rows.resize(3 * n, 0.);
        let (mut prev, rest) = rows.split_at_mut(n);
        let (mut here, mut next) = rest.split_at_mut(n);
        // The largest 3×3 sum is 16 × 65535, exactly representable in f32.
        let horizontal = |dst: &mut [f32], src: &[u16]| {
            let mut left = src[x.saturating_sub(1)] as f32;
            let mut center = src[x] as f32;
            for k in 0..n {
                let right = src[(x + k + 1).min(w - 1)] as f32;
                dst[k] = left + 2. * center + right;
                left = center;
                center = right;
            }
        };
        let scan = |j: usize| j * w..(j + 1) * w;
        horizontal(prev, &data[scan(y.saturating_sub(1))]);
        horizontal(here, &data[scan(y)]);
        let amount = (self.power as f32 / 16.).min(1.);
        let mut changed = false;
        for offset in 0..r.h as usize {
            let j = y + offset;
            // Capture the next source row before touching this line. A 3×3
            // [1 2 1] blur can then be applied in-place without directional bias.
            horizontal(next, &data[scan((j + 1).min(h - 1))]);
            let dy = (j as f32 + 0.5) - p.y;
            let dst = &mut data[j * w + x..j * w + x + n];
            for (k, v) in dst.iter_mut().enumerate() {
                let dx = (x + k) as f32 + 0.5 - p.x;
                let d2 = dx * dx + dy * dy;
                if d2 >= radius * radius {
                    continue;
                }
                let avg = (prev[k] + 2. * here[k] + next[k]) / 16.;
                let weight = amount * (1. - d2.sqrt() / radius);
                let value =
                    ((*v as f32 + (avg - *v as f32) * weight).round() as u16).min(self.doc.limit);
                changed |= value != *v;
                *v = value;
            }
            (prev, here, next) = (here, next, prev);
        }
        if changed {
            self.pending.painted = true;
            self.invalidate(r)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Content, Editor, Tool, Vec2};
    use crate::document::Document;
    use std::time::Instant;

    fn terrain(n: usize, samples: Vec<u16>) -> Editor {
        let mut doc = Document::height("terrain".into(), n as u32, samples);
        doc.extent = n as f32 * 8.;
        doc.scale = 32.;
        doc.sea = -700.;
        let mut ed = Editor::new(doc);
        ed.dirty = None;
        ed
    }
    fn heights(ed: &Editor) -> &[u16] {
        let Content::Height { data, .. } = &ed.doc.content else {
            unreachable!()
        };
        data
    }
    #[test]
    fn readings_follow_world_axes_scale_and_boundary_slopes() {
        let mut ed = terrain(
            8,
            (0..64)
                .map(|i| 10000 + (i % 8) * 96 + (i / 8) * 128)
                .collect(),
        );
        for i in [0, 7, 36, 56, 63] {
            let p = Vec2::new((i % 8) as f32 + 0.5, (i / 8) as f32 + 0.5);
            ed.cursor = Some(p);
            let sample = ed.terrain_reading().unwrap();
            assert_eq!(sample.xy, (p - 4.) * 8.);
            assert_eq!(sample.elevation, heights(&ed)[i] as f32 / 32. - 1024.);
            assert!((sample.grade - 62.5).abs() < 1e-4);
        }
        for p in [
            Vec2::new(-0.1, 1.),
            Vec2::new(8., 3.),
            Vec2::splat(f32::NAN),
        ] {
            ed.cursor = Some(p);
            ed.sample_terrain();
            assert!(ed.terrain_reading().is_none());
            assert!(ed.terrain.reference().is_none());
        }
        let mut single = terrain(1, vec![123]);
        single.cursor = Some(Vec2::splat(0.5));
        assert_eq!(single.terrain_reading().unwrap().grade, 0.);
    }
    #[test]
    fn pin_preserves_height_across_distinct_strokes_and_release_restores_local_sampling() {
        let mut ed = terrain(32, (0..1024).map(|i| 12000 + i).collect());
        ed.tool = Tool::Sample;
        ed.cursor = Some(Vec2::splat(0.5));
        ed.sample_terrain();
        assert!(!ed.changed() && !ed.can_undo() && ed.dirty.is_none());
        assert!(ed.tool == Tool::Level);
        assert_eq!(ed.terrain.reference(), Some(12000));
        ed.power = 16;
        ed.radius = 3;
        for i in [10, 20] {
            let p = Vec2::splat(i as f32 + 0.5);
            ed.line(p, p);
            ed.finish();
            assert_eq!(heights(&ed)[i * 33], 12000)
        }
        ed.history(false);
        assert_eq!(heights(&ed)[20 * 33], 12660);
        assert_eq!(heights(&ed)[10 * 33], 12000);
        ed.history(true);
        assert_eq!(heights(&ed)[20 * 33], 12000);
        ed.terrain.release();
        let p = Vec2::splat(25.5);
        ed.line(p, p);
        ed.finish();
        assert_eq!(heights(&ed)[25 * 33], 12825);
    }

    #[test]
    fn smoothing_matches_snapshot_filter_across_tile_edges_and_corner_dabs() {
        let n = 67;
        let source = (0..n * n)
            .map(|i| ((i * 1973 + 12) % 52000) as u16)
            .collect::<Vec<_>>();
        for p in [Vec2::new(31.9, 32.2), Vec2::splat(0.5), Vec2::splat(66.5)] {
            let mut ed = terrain(n, source.clone());
            ed.tool = Tool::Smooth;
            ed.radius = 9;
            ed.power = 11;
            ed.line(p, p);
            ed.finish();
            let changed = ed.dirty.unwrap();
            assert!(changed.w <= 19 && changed.h <= 19);
            for i in 0..n * n {
                let (x, y) = (i % n, i / n);
                let dist = (Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - p).length();
                let mut expected = source[i];
                if dist < 9. {
                    let mut sum = 0u32;
                    for dy in -1isize..=1 {
                        for dx in -1isize..=1 {
                            let k = x.saturating_add_signed(dx).min(n - 1);
                            let j = y.saturating_add_signed(dy).min(n - 1);
                            let scale = |d| if d == 0 { 2 } else { 1 };
                            sum += u32::from(source[j * n + k]) * scale(dx) * scale(dy);
                        }
                    }
                    let a = source[i] as f32;
                    expected = (a + (sum as f32 / 16. - a) * (11. / 16. * (1. - dist / 9.))).round()
                        as u16;
                }
                assert_eq!(heights(&ed)[i], expected, "sample {i}");
            }
            let output = heights(&ed).to_vec();
            ed.history(false);
            assert_eq!(heights(&ed), source);
            ed.history(true);
            assert_eq!(heights(&ed), output);
        }
    }

    #[test]
    fn flat_or_limited_terrain_does_not_gain_a_spurious_history_entry() {
        let mut ed = terrain(16, vec![14000; 256]);
        ed.tool = Tool::Smooth;
        ed.doc.limit = 14000;
        ed.line(Vec2::splat(0.2), Vec2::splat(14.5));
        ed.finish();
        assert!(ed.dirty.is_none() && !ed.can_undo() && !ed.changed());
    }

    #[test]
    fn continuous_smoothing_reuses_three_rows_and_one_undo_on_4096_grid() {
        let n = 4096;
        let mut samples = vec![12000; n * n];
        for y in 1700..2300 {
            for x in 1800..3200 {
                samples[y * n + x] += ((x + y) % 2) as u16 * 1500;
            }
        }
        let mut ed = terrain(n, samples);
        ed.tool = Tool::Smooth;
        ed.radius = 96;
        let mut times = Vec::new();
        let mut last = Vec2::splat(2000.);
        for i in 1..=240 {
            let point = Vec2::new(2000. + i as f32 * 4., 2000. + (i as f32 / 40.).sin() * 80.);
            let t = Instant::now();
            ed.line(last, point);
            ed.cursor = Some(point);
            assert!(ed.terrain_reading().is_some());
            times.push(t.elapsed());
            last = point;
            let rect = ed.dirty.take().unwrap();
            assert!(rect.w <= 193 && rect.h <= 193);
            assert!(ed.terrain.rows.len() <= 3 * 193);
        }
        ed.finish();
        times.sort_unstable();
        eprintln!(
            "4096² smooth + sample, 240 steps at 96 cells, CPU p50 {:?} p95 {:?}",
            times[120], times[228]
        );
        ed.history(false);
        assert!(!ed.changed() && !ed.can_undo());
        for y in 1850..2150 {
            for x in 1900..3100 {
                assert_eq!(heights(&ed)[y * n + x], 12000 + ((x + y) % 2) as u16 * 1500);
            }
        }
    }
}

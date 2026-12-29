//! One authored plateau may span several drags. Keep its uncommitted path in
//! metres and reapply the existing compiler to the original samples on release.
use super::super::{Content, Editor, HISTORY_BYTES, Rect, Tool, Vec2};
use crate::document::Vertex;
use openscp_project::MapProject;

pub(super) struct Area {
    pub radius: u32,
    pub percent: u32,
    points: Vec<[f64; 2]>,
    drag: Vec<[f64; 2]>,
    applied: Option<u64>,
    error: Option<String>,
}
impl Default for Area {
    fn default() -> Self {
        Self {
            radius: 256,
            percent: 100,
            points: Vec::new(),
            drag: Vec::new(),
            applied: None,
            error: None,
        }
    }
}
fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
impl Area {
    // MapViewer3D.vue::sampleResourceStroke. Interpolate from the last
    // accepted point, not the last mouse event. Dense events must accumulate.
    fn append(&mut self, q: [f64; 2]) {
        let Some(&start) = self.drag.last() else {
            self.drag.push(q);
            return;
        };
        let spacing = (self.radius as f64 / 2.).max(4.);
        let count = ((distance(start, q) / spacing).floor() as usize).min(512 - self.drag.len());
        for k in 1..=count {
            let axis = |i: usize| start[i] + (q[i] - start[i]) * k as f64 / count as f64;
            self.drag.push([axis(0), axis(1)])
        }
    }
    // MapProjectWorkbench.vue::stampMany. The final median must be taken
    // over the union, never a sequence of independent circular averages.
    fn merge(&mut self) -> bool {
        let spacing = (self.radius as f64 * 0.05).max(8.);
        let n = self.points.len();
        for q in self.drag.drain(..) {
            if self
                .points
                .last()
                .is_none_or(|p| distance(*p, q) >= spacing)
            {
                self.points.push(q)
            }
        }
        let changed = self.points.len() != n;
        if self.points.len() > 4096 {
            self.points.drain(..self.points.len() - 4096);
        }
        changed
    }
}
struct Patch {
    rect: Rect,
    samples: Vec<u16>,
}
impl Patch {
    fn compute(
        data: &[u16],
        side: usize,
        extent: f64,
        limit: u16,
        area: &Area,
    ) -> Result<Self, String> {
        let cell = extent / side as f64;
        let radius = area.radius as f64;
        // Only cells with a nonzero stamp weight can move. Keep one unmodified
        // neighbour on every side, including during all four relaxation passes.
        // On irregular imported grids avoid changing the metric by re-centring.
        let mut lo = [side; 2];
        let mut hi = [0; 2];
        for p in &area.points {
            for i in 0..2 {
                let pos = p[i] + extent * 0.5;
                let first = ((pos - radius) / cell).floor() as usize;
                let end = ((pos + radius) / cell).ceil() as usize;
                lo[i] = lo[i].min(first.saturating_sub(1));
                hi[i] = hi[i].max((end + 1).min(side));
            }
        }
        let n = if cell.fract() == 0. {
            (hi[0] - lo[0]).max(hi[1] - lo[1])
        } else {
            side
        };
        let (x, y) = (lo[0].min(side - n), lo[1].min(side - n));
        let meters = n as f64 * cell;
        let local = area
            .points
            .iter()
            .map(|q| {
                if n == side {
                    *q
                } else {
                    let axis = |i: usize, offset: usize| {
                        q[i] + extent * 0.5 - (offset as f64 * cell + meters * 0.5)
                    };
                    [axis(0, x), axis(1, y)]
                }
            })
            .collect::<Vec<_>>();
        let mut samples = Vec::with_capacity(n * n);
        for row in y..y + n {
            let start = row * side + x;
            samples.extend_from_slice(&data[start..start + n]);
        }
        let strength = (area.percent as f64 / 100. * 512.).round();
        MapProject::flatten_region(
            &mut samples,
            n,
            if n == side { extent } else { meters },
            radius,
            &local,
            strength,
        )?;
        if limit != u16::MAX {
            for h in &mut samples {
                *h = (*h).min(limit)
            }
        }
        Ok(Self {
            rect: Rect {
                x: x as u32,
                y: y as u32,
                w: n as u32,
                h: n as u32,
            },
            samples,
        })
    }
}
impl Editor {
    pub fn brush_radius_cells(&self) -> f32 {
        if self.tool == Tool::Flatten {
            self.terrain.area.radius as f32 / self.terrain_cell_meters()
        } else {
            self.radius as f32
        }
    }
    pub fn flatten_pending(&self) -> bool {
        !self.terrain.area.drag.is_empty()
    }
    pub fn flatten_controls(&self) -> (u32, u32, usize) {
        let a = &self.terrain.area;
        (
            a.radius,
            a.percent,
            (a.points.len() + a.drag.len()).min(4096),
        )
    }
    pub fn flatten_error(&self) -> Option<&str> {
        self.terrain.area.error.as_deref()
    }
    pub fn reset_flatten(&mut self) {
        let a = &mut self.terrain.area;
        a.drag.clear();
        a.points.clear();
        a.applied = None;
        a.error = None;
        if self.tool == Tool::Flatten {
            self.geometry_dirty = true;
        }
    }
    pub fn set_flatten(&mut self, radius: u32, percent: u32) {
        let (radius, percent) = (radius.clamp(8, 4096), percent.clamp(1, 100));
        if self.terrain.area.radius == radius && self.terrain.area.percent == percent {
            return;
        }
        self.finish();
        self.reset_flatten();
        self.terrain.area.radius = radius;
        self.terrain.area.percent = percent;
    }
    pub fn switch_flatten(&mut self, next: Tool) {
        if self.tool != next && (self.tool == Tool::Flatten || next == Tool::Flatten) {
            self.reset_flatten();
            if next == Tool::Flatten {
                self.terrain.area.percent = 100
            }
            self.geometry_dirty = true
        }
    }
    pub(crate) fn flatten_line(&mut self, from: Vec2, to: Vec2) {
        let side = self.doc.size[0] as f32;
        if !matches!(&self.doc.content, Content::Height { .. })
            || !to.is_finite()
            || to.min_element() < 0.
            || to.max_element() >= side
        {
            return;
        }
        let axis = |v: f32| (v as f64 / side as f64 - 0.5) * self.doc.extent as f64;
        let a = &mut self.terrain.area;
        let len = a.drag.len();
        if len == 0
            && from != to
            && from.is_finite()
            && from.min_element() >= 0.
            && from.max_element() < side
        {
            a.append([axis(from.x), axis(from.y)])
        }
        a.append([axis(to.x), axis(to.y)]);
        self.geometry_dirty |= len != a.drag.len();
    }
    pub(crate) fn finish_flatten(&mut self) {
        if !self.flatten_pending() {
            return;
        }
        self.geometry_dirty = true;
        let mut area = std::mem::take(&mut self.terrain.area);
        if !area.merge() {
            self.terrain.area = area;
            return;
        }
        // Continuing an area replaces its preceding undo step. Restore that
        // step's source snapshot before computing the enlarged area's median.
        let continued = area.applied == Some(self.revision) && self.can_undo();
        if continued {
            self.history(false)
        }
        match self.apply_flatten(&area) {
            Ok(changed) => {
                area.error = None;
                area.applied = changed.then_some(self.serial + 1);
                if continued && !changed {
                    self.redo.clear()
                }
            }
            Err(e) => {
                if continued {
                    self.history(true)
                }
                area.error = Some(e);
                area.points.clear();
                area.applied = None;
            }
        }
        self.terrain.area = area;
    }
    fn apply_flatten(&mut self, area: &Area) -> Result<bool, String> {
        let [w, h] = self.doc.size;
        let Content::Height { data, .. } = &self.doc.content else {
            return Err("mapEditor.invalidDraft".into());
        };
        if w == 0 || w != h || data.len() != w as usize * h as usize {
            return Err("mapEditor.invalidDraft".into());
        }
        let patch = Patch::compute(
            data,
            w as usize,
            self.doc.extent as f64,
            self.doc.limit,
            area,
        )?;
        let r = patch.rect;
        let mut tiles = Vec::new();
        // Retain only tiles that really changed. This also keeps sparse
        // diagonal gestures inexpensive to undo on large grids.
        for ty in r.y / 32..(r.y + r.h).div_ceil(32) {
            for tx in r.x / 32..(r.x + r.w).div_ceil(32) {
                let x = r.x.max(tx * 32);
                let y = r.y.max(ty * 32);
                let n = ((r.x + r.w).min((tx + 1) * 32) - x) as usize;
                let end = (r.y + r.h).min((ty + 1) * 32);
                if (y..end).any(|j| {
                    let src = ((j - r.y) * r.w + x - r.x) as usize;
                    let dst = (j * w + x) as usize;
                    data[dst..dst + n] != patch.samples[src..src + n]
                }) {
                    tiles.push(Rect {
                        x,
                        y,
                        w: n as u32,
                        h: end - y,
                    })
                }
            }
        }
        if tiles.is_empty() {
            return Ok(false);
        }
        if tiles.len() * (32 * 32 * 2 + 48) > HISTORY_BYTES {
            return Err("mapEditor.areaTooLarge".into());
        }
        for tile in tiles {
            self.capture(tile, 2);
            let Content::Height { data, .. } = &mut self.doc.content else {
                unreachable!()
            };
            for j in tile.y..tile.y + tile.h {
                let src = ((j - r.y) * r.w + tile.x - r.x) as usize;
                let dst = (j * w + tile.x) as usize;
                let len = tile.w as usize;
                data[dst..dst + len].copy_from_slice(&patch.samples[src..src + len]);
            }
            self.invalidate(tile);
        }
        self.pending.painted = true;
        Ok(true)
    }
    pub fn flatten_vertices(&self) -> Vec<Vertex> {
        let Content::Height { data, .. } = &self.doc.content else {
            return Vec::new();
        };
        let area = &self.terrain.area;
        let mut out = Vec::with_capacity(area.drag.len() * 6);
        let n = self.doc.size[0] as usize;
        let extent = self.doc.extent;
        let r = (area.radius as f32 / extent * 0.14).max(0.002 / self.camera.zoom);
        for point in &area.drag {
            let q = Vec2::new(point[0] as f32, point[1] as f32) / extent;
            let index = |v: f32| (((v + 0.5) * n as f32) as usize).min(n - 1);
            let z = if self.camera.pitch == 0. {
                1.9
            } else {
                let height = data[index(q.y) * n + index(q.x)] as f32 / self.doc.scale
                    - 1024.
                    - self.doc.sea;
                height / extent + 0.001
            };
            let (x, y) = (Vec2::X * r, Vec2::Y * r);
            out.extend([q - x, q + y, q + x, q + x, q - y, q - x].map(|p| Vertex {
                pos: p.extend(z).into(),
                normal: [0., 0., 1.],
                color: [1., 0.68, 0.12],
            }))
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::{Area, Content, Editor, MapProject, Patch, Tool, Vec2};
    use crate::document::Document;
    use std::time::Instant;

    fn editor(n: usize) -> Editor {
        let samples = (0..n * n)
            .map(|i| (((i * 1583) % 1300) + 16000) as u16)
            .collect();
        let mut ed = Editor::new(Document::height("flat".into(), n as u32, samples));
        ed.doc.extent = n as f32 * 8.;
        ed.tool = Tool::Flatten;
        ed.dirty = None;
        ed
    }
    fn heights(ed: &Editor) -> &[u16] {
        let Content::Height { data, .. } = &ed.doc.content else {
            unreachable!()
        };
        data
    }
    fn reference(source: &[u16], n: usize, extent: f64, area: &Area) -> Vec<u16> {
        let mut samples = source.to_vec();
        MapProject::flatten_region(
            &mut samples,
            n,
            extent,
            area.radius as f64,
            &area.points,
            (area.percent as f64 / 100. * 512.).round(),
        )
        .unwrap();
        samples
    }
    #[test]
    fn crop_matches_original_full_grid_at_shores_edges_corners_and_overlaps() {
        let n = 129;
        let ed = editor(n);
        for (extent, points, radius, percent) in [
            (1032., vec![[-516., -516.], [-483.42, -504.]], 80, 100),
            (1032., vec![[456.25, -480.], [505., -500.75]], 96, 20),
            (1032., vec![[515.82, 515.91], [510., 497.]], 8, 1),
            (
                1032.,
                vec![[0., 0.], [100., 40.], [60., 60.], [160., 80.]],
                160,
                99,
            ),
            (1032., vec![[0., 0.], [0., 0.], [0., 0.]], 64, 100),
            (8192., vec![[65.75, 26.5], [15., 47.]], 128, 73),
        ] {
            let area = Area {
                radius,
                points,
                percent,
                ..Default::default()
            };
            let mut actual = heights(&ed).to_vec();
            let expected = reference(&actual, n, extent, &area);
            let patch = Patch::compute(&actual, n, extent, u16::MAX, &area).unwrap();
            let r = patch.rect;
            if extent == 1032. {
                assert!(r.w < n as u32)
            }
            for (j, row) in patch.samples.chunks_exact(r.w as usize).enumerate() {
                let start = (r.y as usize + j) * n + r.x as usize;
                actual[start..start + row.len()].copy_from_slice(row);
            }
            assert!(
                actual == expected,
                "whole-field mismatch at {extent}, {radius}, {percent}"
            );
        }
    }
    #[test]
    fn sampling_limits_and_spacing_match_the_map_viewer() {
        let mut area = Area {
            radius: 8,
            ..Default::default()
        };
        area.append([0., 0.]);
        area.append([3., 0.]);
        area.append([5., 0.]);
        assert_eq!(area.drag, vec![[0., 0.], [5., 0.]]);
        area.append([10000., 0.]);
        assert_eq!(area.drag.len(), 512);
        assert!(area.merge());
        assert!(
            area.points
                .windows(2)
                .all(|pair| super::distance(pair[0], pair[1]) >= 8.)
        );
        for i in 1..=9 {
            area.append([i as f64 * 20000., 0.]);
            area.append([i as f64 * 20000. + 10000., 0.]);
            area.merge();
        }
        assert_eq!(area.points.len(), 4096);
        assert_eq!(area.points.last(), Some(&[190000., 0.]));
    }
    #[test]
    fn extending_a_plateau_is_one_undo_step_and_explicit_reset_starts_another() {
        let mut ed = editor(256);
        let before = heights(&ed).to_vec();
        ed.set_flatten(72, 85);
        let a = Vec2::new(70.5, 90.125);
        let b = Vec2::new(91.875, 100.5);
        ed.line(a, a);
        ed.line(a, b);
        assert!(ed.flatten_pending() && ed.changed());
        assert!(ed.flatten_vertices().len() >= 12);
        assert!(ed.dirty.is_none());
        assert!(heights(&ed) == before);
        ed.finish();
        let first = heights(&ed).to_vec();
        assert!(before != first);
        assert!(ed.dirty.take().unwrap().w < 64);
        assert!(!ed.flatten_pending() && ed.flatten_vertices().is_empty());
        let c = Vec2::new(128.5, 116.5);
        ed.line(c, c);
        ed.finish();
        let union = reference(&before, 256, 2048., &ed.terrain.area);
        assert!(union != first && heights(&ed) == union);
        assert_eq!(ed.undo.len(), 1);
        ed.reset_flatten();
        ed.line(a, a);
        ed.finish();
        assert_eq!(ed.undo.len(), 2);
        ed.history(false);
        assert!(heights(&ed) == union);
        ed.history(false);
        assert!(heights(&ed) == before && !ed.can_undo() && !ed.changed());
        ed.history(true);
        assert!(heights(&ed) == union);
        assert_eq!(ed.flatten_controls().2, 0)
    }
    #[test]
    fn controls_save_and_tool_switch_close_the_active_area() {
        let mut ed = editor(256);
        ed.set_flatten(0, 130);
        assert_eq!(ed.flatten_controls(), (8, 100, 0));
        ed.set_flatten(128, 100);
        let p = Vec2::new(22.5, 41.5);
        ed.line(p, p);
        ed.mark_saved();
        assert_eq!(ed.flatten_controls().2, 0);
        assert!(!ed.changed());
        ed.line(p, p);
        ed.finish();
        ed.switch_flatten(Tool::Raise);
        assert_eq!(ed.flatten_controls().2, 0);
        let af = heights(&ed).to_vec();
        ed.line(Vec2::splat(-1.), Vec2::splat(-1.));
        ed.finish();
        assert!(heights(&ed) == af && !ed.flatten_pending());
    }

    #[test]
    #[ignore = "OPENSCP_NATIVE_PROJECT, read only source copied to project tmp"]
    fn existing_map_flatten_matches_compiler_and_roundtrips_without_losing_other_strokes() {
        use crate::document::{self, Loaded, Open};
        use serde_json::Value;
        use std::{
            fs,
            path::{Component, Path, PathBuf},
        };
        let source = PathBuf::from(std::env::var_os("OPENSCP_NATIVE_PROJECT").unwrap());
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp")
            .join(format!("flat-{}", uuid::Uuid::new_v4()));
        let read = |p: &Path| serde_json::from_slice::<Value>(&fs::read(p).unwrap()).unwrap();
        let copy = |relative: &str| {
            assert!(
                Path::new(relative)
                    .components()
                    .all(|c| matches!(c, Component::Normal(_)))
            );
            let dst = root.join(relative);
            fs::create_dir_all(dst.parent().unwrap()).unwrap();
            fs::copy(source.join(relative), &dst).unwrap();
            dst
        };
        let manifest = copy("package.json");
        let m = read(&manifest);
        for node in m["nodes"].as_array().unwrap() {
            copy(node["schema"].as_str().unwrap());
        }
        let draft = read(&copy(m["map_editor"]["schema"].as_str().unwrap()));
        if let Some(path) = draft["generation"]["asset"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            copy(path);
        }
        let Loaded::Doc(doc) = document::open(&root, Open::Auto).unwrap() else {
            panic!()
        };
        let mut ed = Editor::new(doc);
        let n = ed.doc.size[0] as usize;
        let mut expected = heights(&ed).to_vec();
        ed.tool = Tool::Flatten;
        ed.set_flatten(256, 100);
        ed.line(Vec2::splat(n as f32 * 0.35), Vec2::splat(n as f32 * 0.63));
        ed.finish();
        assert!(ed.changed());
        let a = &ed.terrain.area;
        MapProject::flatten_region(
            &mut expected,
            n,
            ed.doc.extent as f64,
            256.,
            &a.points,
            512.,
        )
        .unwrap();
        for v in &mut expected {
            *v = (*v).min(ed.doc.limit)
        }
        assert!(heights(&ed) == expected);
        ed.doc.save(None).unwrap();
        ed.mark_saved();
        assert!(MapProject::open(&root).unwrap().1 == expected);
        let saved = read(&manifest);
        let doc = read(&root.join(saved["map_editor"]["schema"].as_str().unwrap()));
        for field in ["routes", "cities", "strokes", "seaLevel"] {
            assert_eq!(doc[field], draft[field]);
        }
        assert_eq!(saved["map_identity"], m["map_identity"]);
        assert_eq!(saved["nodes"], m["nodes"]);
    }
    #[test]
    fn drag_and_release_latency_on_large_map() {
        let mut ed = editor(4096);
        let mut previous = Vec2::new(1800., 2200.);
        let mut times = Vec::new();
        for i in 0..240 {
            let point = previous + Vec2::new(2., 0.5);
            let start = Instant::now();
            ed.line(previous, point);
            std::hint::black_box(ed.flatten_vertices());
            times.push(start.elapsed());
            previous = point;
            assert!(ed.dirty.is_none(), "frame {i}");
        }
        let now = Instant::now();
        ed.finish();
        let elapsed = now.elapsed();
        times.sort_unstable();
        let rect = ed.dirty.take().unwrap();
        eprintln!(
            "4096² area, 240 events + markers p95 {:?}, release {:?}, patch {}²",
            times[228], elapsed, rect.w
        );
        assert!(rect.w < 600);
        assert_eq!(ed.undo.len(), 1);
        ed.history(false);
        assert!(!ed.changed());
    }
}

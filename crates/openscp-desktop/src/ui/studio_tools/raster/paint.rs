//! Raster document, independent of the general-purpose scene editor.
//! A gesture retains each touched tile once. Undo/redo exchanges tile bytes,
//! so even a long drag on a 4096² mask never clones the whole document per dab.
use super::sign::{self, Recipe};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
pub type Pt = [i32; 2];
pub const TILE: usize = 64;
pub const LOT_COLORS: [u32; 4] = [0x888888, 0xbea88c, 0x638e58, 0xbfc2c7];
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Layer {
    pub visible: bool,
    pub locked: bool,
}
impl Default for Layer {
    fn default() -> Self {
        Self {
            visible: true,
            locked: false,
        }
    }
}
impl Layer {
    pub fn editable(&self) -> bool {
        self.visible && !self.locked
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Pen {
    #[default]
    Brush,
    Eraser,
    Line,
    Curve,
    Rect,
    SolidRect,
    Circle,
    Disc,
    Polyline,
    Polygon,
    Fill,
    Picker,
    Parking,
    Pan,
}
impl Pen {
    pub fn path(self) -> bool {
        matches!(self, Self::Curve | Self::Polyline | Self::Polygon)
    }
}
#[derive(Clone, Copy)]
pub struct Brush {
    pub pen: Pen,
    pub slot: usize,
    pub width: i32,
    pub strength: u8,
    pub tolerance: i32,
    pub through: bool,
    pub length: i32,
    pub spacing: i32,
}
impl Default for Brush {
    fn default() -> Self {
        Self {
            pen: Pen::Brush,
            slot: 0,
            width: 4,
            tolerance: 0,
            through: false,
            length: 13,
            spacing: 6,
            strength: 255,
        }
    }
}
#[derive(Clone)]
pub struct Style {
    pub recipe: Option<Recipe>,
    pub colors: [u32; 4],
    pub layers: [Layer; 4],
    pub marquee: bool,
    pub speed: u8,
    pub vertical: bool,
    pub name: String,
    pub meta: Value,
}
impl Style {
    pub fn new(profile: usize) -> Self {
        Self {
            recipe: None,
            colors: match profile {
                1 => sign::SIGN_COLORS,
                2 => sign::GRAFFITI_COLORS,
                _ => LOT_COLORS,
            },
            layers: [Layer::default(); 4],
            marquee: false,
            speed: 10,
            vertical: false,
            name: "Raster".into(),
            meta: Value::Null,
        }
    }
}
struct Patch {
    tiles: BTreeMap<usize, Vec<u8>>,
    style: Option<Style>,
    key: u64,
}
impl Patch {
    fn new(key: u64) -> Self {
        Self {
            tiles: Default::default(),
            style: None,
            key,
        }
    }
    fn bytes(&self) -> usize {
        self.tiles.values().map(Vec::len).sum()
    }
}
pub struct Art {
    pub profile: usize,
    pub size: [u32; 2],
    pub pixels: Vec<u8>,
    pub style: Style,
    pub source_path: Option<String>,
    pub owner_path: Option<String>,
    pub invalid: BTreeSet<usize>,
    pub base: Option<Vec<u8>>,
    pub touched: Vec<u8>,
    pub base_visible: bool,
    pub base_locked: bool,
    visited: Vec<bool>,
    pub revision: u64,
    pub saved: u64,
    clock: u64,
    pending: Patch,
    undo: Vec<Patch>,
    redo: Vec<Patch>,
}
impl Art {
    pub fn new(profile: usize, size: [u32; 2], pixels: Vec<u8>) -> Self {
        let mut art = Self {
            profile,
            size,
            pixels,
            style: Style::new(profile),
            source_path: None,
            owner_path: None,
            base: None,
            touched: vec![],
            base_visible: true,
            base_locked: true,
            visited: Vec::new(),
            revision: 1,
            saved: 0,
            clock: 1,
            pending: Patch::new(1),
            undo: vec![],
            redo: vec![],
            invalid: Default::default(),
        };
        art.invalidate();
        art
    }
    pub fn sign(recipe: Recipe, profile: usize) -> Self {
        let mut art = Self::new(profile, recipe.size(), recipe.generate());
        art.style.name = if recipe.sub.is_empty() {
            format!("#{}", recipe.seed)
        } else {
            recipe.title()
        };
        art.style.colors = recipe.colors();
        art.style.recipe = Some(recipe);
        art
    }
    pub fn revise(&mut self, recipe: Recipe) {
        if self.style.layers.iter().any(|s| s.locked) || self.size != recipe.size() {
            return;
        }
        let Some(previous) = self.style.recipe.as_ref() else {
            return;
        };
        let old = previous.generate();
        let next = recipe.generate();
        let palette_changed = previous.palette != recipe.palette;
        self.remember_style();
        for (i, (old, new)) in old.chunks_exact(4).zip(next.chunks_exact(4)).enumerate() {
            if old != new && self.pixels[4 * i..4 * i + 4] == *old {
                self.touch(i);
                self.pixels[4 * i..4 * i + 4].copy_from_slice(new)
            }
        }
        if !recipe.sub.is_empty() {
            self.style.name = recipe.title();
        }
        if palette_changed {
            self.style.colors = recipe.colors()
        }
        self.style.recipe = Some(recipe);
        self.finish()
    }
    pub fn dirty(&self) -> bool {
        self.saved != self.revision || !self.pending.tiles.is_empty()
    }
    pub fn history(&self, redo: bool) -> bool {
        if redo {
            !self.redo.is_empty()
        } else {
            !self.undo.is_empty()
        }
    }
    pub(super) fn replace_pixels(&mut self, pixels: &[u8]) {
        assert_eq!(pixels.len(), self.pixels.len());
        let w = self.size[0] as usize;
        for tile in 0..self.tile_count() {
            let [x, y, _, _] = self.tile(tile);
            self.touch(y * w + x);
        }
        self.pixels.copy_from_slice(pixels);
        if self.base.is_some() {
            self.touched.fill(1)
        }
    }
    pub(super) fn remember_style(&mut self) {
        if self.pending.style.is_none() {
            self.pending.style = Some(self.style.clone())
        }
        self.invalidate()
    }
    pub fn change(&mut self, edit: impl FnOnce(&mut Style)) {
        self.remember_style();
        edit(&mut self.style);
        self.finish()
    }
    fn cols(&self) -> usize {
        (self.size[0] as usize).div_ceil(TILE)
    }
    pub fn tile_count(&self) -> usize {
        self.cols() * (self.size[1] as usize).div_ceil(TILE)
    }
    pub fn tile(&self, id: usize) -> [usize; 4] {
        let x = id % self.cols() * TILE;
        let y = id / self.cols() * TILE;
        [
            x,
            y,
            TILE.min(self.size[0] as usize - x),
            TILE.min(self.size[1] as usize - y),
        ]
    }
    pub fn invalidate(&mut self) {
        self.invalid = (0..self.tile_count()).collect()
    }
    fn touch(&mut self, index: usize) {
        let w = self.size[0] as usize;
        let id = index / w / TILE * self.cols() + index % w / TILE;
        if !self.invalid.contains(&id) {
            self.invalid.insert(id);
        }
        if self.pending.tiles.contains_key(&id) {
            return;
        }
        let [x, y, tw, th] = self.tile(id);
        let mut before = Vec::with_capacity(tw * th * 4);
        for j in y..y + th {
            let off = (j * w + x) * 4;
            before.extend_from_slice(&self.pixels[off..off + 4 * tw])
        }
        if let Some(base) = &self.base {
            for row in y..y + th {
                let off = row * w + x;
                before.extend_from_slice(&base[off * 4..(off + tw) * 4]);
                before.extend_from_slice(&self.touched[off..off + tw]);
            }
        }
        self.pending.tiles.insert(id, before);
    }
    pub fn finish(&mut self) {
        self.visited.clear();
        if self.pending.tiles.is_empty() && self.pending.style.is_none() {
            return;
        }
        self.clock += 1;
        self.revision = self.clock;
        self.undo.push(std::mem::replace(
            &mut self.pending,
            Patch::new(self.revision),
        ));
        self.redo.clear();
        let mut bytes = self.undo.iter().map(Patch::bytes).sum::<usize>();
        while self.undo.len() > 1 && (self.undo.len() > 128 || bytes > 96 * 1024 * 1024) {
            bytes -= self.undo.remove(0).bytes()
        }
    }
    fn swap(&mut self, mut change: Patch) -> Patch {
        std::mem::swap(&mut change.key, &mut self.revision);
        if let Some(style) = &mut change.style {
            std::mem::swap(&mut self.style, style);
            self.invalidate()
        }
        let w = self.size[0] as usize;
        for (&id, bytes) in &mut change.tiles {
            self.invalid.insert(id);
            let [x, y, tw, th] = self.tile(id);
            for j in 0..th {
                let start = ((y + j) * w + x) * 4;
                self.pixels[start..start + 4 * tw]
                    .swap_with_slice(&mut bytes[j * 4 * tw..(j + 1) * 4 * tw]);
                if let Some(base) = &mut self.base {
                    let offset = 4 * tw * th + 5 * tw * j;
                    base[start..start + 4 * tw]
                        .swap_with_slice(&mut bytes[offset..offset + 4 * tw]);
                    self.touched[start / 4..start / 4 + tw]
                        .swap_with_slice(&mut bytes[offset + 4 * tw..offset + 5 * tw]);
                }
            }
        }
        self.pending.key = self.revision;
        change
    }
    pub fn reset_preview(&mut self) {
        self.visited.clear();
        let pending = std::mem::replace(&mut self.pending, Patch::new(self.revision));
        self.swap(pending);
    }
    pub fn undo(&mut self, redo: bool) {
        self.finish();
        let Some(patch) = (if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        }) else {
            return;
        };
        let patch = self.swap(patch);
        if redo {
            self.undo.push(patch)
        } else {
            self.redo.push(patch)
        }
    }
    fn index(&self, [x, y]: Pt) -> Option<usize> {
        if x < 0 || y < 0 || x >= self.size[0] as i32 || y >= self.size[1] as i32 {
            None
        } else {
            Some(y as usize * self.size[0] as usize + x as usize)
        }
    }
    pub fn sample(&self, idx: usize) -> [u8; 4] {
        let mut rgba: [u8; 4] = self.pixels[idx * 4..idx * 4 + 4].try_into().unwrap();
        if self.base_visible
            && let Some(base) = &self.base
            && self.touched[idx] == 0
        {
            rgba.copy_from_slice(&base[idx * 4..idx * 4 + 4]);
        }
        for (n, c) in rgba.iter_mut().enumerate() {
            if !self.style.layers[n].visible {
                *c = 0
            }
        }
        rgba
    }
    pub fn export(&self) -> Vec<u8> {
        (0..self.pixels.len() / 4)
            .flat_map(|i| self.sample(i))
            .collect()
    }
    pub fn pick(&self, at: Pt) -> Option<usize> {
        self.index(at).and_then(|i| winner(self.sample(i)))
    }
    pub fn clear(&mut self) {
        for i in 0..self.pixels.len() / 4 {
            if self.pixels[4 * i..4 * i + 4] != [0; 4] || self.touched.get(i) == Some(&1) {
                self.touch(i);
                self.pixels[4 * i..4 * i + 4].fill(0);
                if self.base.is_some() {
                    self.touched[i] = 0
                }
            }
        }
        self.finish()
    }
    pub fn paint(&mut self, pos: Pt, b: Brush) {
        let Some(i) = self.index(pos) else { return };
        let active = b.slot;
        let layers = self.style.layers;
        if !layers[active].editable() {
            return;
        }
        let orig: [u8; 4] = self.pixels[4 * i..4 * i + 4].try_into().unwrap();
        let orig = if self.base.is_some() {
            self.sample(i)
        } else {
            orig
        };
        let mut pixel = orig;
        if b.pen == Pen::Eraser {
            if self.profile == 0 {
                pixel = [0; 4]
            } else {
                pixel[active] = 0
            }
        } else {
            if (0..active).any(|n| layers[n].locked && layers[n].visible && orig[n] >= 128) {
                return;
            }
            for (n, v) in pixel.iter_mut().enumerate() {
                if layers[n].editable() {
                    *v = if n == active {
                        if self.profile == 2 {
                            b.strength.max(128)
                        } else {
                            255
                        }
                    } else {
                        0
                    }
                }
            }
        }
        if pixel == orig {
            return;
        }
        self.touch(i);
        if let Some(base) = &mut self.base {
            if self.base_locked {
                self.touched[i] = 1
            } else {
                base[i * 4..i * 4 + 4].copy_from_slice(&pixel);
                self.touched[i] = 0;
                self.pixels[i * 4..i * 4 + 4].fill(0);
                return;
            }
        }
        self.pixels[4 * i..4 * i + 4].copy_from_slice(&pixel);
    }
    fn stamp(&mut self, [x, y]: Pt, b: Brush) {
        let n = b.width;
        let r = n / 2;
        for j in -r..n - r {
            for i in -r..n - r {
                if n <= 2 || 16 * (i * i + j * j) <= (2 * n - 1).pow(2) {
                    self.paint([x + i, y + j], b)
                }
            }
        }
    }
    pub fn line(&mut self, [mut x, mut y]: Pt, [tx, ty]: Pt, b: Brush) {
        let (dx, dy) = ((tx - x).abs(), -(ty - y).abs());
        let (sx, sy) = ((tx - x).signum(), (ty - y).signum());
        let mut err = dx + dy;
        loop {
            self.stamp([x, y], b);
            if x == tx && y == ty {
                break;
            }
            let e = 2 * err;
            if e >= dy {
                err += dy;
                x += sx
            }
            if e <= dx {
                err += dx;
                y += sy
            }
        }
    }
    // decalLayers.ts createDecalFillGesture: compare only the top visible
    // channel. One visited map covers the entire drag, including gaps between events.
    fn boundary(&self, index: usize, b: Brush) -> [u8; 4] {
        let mut sample = self.sample(index);
        if self.profile == 0 {
            return sample;
        }
        if b.through {
            for (n, c) in sample.iter_mut().enumerate() {
                if self.style.layers[n].locked {
                    *c = 0
                }
            }
        }
        let mut result = [0; 4];
        if let Some(n) = winner(sample) {
            result[n] = sample[n]
        }
        result
    }
    pub fn fill(&mut self, start: Pt, b: Brush) {
        let Some(i) = self.index(start) else { return };
        self.visited.resize(self.pixels.len() / 4, false);
        if self.visited[i] {
            return;
        }
        let seed = self.boundary(i, b);
        let layer = winner(seed);
        if !b.through && layer.is_some_and(|n| self.style.layers[n].locked) {
            return;
        }
        let matches = |art: &Self, idx: usize| {
            if art.visited[idx] {
                return false;
            }
            let px = art.boundary(idx, b);
            if art.profile != 0 && winner(px) != layer {
                return false;
            }
            px.into_iter()
                .zip(seed)
                .map(|(a, b)| (a as i32 - b as i32).pow(2))
                .sum::<i32>()
                <= b.tolerance.pow(2)
        };
        let mut stack = vec![start];
        let width = self.size[0] as usize;
        while let Some([x, y]) = stack.pop() {
            let row = y as usize * width;
            if !matches(self, row + x as usize) {
                continue;
            }
            let mut left = x as usize;
            while left > 0 && matches(self, row + left - 1) {
                left -= 1
            }
            let mut run = [false; 2];
            for col in left..width {
                let index = row + col;
                if !matches(self, index) {
                    break;
                }
                self.visited[index] = true;
                self.paint([col as i32, y], b);
                for (n, adj) in [y - 1, y + 1].into_iter().enumerate() {
                    let good = (0..self.size[1] as i32).contains(&adj)
                        && matches(self, adj as usize * width + col);
                    if good && !run[n] {
                        stack.push([col as i32, adj])
                    }
                    run[n] = good
                }
            }
        }
    }
    pub fn fill_path(&mut self, from: Pt, to: Pt, b: Brush) {
        let n = (to[0] - from[0]).abs().max((to[1] - from[1]).abs()).max(1);
        for i in 1..=n {
            let point = std::array::from_fn(|k| {
                (from[k] as f64 + (to[k] - from[k]) as f64 * i as f64 / n as f64 + 0.5).floor()
                    as i32
            });
            self.fill(point, b)
        }
    }
    pub fn shape(&mut self, path: &[Pt], b: Brush) {
        let (Some(&a), Some(&z)) = (path.first(), path.last()) else {
            return;
        };
        let (x0, x1) = (a[0].min(z[0]), a[0].max(z[0]));
        let (y0, y1) = (a[1].min(z[1]), a[1].max(z[1]));
        match b.pen {
            Pen::Rect => {
                for pair in [[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]].windows(2) {
                    self.line(pair[0], pair[1], b)
                }
            }
            Pen::SolidRect => {
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        self.paint([x, y], b)
                    }
                }
            }
            Pen::Circle | Pen::Disc => {
                let r = (((x1 - x0).pow(2) + (y1 - y0).pow(2)) as f64)
                    .sqrt()
                    .round() as i32;
                let inner = if b.pen == Pen::Circle {
                    (r - b.width).max(1)
                } else {
                    0
                };
                for y in (a[1] - r).max(0)..=(a[1] + r).min(self.size[1] as i32 - 1) {
                    let d = (y - a[1]).pow(2);
                    let span = (((r * r - d) as f64).sqrt()) as i32;
                    for x in -span..=span {
                        if x * x + d >= inner * inner {
                            self.paint([a[0] + x, y], b)
                        }
                    }
                }
            }
            Pen::Curve if path.len() >= 3 => {
                let control = path[2];
                let end = path[1];
                let mut from = a;
                let n = (0..2)
                    .map(|i| (a[i] - control[i]).abs() + (control[i] - end[i]).abs())
                    .sum::<i32>()
                    .max(1);
                for i in 1..=n {
                    let t = i as f64 / n as f64;
                    let to = std::array::from_fn(|k| {
                        ((1. - t).powi(2) * a[k] as f64
                            + 2. * (1. - t) * t * control[k] as f64
                            + t * t * end[k] as f64)
                            .round() as i32
                    });
                    if to != from {
                        self.line(from, to, b);
                        from = to
                    }
                }
            }
            Pen::Polygon if path.len() >= 3 => {
                let low = path.iter().map(|p| p[1]).min().unwrap();
                let high = path.iter().map(|p| p[1]).max().unwrap();
                for y in low..=high {
                    let mut intersections = vec![];
                    for (i, p) in path.iter().enumerate() {
                        let q = path[(i + 1) % path.len()];
                        if (p[1] > y) != (q[1] > y) {
                            intersections.push(p[0] + (y - p[1]) * (q[0] - p[0]) / (q[1] - p[1]))
                        }
                    }
                    intersections.sort_unstable();
                    for pair in intersections.chunks_exact(2) {
                        for x in pair[0]..=pair[1] {
                            self.paint([x, y], b)
                        }
                    }
                }
                for i in 0..path.len() {
                    self.line(path[i], path[(i + 1) % path.len()], b)
                }
            }
            Pen::Parking => {
                // tools.ts strokeParkingRow, north-up Lot has mirrored Y.
                let dx = (z[0] - a[0]) as f64;
                let dy = (z[1] - a[1]) as f64;
                let span = dx.hypot(dy);
                if span < 1. {
                    return;
                }
                let (u, v) = (dx / span, dy / span);
                let length = (b.length - 1) as f64;
                let round = |v: f64| (v + 0.5).floor() as i32;
                for t in (0..=span as i32).step_by(b.spacing as usize) {
                    let x = a[0] as f64 + u * t as f64;
                    let y = a[1] as f64 + v * t as f64;
                    self.line(
                        [round(x), round(y)],
                        [round(x + v * length), round(y - u * length)],
                        b,
                    )
                }
            }
            _ => {
                for pair in path.windows(2) {
                    self.line(pair[0], pair[1], b)
                }
            }
        }
    }
}
pub fn winner(pixel: [u8; 4]) -> Option<usize> {
    (0..4).rev().find(|&n| pixel[n] >= 128)
}

#[cfg(test)]
mod tests {
    use super::{Art, Brush, Layer, Pen, Recipe};
    #[test]
    fn raster_locked_lot_base_survives_erasure_visibility_and_history() {
        let mut a = Art::new(0, [65, 2], vec![0; 65 * 2 * 4]);
        a.base = Some([255, 0, 0, 0].repeat(130));
        a.touched = vec![0; 130];
        let brush = Brush {
            pen: Pen::Eraser,
            width: 1,
            ..Brush::default()
        };
        a.paint([64, 1], brush);
        a.finish();
        assert_eq!(a.sample(129), [0; 4]);
        a.undo(false);
        assert_eq!(a.sample(129), [255, 0, 0, 0]);
        a.undo(true);
        a.clear();
        assert_eq!(a.sample(129), [255, 0, 0, 0]);
        a.base_visible = false;
        assert_eq!(a.sample(129), [0; 4]);
        a.base_visible = true;
        a.base_locked = false;
        a.paint([64, 1], brush);
        a.finish();
        a.clear();
        assert_eq!(a.sample(129), [0; 4]);
        a.undo(false);
        assert_eq!(a.sample(129), [255, 0, 0, 0]);
    }
    #[test]
    fn raster_stroke_tile_undo_hidden_lock_fill() {
        let mut d = Art::new(1, [128, 65], vec![0; 128 * 65 * 4]);
        let b = Brush {
            width: 1,
            ..Brush::default()
        };
        d.line([0, 64], [127, 64], b);
        d.finish();
        assert_eq!(d.undo.len(), 1);
        let after = d.pixels.clone();
        d.undo(false);
        assert!(d.pixels.iter().all(|&c| c == 0));
        d.undo(true);
        assert_eq!(d.pixels, after);
        d.style.layers[0].locked = true;
        d.line([4, 64], [4, 64], Brush { slot: 2, ..b });
        assert_eq!(d.pixels, after);
        d.style.layers[0] = Layer {
            visible: false,
            locked: false,
        };
        d.fill([5, 5], Brush { slot: 2, ..b });
        d.finish();
        assert_eq!(d.sample(128 * 64), [0, 0, 255, 0]);
        assert_eq!(d.pixels[4 * 128 * 64], 255);
        d.line(
            [0, 64],
            [0, 64],
            Brush {
                slot: 2,
                pen: Pen::Eraser,
                ..b
            },
        );
        assert_eq!(d.sample(128 * 64), [0; 4]);
        d.style.layers[0].visible = true;
        assert_eq!(d.sample(128 * 64), [255, 0, 0, 0]);
    }
    #[test]
    fn raster_reletter_preserves_brush_and_erasure() {
        let recipe = Recipe::parse(0, "ORBIT HOTEL", 2076, 0).unwrap();
        let mut d = Art::sign(recipe.clone(), 1);
        let first = d.pixels.chunks_exact(4).position(|v| v != [0; 4]).unwrap();
        d.pixels[first * 4..first * 4 + 4].fill(0);
        d.pixels[0] = 255;
        let old = d.pixels.clone();
        d.revise(Recipe::parse(0, "CITY 42", 2076, 0).unwrap());
        assert_eq!(&d.pixels[first * 4..first * 4 + 4], &[0; 4]);
        assert_eq!(d.pixels[0], 255);
        d.undo(false);
        assert_eq!(d.pixels, old);
        assert_eq!(d.style.recipe, Some(recipe));
        d.undo(true);
        assert_eq!(d.style.name, "CITY 42");
    }
}

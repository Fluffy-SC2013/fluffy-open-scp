//! Same 512² south-first resource grid and round_stamp as mod_flow_map_editor::preview.
//! Resolve immutable generator maps once, then upload only modified north-up tiles.
use super::*;
use image::{Frame, Rgba, RgbaImage};
use sc_properties::region_state::edit::round_stamp;

pub(super) const N: usize = 512;
pub(super) const TILES: usize = 8;
const SIDE: usize = N / TILES;
const PIXELS: usize = N * N;
type Resources = [u16; 9];
const COLORS: [[u8; 3]; 9] = [
    [46, 158, 74],
    [47, 134, 235],
    [65, 65, 75],
    [240, 180, 41],
    [103, 73, 173],
    [176, 109, 52],
    [155, 203, 41],
    [192, 76, 69],
    [137, 197, 248],
];
fn slot(i: usize) -> Option<usize> {
    match i {
        0..=7 => Some(i),
        9 => Some(8),
        _ => None,
    }
}

pub(super) struct Raster {
    terrain: Vec<u8>,
    underwater: Vec<bool>,
    base: Vec<Resources>,
    values: Vec<Resources>,
    pub(super) images: Vec<Arc<RenderImage>>,
    dirty: u64,
    view: Option<(bool, bool, Option<usize>)>,
    applied: usize,
}
impl Raster {
    pub(super) fn empty() -> Self {
        Self {
            terrain: vec![56; PIXELS],
            underwater: vec![false; PIXELS],
            base: vec![[0; 9]; PIXELS],
            values: vec![[0; 9]; PIXELS],
            dirty: u64::MAX,
            view: None,
            applied: 0,
            images: Vec::with_capacity(64),
        }
    }
    pub(super) fn from_preview(data: &Value, gray: &RgbaImage) -> Result<Self, CommandError> {
        use base64::Engine;
        let mut out = Self::empty();
        let png = base64::engine::general_purpose::STANDARD
            .decode(data["heightPngBase64"].as_str().unwrap_or_default())
            .map_err(support::invalid)?;
        let heights = image::load_from_memory(&png)
            .map_err(support::invalid)?
            .into_rgba8();
        if heights.dimensions() != (N as u32, N as u32) || gray.dimensions() != heights.dimensions()
        {
            return Err(support::invalid("map.terrain.invalidGrid"));
        }
        let scale = data["heightDiv"].as_f64().unwrap_or(32.);
        let level = (data["waterZ"].as_f64().unwrap_or(-870.)
            - data["heightBias"].as_f64().unwrap_or(-1024.))
            * scale;
        for (i, p) in heights.pixels().enumerate() {
            out.underwater[i] = f64::from(u16::from_be_bytes([p[0], p[1]])) < level;
            out.terrain[i] = gray.get_pixel((i % N) as u32, (N - 1 - i / N) as u32)[0];
        }
        for m in data["staticLayers"]["sources"][0]["maps"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let Some(k) = paint::kinds()
                .position(|(_, _, _, id)| m["id"] == id)
                .and_then(slot)
            else {
                continue;
            };
            if let Some(values) = m["values"].as_array().filter(|v| v.len() == PIXELS) {
                for (cell, v) in out.base.iter_mut().zip(values) {
                    cell[k] = v.as_i64().unwrap_or_default().clamp(0, 65535) as u16;
                }
            }
        }
        out.values.clone_from(&out.base);
        Ok(out)
    }
    pub(super) fn sync(&mut self, d: &Value) {
        let strokes = d["strokes"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if strokes.len() < self.applied {
            self.values.clone_from(&self.base);
            self.applied = 0;
            self.dirty = u64::MAX;
        }
        let half = d["sideMeters"].as_f64().unwrap_or(8192.) * 0.5;
        for s in &strokes[self.applied..] {
            let erase = s["kind"] == "erase";
            let layer = paint::kinds()
                .position(|(kind, _, _, _)| s["kind"] == kind)
                .and_then(slot);
            if !erase && layer.is_none() {
                continue;
            }
            let n = |k: &str| s[k].as_f64().unwrap_or_default();
            if let Ok(edits) = round_stamp(
                N,
                [-half, -half, half, half],
                [n("x"), n("y")],
                n("radius"),
                n("strength") as i32,
            ) {
                for cell in edits {
                    let p = &mut self.values[cell.y * N + cell.x];
                    if let Some(k) = layer {
                        p[k] = cell.value.clamp(0, 65535) as u16;
                    } else {
                        *p = [0; 9];
                    }
                    self.dirty |= 1 << ((N - 1 - cell.y) / SIDE * TILES + cell.x / SIDE);
                }
            }
        }
        self.applied = strokes.len();
    }
    fn pixel(&self, x: usize, y: usize, view: (bool, bool, Option<usize>)) -> Rgba<u8> {
        let i = (N - 1 - y) * N + x;
        let (water, trees, overlay) = view;
        let wet = water && self.underwater[i];
        let mut color = if wet {
            [40, 100, 150]
        } else {
            [self.terrain[i]; 3]
        };
        let mut tint = |k: usize, v: u16| {
            let t = v as u32;
            for (c, target) in color.iter_mut().zip(COLORS[k]) {
                *c = ((*c as u32 * (65535 - t) + target as u32 * t) / 65535) as u8;
            }
        };
        if trees && !wet && overlay != Some(0) {
            tint(0, self.values[i][0]);
        }
        if let Some(k) = overlay {
            let v = self.values[i][k];
            if v > 0 {
                tint(k, 16384 + v / 2 + v / 4);
            }
        }
        Rgba([color[2], color[1], color[0], 255])
    }
    pub(super) fn draw(
        &mut self,
        visible: [bool; 4],
        brush: Option<usize>,
        cx: &mut Context<Studio>,
    ) {
        let view = (visible[1], visible[2], brush.and_then(slot));
        if self.view != Some(view) {
            self.view = Some(view);
            self.dirty = u64::MAX;
        }
        let mut retired = vec![];
        while self.dirty != 0 {
            let i = self.dirty.trailing_zeros() as usize;
            self.dirty &= self.dirty - 1;
            let (x, y) = (i % TILES * SIDE, i / TILES * SIDE);
            let tile = RgbaImage::from_fn(SIDE as u32, SIDE as u32, |dx, dy| {
                self.pixel(x + dx as usize, y + dy as usize, view)
            });
            let image = Arc::new(RenderImage::new(vec![Frame::new(tile)]));
            if i >= self.images.len() {
                self.images.push(image);
            } else {
                retired.push(std::mem::replace(&mut self.images[i], image));
            }
        }
        release(retired, cx)
    }
    pub(super) fn release(&mut self, cx: &mut Context<Studio>) {
        release(std::mem::take(&mut self.images), cx)
    }
    #[cfg(test)]
    pub(super) fn sample(&self, x: usize, y: usize) -> [u16; 9] {
        self.values[y * N + x]
    }
}
fn release(images: Vec<Arc<RenderImage>>, cx: &mut Context<Studio>) {
    if !images.is_empty() {
        cx.defer(move |cx| {
            for img in images {
                crate::ui::frame_retirement::retire(cx, img);
            }
        })
    }
}

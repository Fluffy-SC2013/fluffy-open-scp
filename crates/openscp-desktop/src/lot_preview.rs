//! Keep one decoded sheet for the window. A change to any byte of the
//! shared RW4 invalidates the cache, including in-place package replacement.
use image::RgbaImage;
use std::sync::{Arc, Mutex};

#[derive(Default, Clone)]
pub struct SheetCache(Arc<Mutex<Option<Sheet>>>);
struct Sheet {
    bytes: Vec<u8>,
    pixels: Arc<Atlas>,
}
pub struct Atlas {
    pixels: RgbaImage,
    pub tiles: [Option<Arc<gpui::Image>>; 16],
}
impl std::ops::Deref for Atlas {
    type Target = RgbaImage;
    fn deref(&self) -> &RgbaImage {
        &self.pixels
    }
}
impl Atlas {
    pub fn new(pixels: RgbaImage) -> Self {
        // Generate the palette only on an atlas miss, off the UI thread.
        let (w, h) = (pixels.width() / 4, pixels.height() / 4);
        let tiles = std::array::from_fn(|i| {
            let view = image::imageops::crop_imm(&pixels, i as u32 % 4 * w, i as u32 / 4 * h, w, h);
            let mut tile = image::imageops::thumbnail(&*view, 40, 40);
            for p in tile.pixels_mut() {
                p[3] = 255;
            }
            let mut bytes = std::io::Cursor::new(Vec::new());
            tile.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
            Some(Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                bytes.into_inner(),
            )))
        });
        Self { pixels, tiles }
    }
}
impl SheetCache {
    pub fn decode(&self, bytes: Vec<u8>) -> Option<Arc<Atlas>> {
        let mut last = self.0.lock().ok()?;
        if let Some(sheet) = &*last
            && sheet.bytes == bytes
        {
            return Some(Arc::clone(&sheet.pixels));
        }
        let file = rw4::Rw4File::parse(&bytes).ok()?;
        let section = file
            .sections_of_type(rw4::SectionType::TEXTURE)
            .next()?
            .number;
        let t = file.decode_texture(&bytes, section).ok()?;
        let (w, h) = (u32::from(t.width), u32::from(t.height));
        if w < 4 || h < 4 || w.max(h) > 8192 {
            return None;
        }
        let pixels = Arc::new(Atlas::new(RgbaImage::from_raw(
            w,
            h,
            t.decode_top_mip_rgba().ok()?,
        )?));
        *last = Some(Sheet {
            bytes,
            pixels: Arc::clone(&pixels),
        });
        Some(pixels)
    }
}

// Mirrors useLotGround.ts (8 m default), relief.ts and paintPreview.ts.
// The editable mask is bottom-up, Atlas PNG rows are top-down.
pub fn material_params(meta: &serde_json::Value, size: [u32; 2], out: &mut [f32]) {
    let value = |v: &serde_json::Value, fallback: f32| {
        v.as_f64()
            .filter(|f| f.is_finite())
            .map(|f| f as f32)
            .unwrap_or(fallback)
    };
    for j in 0..2 {
        let period = value(&meta["tilePeriod"][j], 8.);
        let mpp = value(
            &meta["metersPerPixel"],
            value(&meta["size"][j], 32.) / size[j] as f32,
        );
        out[j] = if period > 0. && mpp > 0. {
            mpp / period
        } else {
            0.125
        };
    }
    out[2] = value(&meta["baseTile"], 8.).clamp(0., 15.);
    for i in 0..4 {
        let border = &meta["borderColors"][i];
        let at = 4 + i * 4;
        for k in 0..3 {
            out[at + k] = value(&border[k], 156.) / 255.;
        }
        out[at + 3] = value(&meta["borderWidths"][i], 0.).clamp(0., 0.5);
        let at = 20 + i * 4;
        out[at] = value(&meta["colors"][i][3], 0.).clamp(0., 15.);
        out[at + 1] = if meta["outlineSlots"][i] == true {
            1.
        } else {
            0.
        };
        out[at + 2] = value(&meta["colorHeights"][i], 0.);
        out[at + 3] = value(&meta["borderHeights"][i], 0.);
        if out[at + 2] != 0. || out[at + 3] != 0. {
            out[3] = 1.
        }
    }
}

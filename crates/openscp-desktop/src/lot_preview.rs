//! Cache the paint sheet and the paired scene atlases independently. A change to any byte of the
//! shared RW4 invalidates the cache, including in-place package replacement.
use image::RgbaImage;
use std::sync::{Arc, Mutex};

#[derive(Default, Clone)]
pub struct SheetCache {
    paint: Arc<Mutex<Option<Sheet>>>,
    scene: Arc<Mutex<Option<SceneSheet>>>,
}
struct SceneSheet {
    surface: Option<Vec<u8>>,
    normal: Option<Vec<u8>>,
    pixels: Arc<Atlas>,
}
struct Sheet {
    bytes: Vec<u8>,
    pixels: Arc<Atlas>,
}
pub struct Atlas {
    pixels: RgbaImage,
    pub(crate) surface_size: [u32; 2],
    pub(crate) normal_width: u32,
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
        Self {
            surface_size: [pixels.width(), pixels.height()],
            normal_width: 0,
            pixels,
            tiles,
        }
    }
}
pub(crate) fn png_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let (w, h) =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png)
            .into_dimensions()
            .ok()?;
    (w > 0 && h > 0 && w.max(h) <= 8192).then_some([w, h])
}
fn decode_pixels(bytes: &[u8]) -> Option<RgbaImage> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let [w, h] = png_size(bytes)?;
        if w < 4 || h < 4 {
            return None;
        }
        return Some(
            image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
                .ok()?
                .into_rgba8(),
        );
    }
    let file = rw4::Rw4File::parse(bytes).ok()?;
    let section = file
        .sections_of_type(rw4::SectionType::TEXTURE)
        .next()?
        .number;
    let t = file.decode_texture(bytes, section).ok()?;
    let (w, h) = (u32::from(t.width), u32::from(t.height));
    if w < 4 || h < 4 || w.max(h) > 8192 {
        return None;
    }
    RgbaImage::from_raw(w, h, t.decode_top_mip_rgba().ok()?)
}

impl Atlas {
    /// Scene textures share the pre-existing secondary GPU binding. The
    /// diffuse atlas occupies the upper rows and tangent normals the lower
    /// rows. Each retains its native resolution and never samples its neighbour.
    pub(crate) fn scene(surface: Option<RgbaImage>, normal: Option<RgbaImage>) -> Option<Self> {
        let mut surface = surface;
        let mut normal = normal;
        let [sw, sh] = surface
            .as_ref()
            .map(|p| [p.width(), p.height()])
            .unwrap_or_default();
        let [nw, nh] = normal
            .as_ref()
            .map(|p| [p.width(), p.height()])
            .unwrap_or_default();
        let width = sw.max(nw);
        if width == 0 {
            return None;
        }
        // Leave the artist's master sheets intact, stack their wrapped
        // per-cell mip levels in the spare right column. Storage is shared
        // across all camera distances, white mode and scene instances.
        if sh + nh > 8192 {
            normal = None;
        }
        let height = sh + normal.as_ref().map_or(0, RgbaImage::height);
        let with_mips = width + width / 2 <= 8192 && width >= 8;
        let mut pixels = RgbaImage::new(if with_mips { width + width / 2 } else { width }, height);
        for (sheet, y) in [(surface.take(), 0), (normal.take(), sh)] {
            if let Some(sheet) = sheet {
                image::imageops::replace(&mut pixels, &sheet, 0, i64::from(y));
                if with_mips && sheet.width().is_power_of_two() && sheet.height().is_power_of_two()
                {
                    pack_mips(&mut pixels, width, y, sheet.width(), sheet.height());
                }
            }
        }
        Some(Self {
            surface_size: [sw, sh],
            normal_width: if pixels.height() > sh { nw } else { 0 },
            pixels,
            tiles: Default::default(),
        })
    }
}
// Each 2x2 footprint lies entirely inside a single pattern. Stop at 4x4,
// where each of the sixteen cells has reached its own one-pixel average.
fn pack_mips(image: &mut RgbaImage, right: u32, top: u32, mut w: u32, mut h: u32) {
    let stride = image.width() as usize * 4;
    let bytes: &mut [u8] = image.as_mut();
    let mut src = top as usize * stride;
    let mut dst = src + right as usize * 4;
    while w >= 8 && h >= 8 {
        w /= 2;
        h /= 2;
        for row in 0..h as usize {
            let a = src + 2 * row * stride;
            let b = dst + row * stride;
            for x in 0..w as usize {
                let p = a + x * 8;
                for k in 0..4 {
                    let sum = bytes[p + k] as u16
                        + bytes[p + 4 + k] as u16
                        + bytes[p + stride + k] as u16
                        + bytes[p + stride + 4 + k] as u16;
                    bytes[b + 4 * x + k] = ((sum + 2) >> 2) as u8;
                }
            }
        }
        src = dst;
        dst += h as usize * stride;
    }
}

impl SheetCache {
    pub(crate) fn scene(
        &self,
        surface: Option<Vec<u8>>,
        normal: Option<Vec<u8>>,
    ) -> Option<Arc<Atlas>> {
        let mut last = self.scene.lock().ok()?;
        if let Some(sheet) = &*last
            && sheet.surface == surface
            && sheet.normal == normal
        {
            return Some(sheet.pixels.clone());
        }
        let pixels = Arc::new(Atlas::scene(
            surface.as_deref().and_then(decode_pixels),
            normal.as_deref().and_then(decode_pixels),
        )?);
        *last = Some(SceneSheet {
            surface,
            normal,
            pixels: pixels.clone(),
        });
        Some(pixels)
    }

    pub fn decode(&self, bytes: Vec<u8>) -> Option<Arc<Atlas>> {
        let mut last = self.paint.lock().ok()?;
        if let Some(sheet) = &*last
            && sheet.bytes == bytes
        {
            return Some(Arc::clone(&sheet.pixels));
        }
        let pixels = Arc::new(Atlas::new(decode_pixels(&bytes)?));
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

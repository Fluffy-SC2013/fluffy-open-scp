//! In-process picture filter previews. Keep RW4 tables and RGBA frames out of
//! the serialization path and bake through the production package compiler.
use super::*;
use crate::Application;
use image::RgbaImage;
use std::sync::Arc;

pub struct Collection {
    pub revision: String,
    pub document: Json,
    pub source: Arc<Tables>,
    pub image: Arc<RgbaImage>,
}
pub struct Tables(Vec<Vec<u8>>);

fn root(a: &Application, project: &str) -> Result<std::path::PathBuf, String> {
    let root = crate::workspace::code_root(&a.state.store, project).map_err(|e| e.to_string())?;
    project::project(&root)?;
    Ok(root)
}
pub fn read(a: &Application, project: &str) -> Result<Option<Collection>, String> {
    let root = root(a, project)?;
    let Some(bytes) = project::raw(&root)? else {
        return Ok(None);
    };
    let document = project::parse(&bytes)?;
    let bundle = source::open(&root, &document.source)?;
    let tables = document
        .source
        .textures
        .iter()
        .map(|id| resource(&bundle, texture(*id)))
        .collect::<Result<Vec<_>, _>>()?;
    let image = if let Some(path) = document.preview.as_deref() {
        load_frame(&root, path)?
    } else {
        calibration()
    };
    Ok(Some(Collection {
        revision: digest(&bytes),
        document: json!(document),
        source: Arc::new(Tables(tables)),
        image: Arc::new(image),
    }))
}
pub fn frame(a: &Application, project: &str, path: &str) -> Result<RgbaImage, String> {
    load_frame(&root(a, project)?, path)
}
fn load_frame(root: &Path, path: &str) -> Result<RgbaImage, String> {
    let path = safe_path(root, path)?;
    if fs::metadata(&path)
        .map_err(|_| "filter_preview_missing")?
        .len()
        > 16 * 1024 * 1024
    {
        return Err("filter_preview_invalid".into());
    }
    let (w, h) = image::image_dimensions(&path).map_err(|_| "filter_preview_invalid")?;
    if w == 0 || h == 0 || w > 8192 || h > 8192 || u64::from(w) * u64::from(h) > 32 * 1024 * 1024 {
        return Err("filter_preview_invalid".into());
    }
    let mut image = image::open(path).map_err(|_| "filter_preview_invalid")?;
    if w > 1600 || h > 1200 {
        image = image.thumbnail(1600, 1200)
    }
    Ok(image.into_rgba8())
}
pub fn calibration() -> RgbaImage {
    RgbaImage::from_fn(900, 540, |x, y| {
        let v = (f64::from(x) * 255. / 899.).round() as u8;
        image::Rgba(match y / 90 {
            0 => [v, v, v, 255],
            1 => [v, 0, 0, 255],
            2 => [0, v, 0, 255],
            3 => [0, 0, v, 255],
            4 => [v, 255 - v, 128, 255],
            _ => [128, v, 255 - v, 255],
        })
    })
}
impl Tables {
    pub fn apply(
        &self,
        base: usize,
        settings: Option<&Json>,
        source: &RgbaImage,
    ) -> Result<RgbaImage, String> {
        let original = self.0.get(base).ok_or("filter_entry_invalid")?;
        let baked;
        let data = if let Some(settings) = settings {
            let p: Parameters = serde_json::from_value(settings.clone())
                .map_err(|_| "filter_parameters_invalid")?;
            if base >= 18 || !valid(&p) {
                return Err("filter_parameters_invalid".into());
            }
            baked = lut::bake(original, base, p)?;
            &baked
        } else if base == 0 {
            return Ok(source.clone());
        } else {
            original
        };
        let (_, texture) = lut::decoded(data)?;
        let table = texture.decode_top_mip_rgba().map_err(|e| e.to_string())?;
        sample(&table, source)
    }
}
fn valid(p: &Parameters) -> bool {
    [
        (-2., p.exposure, 2.),
        (0., p.contrast, 2.),
        (0., p.saturation, 2.),
        (-1., p.temperature, 1.),
        (-1., p.tint, 1.),
        (0.5, p.gamma, 2.),
        (0., p.strength, 1.),
    ]
    .iter()
    .all(|(lo, v, hi)| v >= lo && v <= hi)
}
// filterColor.ts sampleLut, with the channel weights precomputed for all u8
// inputs. The half-slice blue offset and the inverted strip origin both matter.
pub fn sample(table: &[u8], image: &RgbaImage) -> Result<RgbaImage, String> {
    if table.len() != 32 * 1024 * 4 {
        return Err("filter_lut_invalid".into());
    }
    let axis: [(usize, f64); 256] = std::array::from_fn(|i| {
        let x = i as f64 * 30. / 255.;
        (x as usize, x.fract())
    });
    let blue: [(usize, f64); 256] = std::array::from_fn(|i| {
        let x = i as f64 * 30. / 255. + 0.5;
        (x as usize, x.fract())
    });
    let mut out = image.clone();
    for pixel in out.pixels_mut() {
        let [r, g, b, _] = pixel.0;
        let (x, fx) = axis[r as usize];
        let (y, fy) = axis[g as usize];
        let (z, fz) = blue[b as usize];
        let origin = ((1023 - y - 32 * z) * 32 + x) * 4;
        let mix = |a: f64, b: f64, w: f64| a + (b - a) * w;
        for k in 0..3 {
            let row = |i: usize| mix(table[i + k] as f64, table[i + k + 4] as f64, fx);
            let slice = |i: usize| mix(row(i), row(i - 128), fy);
            pixel[k] = mix(slice(origin), slice(origin - 4096), fz).round() as u8;
        }
    }
    Ok(out)
}

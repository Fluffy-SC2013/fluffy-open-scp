//! City selection artwork. The launcher uses GetZoomSliceID(template, box.uid)
//! and a 250 × 175 SVG image, independently of the region and card artwork.
use crate::region_3d::fnv1_lower;
use dbpf::{OverlayEntry, Package, ResourceId};
use image::{Rgba, RgbaImage};
use std::io::Cursor;

pub fn resource(template: &str, uid: &str) -> ResourceId {
    ResourceId {
        type_id: 0x2f7d0004,
        group: 0,
        instance: fnv1_lower(&format!("{template}_{uid}_Zoom")),
    }
}

/// Square city-local height field in world XY order, south row first.
/// Sea level is in metres, heights are encoded relative to -1024 metres.
pub fn render(
    template: &str,
    uid: &str,
    samples: &[u16],
    sea: f64,
    raw_per_meter: f64,
    desert: bool,
) -> Result<OverlayEntry, String> {
    let n = samples.len().isqrt();
    if n < 2
        || n * n != samples.len()
        || !sea.is_finite()
        || !raw_per_meter.is_finite()
        || raw_per_meter <= 0.
        || template.is_empty()
        || uid.is_empty()
    {
        return Err("mapEditor.invalidCityZoom".into());
    }
    let height = |east: f64, north: f64| {
        let index = |v: f64| ((v * n as f64) as usize).min(n - 1);
        f64::from(samples[index(north) * n + index(east)]) / raw_per_meter - 1024. - sea
    };
    let mut image = RgbaImage::new(500, 350);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        // Match the launcher's east-right, north-left isometric projection.
        let u = (f64::from(x) + 0.5 - 250.) / 246.;
        let v = (f64::from(y) + 0.5 - 145.) / 141.;
        let edge = 1. - u.abs();
        if edge < 0. || v < -edge || v > edge + 0.24 {
            continue;
        }
        let (color, light): ([f64; 3], f64) = if v > edge {
            let band = (v - edge) / 0.24;
            let shade = if u < 0. { 0.8 } else { 1. };
            (
                [172., 130., 85.],
                shade * (1. - 0.28 * band + 0.05 * (band * 23.).sin()),
            )
        } else {
            let (east, north) = ((1. + u - v) / 2., (1. - u - v) / 2.);
            let z = height(east, north);
            if z < 0. {
                let depth = (-z / 42.).clamp(0., 1.).sqrt();
                (
                    [115. - 73. * depth, 196. - 91. * depth, 216. - 57. * depth],
                    1.,
                )
            } else {
                let gradient = height(east - 0.005, north) - height(east + 0.005, north);
                let tint = if z < 3. {
                    [226., 207., 146.]
                } else if desert {
                    [205., 160., 105.]
                } else if z > 300. {
                    [163., 156., 132.]
                } else {
                    [111., 164., 74.]
                };
                (
                    tint,
                    1. + (gradient / 45.).clamp(-0.32, 0.24) + (z / 1400.).min(0.14),
                )
            }
        };
        let [r, g, b] = color.map(|c| (c * light).round() as u8);
        *pixel = Rgba([r, g, b, 255]);
    }
    let mut png = Cursor::new(Vec::new());
    image::imageops::resize(&image, 250, 175, image::imageops::FilterType::Triangle)
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(OverlayEntry::new(resource(template, uid), png.into_inner()))
}

pub fn verify(package: &Package, template: &str, uid: &str) -> Result<(), String> {
    let err = "mapEditor.invalidCityZoom";
    let row = package.entry(resource(template, uid)).ok_or(err)?;
    let data = package.read(row).map_err(|_| err)?;
    let image = image::load_from_memory_with_format(&data, image::ImageFormat::Png)
        .map_err(|_| err)?
        .into_rgba8();
    if image.dimensions() != (250, 175) || image[(125, 72)][3] != 255 || image[(0, 0)][3] != 0 {
        return Err(err.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn city_zoom_uses_uid_template_and_local_elevation() {
        let entry = render("MapA", "1026", &[32 * 154; 4], -870., 32., false).unwrap();
        assert_eq!(entry.id.instance, fnv1_lower("MapA_1026_Zoom"));
        assert_ne!(entry.id, resource("MapA", "1027"));
        assert_ne!(entry.id, resource("MapB", "1026"));
        let img = image::load_from_memory(&entry.data).unwrap().into_rgba8();
        assert_eq!(img.dimensions(), (250, 175));
        assert_eq!(img[(0, 0)][3], 0);
        assert_eq!(img[(125, 72)][3], 255);
        let wet = render("MapA", "1026", &[32 * 154; 4], -860., 32., false).unwrap();
        assert_ne!(entry.data, wet.data);
        assert!(render("A", "1", &[1, 2, 3], 0., 32., false).is_err());
    }
}

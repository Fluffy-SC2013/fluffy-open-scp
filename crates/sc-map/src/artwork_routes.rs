//! Route lines for the launcher IsometricMap image, not simulation paths.
use crate::transport::{Route, is_rail_entry};
use image::{DynamicImage, ImageFormat, Rgba};
use std::io::Cursor;

// All 91 through-avenue segments in the retail regional bootstraps have
// matching city-local high-density avenues. Use the regional controls so the
// ends meet their approach curves exactly, even on rounded city origins.
const REGIONAL_AVENUE: u32 = 0x5203_387d;
const AVENUE_APPROACH: u32 = 0x173e_62c1;
pub const HIGH_AVENUE: u32 = 0x82e6_2ca6;

/// Resolve display materials only. The regional proxy has no ribbons or
/// sweeps of its own. City states also repeat the entire regional network.
pub fn resolve_city_avenues(layers: &mut sc_properties::region_bootstrap::StaticLayers) {
    for source in layers.sources.iter_mut().filter(|s| s.site == "0") {
        for curve in &mut source.curves {
            if curve.entry_id == REGIONAL_AVENUE {
                curve.entry_id = HIGH_AVENUE;
            }
        }
    }
}

pub fn is_road(entry: u32) -> bool {
    crate::interchange::regional(entry)
        || matches!(entry, REGIONAL_AVENUE | AVENUE_APPROACH | HIGH_AVENUE)
}

/// Use the same projection as authored_artwork and the same Hermite tangents
/// as transport::encode_paths_smooth. Coordinates are region metres, not pixels.
pub fn overlay(png: &[u8], routes: &[Route], side_meters: f64) -> Result<Vec<u8>, String> {
    if !side_meters.is_finite() || side_meters <= 0. {
        return Err("Invalid artwork extent".into());
    }
    // Reuse the production route validator, including finite coordinates/limits.
    crate::transport::encode_paths_smooth(routes)?;
    let mut image = image::load_from_memory(png)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    if image.dimensions() != (1280, 720) {
        return Err("Invalid artwork dimensions".into());
    }
    samples(routes, side_meters, |east, north, color| {
        let zoom = (side_meters / 8192.).clamp(1., 2.);
        let x = (640. + 254. * zoom * (east - north)).round() as i32;
        let y = (337. + 145. * zoom * (1. - east - north)).round() as i32;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (px, py) = (x + dx, y + dy);
                if px >= 0 && py >= 0 && px < 1280 && py < 720 {
                    image.put_pixel(px as u32, py as u32, Rgba(color));
                }
            }
        }
    });
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{HIGHWAY_GROUND, RAIL_GROUND, SHIPPING_MAIN};
    #[test]
    fn junction_and_city_crossing_leave_no_breaks_in_ink() {
        for middle in [REGIONAL_AVENUE, HIGH_AVENUE] {
            let entries = [
                HIGHWAY_GROUND,
                crate::interchange::INTERNAL,
                crate::interchange::INTERNAL,
                AVENUE_APPROACH,
                middle,
                AVENUE_APPROACH,
                HIGHWAY_GROUND,
            ];
            let routes: Vec<_> = entries
                .into_iter()
                .enumerate()
                .map(|(i, entry_id)| {
                    let x = (i as f32 - 3.5) * 256.;
                    Route {
                        entry_id,
                        vertices: vec![[x, -x, 0.], [x + 256., -x - 256., 0.]],
                    }
                })
                .collect();
            let ink = mask(&routes, 8192., 1.).unwrap();
            for x in 398..619 {
                assert_eq!(ink.get_pixel(x, 290).0, [255, 224, 43, 255]);
            }
        }
        assert!(is_road(crate::interchange::CITY_ROAD));
        assert!(!is_road(SHIPPING_MAIN));
    }

    #[test]
    fn projection_places_road_and_rail_without_drawing_shipping() {
        let base = crate::authored_artwork::png(&[6000; 4], 2, -870., 32.).unwrap();
        let routes = vec![
            Route {
                entry_id: HIGHWAY_GROUND,
                vertices: vec![[-4096., 0., 0.], [4096., 0., 0.]],
            },
            Route {
                entry_id: RAIL_GROUND,
                vertices: vec![[0., -4096., 0.], [0., 4096., 0.]],
            },
        ];
        let png = overlay(&base, &routes, 8192.).unwrap();
        let image = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(image.get_pixel(513, 410).0, [255, 224, 43, 255]);
        assert_eq!(image.get_pixel(513, 265).0, [245, 245, 245, 255]);
        let shipping = vec![Route {
            entry_id: SHIPPING_MAIN,
            vertices: routes[0].vertices.clone(),
        }];
        assert_eq!(
            image::load_from_memory(&overlay(&base, &shipping, 8192.).unwrap())
                .unwrap()
                .to_rgba8(),
            image::load_from_memory(&base).unwrap().to_rgba8()
        );
        assert!(overlay(&base, &routes, f64::NAN).is_err());
    }
}

/// Supersampled ink in sea-plane coordinates. Apply before visibility tests
/// so that roads rise with the ground and disappear behind nearer ridges.
pub(crate) fn mask(
    routes: &[Route],
    side_meters: f64,
    zoom: f32,
) -> Result<image::RgbaImage, String> {
    let (w, h) = (crate::isometric::X * zoom, crate::isometric::Y * zoom);
    crate::transport::encode_paths_smooth(routes)?;
    let mut ink = image::RgbaImage::new((4. * w).ceil() as u32 + 1, (4. * h).ceil() as u32 + 1);
    samples(routes, side_meters, |east, north, color| {
        let x = 2. * w * (east - north + 1.) as f32;
        let y = 2. * h * (2. - east - north) as f32;
        let radius = if color[0] == 255 { 2.45 } else { 1.65 };
        for j in y as i32 - 4..=y as i32 + 4 {
            for i in x as i32 - 4..=x as i32 + 4 {
                let Some(pixel) = ink.get_pixel_mut_checked(i as u32, j as u32) else {
                    continue;
                };
                let d = ((i as f32 + 0.5 - x).powi(2) + (j as f32 + 0.5 - y).powi(2)).sqrt();
                let alpha = ((radius + 0.5 - d) * 255.) as u8;
                if alpha > 0 && alpha >= pixel[3] {
                    *pixel = Rgba([color[0], color[1], color[2], alpha]);
                } else if d < radius + 1.6 && pixel[3] == 0 {
                    *pixel = Rgba([75, 56, 33, 64]);
                }
            }
        }
    });
    Ok(ink)
}

fn samples(routes: &[Route], side_meters: f64, mut draw: impl FnMut(f64, f64, [u8; 4])) {
    for route in routes {
        let color = if is_road(route.entry_id) {
            [255, 224, 43, 255]
        } else if is_rail_entry(route.entry_id) {
            [245, 245, 245, 255]
        } else {
            continue;
        };
        let points = &route.vertices;
        let tangent = |i: usize, axis: usize| -> f64 {
            let a = i.saturating_sub(1);
            let b = (i + 1).min(points.len() - 1);
            f64::from(points[b][axis] - points[a][axis]) / if a != i && b != i { 2. } else { 1. }
        };
        for i in 0..points.len().saturating_sub(1) {
            // Bound sampling in projected pixels, including tangent excursions.
            let length: f64 = (0..2)
                .map(|a| {
                    f64::from(points[i + 1][a] - points[i][a]).abs()
                        + tangent(i, a).abs()
                        + tangent(i + 1, a).abs()
                })
                .sum();
            let steps = (length / side_meters * 1024.).ceil().clamp(16., 16384.) as usize;
            for step in 0..=steps {
                let t = step as f64 / steps as f64;
                let t2 = t * t;
                let t3 = t2 * t;
                let p: [f64; 2] = std::array::from_fn(|a| {
                    (2. * t3 - 3. * t2 + 1.) * f64::from(points[i][a])
                        + (t3 - 2. * t2 + t) * tangent(i, a)
                        + (-2. * t3 + 3. * t2) * f64::from(points[i + 1][a])
                        + (t3 - t2) * tangent(i + 1, a)
                });
                let east = p[0] / side_meters + 0.5;
                let north = p[1] / side_meters + 0.5;
                if !(0. ..=1.).contains(&east) || !(0. ..=1.).contains(&north) {
                    continue;
                }
                draw(east, north, color);
            }
        }
    }
}

//! Route lines for the launcher IsometricMap image, not simulation paths.
use crate::transport::Route;
use image::{DynamicImage, ImageFormat, Rgba};
use std::io::Cursor;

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
    for route in routes {
        let Some([r, g, b]) = crate::vanilla_artwork::route_color(route.entry_id) else {
            continue;
        };
        let color = [r, g, b, 255];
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
                // Vanilla IsometricMap orientation: top corner NE, right SE,
                // bottom SW, left NW (see `vanilla_artwork`).
                let x = (640. + 254. * (east - north)).round() as i32;
                let y = (337. + 145. * (1. - east - north)).round() as i32;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let (px, py) = (x + dx, y + dy);
                        if px >= 0 && py >= 0 && px < 1280 && py < 720 {
                            image.put_pixel(px as u32, py as u32, Rgba(color));
                        }
                    }
                }
            }
        }
    }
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
    /// Both overlay renderers use the same road and railway legend.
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
        assert_eq!(image.get_pixel(513, 410).0, [255, 234, 0, 255]);
        assert_eq!(image.get_pixel(513, 265).0, [255, 255, 255, 255]);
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

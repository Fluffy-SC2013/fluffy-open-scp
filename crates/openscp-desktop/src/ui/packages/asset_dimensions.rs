//! Reuse the same projected endpoints for the viewport and PNG export.
//! The exported image never includes toolbars, pick labels or the inspector.
use super::*;
use asset::{Layer, project};
pub(super) struct Measure {
    from: Vec2,
    to: Vec2,
    label: String,
    anchor: Vec2,
    caps: bool,
}

// src/render/plan/ground.ts::lotDimensionPlan and streetSidePlan. Ground
// basis columns already include the placement inverse and overlay offset.
fn lot_lines(
    [u, v, origin]: [Vec3; 3],
    size: Option<[f32; 2]>,
    height: f32,
    facing: usize,
) -> Vec<(Vec3, Vec3, Option<f32>)> {
    let [w, d] = size.unwrap_or([u.length(), v.length()]);
    if !(w > 0. && d > 0. && w.is_finite() && d.is_finite()) {
        return vec![];
    }
    let z_axis = u.cross(v).try_normalize().unwrap_or(Vec3::Z);
    let point = |x: f32, y: f32, z: f32| origin + u * (x / w) + v * (y / d) + z_axis * z;
    let offset = (w.min(d) * 0.08).clamp(0.5, 4.);
    let (x, y, z) = (-w * 0.5, -d * 0.5, 0.15);
    let (xa, ya, t) = (x - offset, y - offset, offset * 0.35);
    let mut lines = vec![
        (point(x, ya, z), point(-x, ya, z), Some(w)),
        (point(x, y, z), point(x, ya - t, z), None),
        (point(-x, y, z), point(-x, ya - t, z), None),
        (point(xa, y, z), point(xa, -y, z), Some(d)),
        (point(x, y, z), point(xa - t, y, z), None),
        (point(x, -y, z), point(xa - t, -y, z), None),
    ];
    if height > 0.01 {
        lines.extend([
            (point(xa, ya, z), point(xa, ya, height), Some(height)),
            (point(xa - t, ya, z), point(xa + t, ya, z), None),
            (point(xa - t, ya, height), point(xa + t, ya, height), None),
        ]);
    }
    let size = (w.min(d) * 0.12).clamp(2., 12.);
    // streetSidePlan in src/render/plan/ground.ts. Rotate just the marker
    // in local Lot coordinates before applying the existing placement.
    let edge = if facing % 2 == 1 { w } else { d } * 0.5;
    let rotate = |(x, y): (f32, f32)| match facing {
        1 => point(-y, x, 0.22),
        2 => point(-x, -y, 0.22),
        3 => point(y, -x, 0.22),
        _ => point(x, y, 0.22),
    };
    let (shaft, head, base, shoulder, tip) = (
        size * 0.14,
        size * 0.3,
        edge - size * 0.55,
        edge + size * 0.1,
        edge + size * 0.75,
    );
    let arrow = [
        (-shaft, base),
        (shaft, base),
        (shaft, shoulder),
        (head, shoulder),
        (0., tip),
        (-head, shoulder),
        (-shaft, shoulder),
        (-shaft, base),
    ];
    for edge in arrow.windows(2) {
        lines.push((rotate(edge[0]), rotate(edge[1]), None))
    }
    lines
}
pub(super) fn projected(m: &Panel, view: Vec2) -> Vec<Measure> {
    projected_facing(m, view, 0)
}

fn projected_facing(m: &Panel, view: Vec2, facing: usize) -> Vec<Measure> {
    let v = &m.viewer;
    if !v.on(Layer::Dimensions) {
        return vec![];
    }
    if let Some(axes) = v.floor_axes {
        let height = v.bounds.map_or(0., |[lo, hi]| (hi.z - lo.z) * v.extent);
        let size = v.session.as_ref().and_then(|s| s.lot_size);
        return lot_lines(axes, size, height, facing)
            .into_iter()
            .filter_map(|(a, b, len)| {
                let from = project(m.camera, view, a / v.extent)?;
                let to = project(m.camera, view, b / v.extent)?;
                let anchor = project(m.camera, view, (a + b) * 0.5 / v.extent)?;
                Some(Measure {
                    from,
                    to,
                    anchor,
                    caps: false,
                    label: len.map(|n| format!("{n:.1} m")).unwrap_or_default(),
                })
            })
            .collect();
    }
    let Some([lo, hi]) = v.bounds else {
        return vec![];
    };
    (0..3)
        .filter_map(|axis| {
            let mut end = lo;
            end[axis] = hi[axis];
            let from = project(m.camera, view, lo)?;
            let to = project(m.camera, view, end)?;
            let anchor = project(m.camera, view, (lo + end) * 0.5)?;
            let len = (end - lo).length() * v.extent;
            if len <= 0.0001 || !len.is_finite() {
                return None;
            }
            Some(Measure {
                from,
                to,
                anchor,
                caps: true,
                label: format!("{}  {:.2} m", ["X", "Y", "Z"][axis], len),
            })
        })
        .collect()
}
pub(super) fn overlay(root: Div, m: &Panel, view: Vec2, p: Palette) -> Div {
    overlay_style(root, m, view, p, None)
}
pub(super) fn overlay_style(
    mut root: Div,
    m: &Panel,
    view: Vec2,
    p: Palette,
    studio_facing: Option<usize>,
) -> Div {
    let studio = studio_facing.is_some();
    let measures = projected_facing(m, view, studio_facing.unwrap_or_default());
    if measures.is_empty() {
        return root;
    }
    let lines = measures
        .iter()
        .map(|q| (q.from, q.to, q.caps))
        .collect::<Vec<_>>();
    root = root.child(
        canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                let at = |v: Vec2| {
                    point(
                        bounds.origin.x + bounds.size.width * v.x,
                        bounds.origin.y + bounds.size.height * v.y,
                    )
                };
                let mut path = PathBuilder::stroke(px(1.5));
                for (a, b, caps) in lines {
                    if !caps {
                        path.move_to(at(a));
                        path.line_to(at(b));
                        continue;
                    }
                    let perp = ((b - a) * view).perp().normalize_or_zero() * 4. / view;
                    for (start, end) in [(a, b), (a - perp, a + perp), (b - perp, b + perp)] {
                        path.move_to(at(start));
                        path.line_to(at(end));
                    }
                }
                if let Ok(path) = path.build() {
                    w.paint_path(path, rgb(p.brand))
                }
            },
        )
        .absolute()
        .size_full(),
    );
    for q in measures {
        let center = q.anchor;
        if q.label.is_empty() || center.min_element() < 0. || center.max_element() > 1. {
            continue;
        }
        let width = q.label.len() as f32 * 6.8 + 10.;
        let size = m.viewer.logical;
        let left = (center.x * size.x - width * 0.5).clamp(0., (size.x - width).max(0.));
        let top = (center.y * size.y - 10.).clamp(0., (size.y - 19.).max(0.));
        root = root.child(
            muted(p, q.label)
                .absolute()
                .left(px(left))
                .top(px(top))
                .px_1()
                .rounded(px(3.))
                .when(!studio, |d| d.bg(rgb(p.surface)).text_color(rgb(p.ink)))
                .when(studio, |d| {
                    d.text_color(rgb(0x0789ff))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .font_family("Consolas")
                .text_size(px(12.))
                .whitespace_nowrap(),
        );
    }
    root
}
// Compact numeric labels for the image writer; no system-font dependency or
// GPUI platform access is required on the background thread.
fn glyph(c: u8) -> [u8; 7] {
    match c {
        b'0' => [14, 17, 19, 21, 25, 17, 14],
        b'1' => [4, 12, 4, 4, 4, 4, 14],
        b'2' => [14, 17, 1, 2, 4, 8, 31],
        b'3' => [30, 1, 1, 14, 1, 1, 30],
        b'4' => [2, 6, 10, 18, 31, 2, 2],
        b'5' => [31, 16, 16, 30, 1, 1, 30],
        b'6' => [14, 16, 16, 30, 17, 17, 14],
        b'7' => [31, 1, 2, 4, 8, 8, 8],
        b'8' => [14, 17, 17, 14, 17, 17, 14],
        b'9' => [14, 17, 17, 15, 1, 1, 14],
        b'.' => [0, 0, 0, 0, 0, 0, 4],
        b'm' => [0, 0, 26, 21, 21, 21, 21],
        b'X' => [17, 17, 10, 4, 10, 17, 17],
        b'Y' => [17, 17, 10, 4, 4, 4, 4],
        b'Z' => [31, 1, 2, 4, 8, 16, 31],
        _ => [0; 7],
    }
}
pub(super) fn paint(image: &mut image::RgbaImage, lines: &[Measure]) {
    let size = Vec2::new(image.width() as f32, image.height() as f32);
    let scale = (size.min_element() / 540.).round().clamp(1., 4.) as i32;
    let mut put = |x: i32, y: i32, color: [u8; 4]| {
        if let Some(p) = image.get_pixel_mut_checked(x as u32, y as u32) {
            p.0 = color
        }
    };
    for line in lines {
        let v = (line.to - line.from) * size;
        let normal = v.perp().normalize_or_zero();
        let n = v.length().ceil().clamp(1., size.max_element() * 4.) as i32;
        for i in 0..=n {
            let at = line.from * size + v * (i as f32 / n as f32);
            let r = if line.caps && (i == 0 || i == n) {
                3 * scale
            } else {
                scale / 2
            };
            for k in -r..=r {
                let pos = at + normal * k as f32;
                put(
                    pos.x.round() as i32,
                    pos.y.round() as i32,
                    [56, 148, 255, 255],
                );
            }
        }
    }
    for line in lines {
        if line.label.is_empty() || line.anchor.min_element() < 0. || line.anchor.max_element() > 1.
        {
            continue;
        }
        let center = line.anchor * size;
        let width = (line.label.len() as i32 * 6 + 5) * scale;
        let height = 11 * scale;
        let left = (center.x as i32 - width / 2).clamp(0, (size.x as i32 - width).max(0));
        let top = (center.y as i32 - height / 2).clamp(0, (size.y as i32 - height).max(0));
        for x in 0..width {
            for y in 0..height {
                put(left + x, top + y, [19, 31, 51, 255])
            }
        }
        for (i, c) in line.label.bytes().enumerate() {
            for (y, row) in glyph(c).into_iter().enumerate() {
                for x in 0..5 {
                    if row & (16 >> x) == 0 {
                        continue;
                    }
                    for sx in 0..scale {
                        for sy in 0..scale {
                            put(
                                left + (3 + i as i32 * 6 + x) * scale + sx,
                                top + (2 + y as i32) * scale + sy,
                                [235, 241, 250, 255],
                            )
                        }
                    }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{Measure, Vec2, paint};
    #[test]
    fn package_asset_lot_axes_follow_rotation_offset_and_model_height() {
        use super::{Vec3, lot_lines};
        let axes = [Vec3::Y * 40., -Vec3::X * 20., Vec3::new(5., 7., 1.)];
        let lines = lot_lines(axes, Some([40., 20.]), 23., 0);
        assert_eq!(
            lines.iter().filter_map(|q| q.2).collect::<Vec<_>>(),
            [40., 20., 23.]
        );
        assert!((lines[0].1 - lines[0].0).abs_diff_eq(axes[0], 0.0001));
        assert!((lines[3].1 - lines[3].0).abs_diff_eq(axes[1], 0.0001));
        assert!((lines[6].1.z - 24.).abs() < 0.0001);
        assert_eq!(
            lot_lines(axes, None, 0., 0)
                .iter()
                .filter(|q| q.2.is_some())
                .count(),
            2
        );
    }
    #[test]
    fn studio_street_arrow_follows_all_four_edges_without_rotating_dimensions() {
        use super::{Vec3, lot_lines};
        for [u, v, origin] in [
            [Vec3::X, Vec3::Y, Vec3::ZERO],
            [Vec3::Y, -Vec3::X, Vec3::new(3., 7., 1.)],
        ] {
            let axes = [u * 152., v * 95., origin];
            let original = lot_lines(axes, None, 107.1, 0);
            let beyond = 95. * 0.12 * 0.75;
            for (facing, dir, dist) in [
                (0, v, 47.5),
                (1, -u, 76.),
                (2, -v, 47.5),
                (3, u, 76.),
                (0, v, 47.5),
            ] {
                let lines = lot_lines(axes, None, 107.1, facing);
                assert_eq!(&lines[..9], &original[..9]);
                let tip = lines[12].1;
                assert!(tip.abs_diff_eq(origin + dir * (dist + beyond) + Vec3::Z * 0.22, 0.0001));
                assert!((lines[9].0 - origin).dot(dir) < dist);
            }
        }
    }
    #[test]
    fn package_asset_export_labels_clip_to_image_bounds() {
        let mut img = image::RgbaImage::new(240, 121);
        let source = img.clone();
        paint(&mut img, &[]);
        assert_eq!(img, source);
        paint(
            &mut img,
            &[Measure {
                from: Vec2::new(-0.1, 0.2),
                to: Vec2::new(1.1, 0.9),
                label: "X  26.75 m".into(),
                anchor: Vec2::splat(0.5),
                caps: true,
            }],
        );
        assert!(img.pixels().any(|p| p[0] == 235));
        assert!(img.pixels().any(|p| p[0] == 56));
        assert_eq!(img.get_pixel(0, 0).0, [0; 4]);
    }
}

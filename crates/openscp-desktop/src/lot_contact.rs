//! Match the visible parcel to objects on the ground. A roof or an elevated
//! wall sign may legitimately overhang. Use the intersection with Z=0,
//! never the projected silhouette of the top of the building.
use openscp_app::package_service::viewer_lot_states::{Check, Frame};

pub use openscp_app::package_service::viewer_lot_states::anchors;

pub fn intersect([a, b, c]: [[f32; 3]; 3], points: &mut Vec<[f32; 2]>) {
    for (v, w) in [(a, b), (b, c), (c, a)] {
        if v[2].abs() <= 0.001 {
            points.push([v[0], v[1]])
        }
        if v[2] * w[2] < 0. {
            let t = v[2] / (v[2] - w[2]);
            points.push([v[0] + (w[0] - v[0]) * t, v[1] + (w[1] - v[1]) * t]);
        }
    }
}

struct Span {
    low: f32,
    high: f32,
    outside: usize,
}
impl Span {
    fn new(frame: Frame, axis: usize, points: &[[f32; 2]]) -> Self {
        let mut span = Self {
            low: f32::INFINITY,
            high: f32::NEG_INFINITY,
            outside: 0,
        };
        for &p in points {
            let x = frame.local(p)[axis];
            span.low = span.low.min(x);
            span.high = span.high.max(x);
            span.outside += usize::from(x.abs() > frame.size[axis] / 2. + 0.001);
        }
        span
    }
}

// A parcel is centred on the lot origin. Only its overlay carries the
// paint offset. Include both ranges, with no rescaling of UVs.
pub fn coverage(mut frame: Frame, parcel: [f32; 2]) -> Frame {
    for (i, extent) in parcel.into_iter().enumerate() {
        if extent <= 0. {
            continue;
        }
        let half = frame.size[i] * 0.5;
        let lo = (frame.offset[i] - half).min(-extent * 0.5);
        let hi = (frame.offset[i] + half).max(extent * 0.5);
        frame.offset[i] = (lo + hi) * 0.5;
        frame.size[i] = hi - lo;
    }
    frame
}

// A better match to the props must not push a previously valid foundation
// outside. In a conflict retry against the building first, then keep the
// original frame if neither candidate improves it safely.
pub fn resolve(check: Check, props: &[[f32; 2]], base: &[[f32; 2]]) -> Frame {
    let Check {
        before,
        after,
        parcel,
        ..
    } = check;
    let candidate = align(after, parcel, props, base);
    let baseline = coverage(before, parcel).measure(props, base);
    let safe = |frame| {
        let test = coverage(frame, parcel).measure(props, base);
        test.props <= baseline.props
            && test.furthest <= baseline.furthest + 0.001
            && test.model <= baseline.model + 0.001
    };
    if safe(candidate) {
        return candidate;
    }
    let building = align(after, parcel, &[], base);
    if safe(building) { building } else { before }
}

fn align(mut frame: Frame, parcel: [f32; 2], props: &[[f32; 2]], base: &[[f32; 2]]) -> Frame {
    if base.is_empty() {
        return frame;
    }
    let native = coverage(frame, parcel);
    for axis in 0..2 {
        let foot = Span::new(frame, axis, base);
        let objects = Span::new(frame, axis, props);
        let half = frame.size[axis] * 0.5;
        // A single stray object must not displace the whole parking plan.
        if foot.high.max(-foot.low) <= half + 0.001 && objects.outside < 2 {
            continue;
        }
        let low = foot.low.min(objects.low);
        let high = foot.high.max(objects.high);
        // Solve a single translation for the whole parcel first. Keep
        // the authored offset between its paint and its zoning rectangle.
        // Plantings may be on bare ground outside the painted area.
        let origin = native.offset[axis] - frame.offset[axis];
        let start = high - origin - native.size[axis] * 0.5;
        let end = low - origin + native.size[axis] * 0.5;
        if start <= 0.001 && end >= -0.001 {
            continue;
        }
        let shift = if start <= end {
            let a = start.max(foot.high - half);
            let b = end.min(foot.low + half);
            // Prefer the painted area for the foundation. When the group
            // is wider, minimise the worst overhang on either painted edge.
            let target = if high - half <= low + half {
                0f32.clamp(high - half, low + half)
            } else {
                (high + low) * 0.5
            };
            if a <= b {
                target.clamp(a, b)
            } else {
                target.clamp(start, end)
            }
        } else if start > 0. && end > 0. {
            end
        } else if start < 0. && end < 0. {
            start
        } else {
            0.
        };
        if !shift.is_finite() || shift.abs() <= 0.001 {
            continue;
        }
        let placement = frame
            .placement
            .get_or_insert([1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.]);
        placement[9 + axis] -= shift;
    }
    frame
}

// The native mask stays at exactly its original scale. If objects on the
// ground span more than one parcel, draw only the uncovered perimeter in
// the source base material. Return UV distances, separate from the Lot axes.
pub fn margins(frame: Frame, parcel: [f32; 2], props: &[[f32; 2]], base: &[[f32; 2]]) -> [f32; 4] {
    let native = coverage(frame, parcel);
    let mut uv = [0f32; 4];
    for (points, clearance) in [(base, 0.), (props, 1.)] {
        for &point in points {
            let local = frame.local(point);
            for axis in 0..2 {
                let d = local[axis].abs() - frame.size[axis] * 0.5;
                if d > 0.001 && d.is_finite() {
                    let side = axis + if local[axis] > 0. { 2 } else { 0 };
                    let sign = local[axis].signum();
                    let declared = (native.size[axis] - frame.size[axis]) * 0.5
                        + sign * (native.offset[axis] - frame.offset[axis]);
                    let extra = if d <= declared + 0.001 {
                        declared
                    } else {
                        d + clearance
                    };
                    uv[side] = uv[side].max(extra / frame.size[axis]);
                }
            }
        }
    }
    uv
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Frame {
        Frame {
            placement: None,
            offset: [0.; 2],
            size: [10., 20.],
        }
    }

    #[test]
    fn lot_contact_rotated_and_offset_lot_moves_only_along_bad_axis() {
        let f = Frame {
            placement: Some([0., 1., 0., -1., 0., 0., 0., 0., 1., 1., 2., 0.]),
            offset: [1., 2.],
            ..frame()
        };
        assert_eq!(f.local([8., -4.]), [4., 8.]);
        let base = [[3., -7.], [1., 3.]];
        let solved = align(f, [0.; 2], &[], &base);
        assert_eq!(solved.offset, f.offset);
        assert_eq!(solved.size, f.size);
        assert_eq!(&solved.placement.unwrap()[9..11], &[-1., 2.]);
        assert!(base.iter().all(|p| solved.excess(*p) == 0.));
    }
    #[test]
    fn lot_contact_parcel_and_outlier_do_not_drag_parking_lines() {
        let f = frame();
        let base = [[-3., 0.], [2., 0.]];
        let props = [[9., 0.], [8., 0.]];
        assert_eq!(align(f, [20., 0.], &props, &base), f);
        assert_eq!(margins(f, [20., 0.], &props, &base), [0., 0., 0.5, 0.]);
        assert_eq!(align(f, [0.; 2], &props[..1], &base), f);
        let wide = [[-11., 0.], [12., 0.]];
        assert_eq!(align(f, [0.; 2], &[], &wide), f);
        assert_eq!(margins(f, [0.; 2], &[], &wide), [0.6, 0., 0.7, 0.]);
    }
    #[test]
    fn lot_contact_keeps_foundation_when_prop_and_wall_cannot_both_fit() {
        let before = frame();
        let after = Frame {
            offset: [0., -2.],
            ..before
        };
        let props = [[0., -11.9], [2., -11.]];
        let wall = [[0., 8.2]];
        let check = Check {
            before,
            after,
            parcel: [0.; 2],
            estimated: false,
        };
        let f = resolve(check, &props, &wall);
        assert!(f.excess(wall[0]) < 0.001);
        assert!(f.excess(props[0]) < 0.11);
    }
    #[test]
    fn lot_contact_intersects_foundations_ignores_roof() {
        let mut points = vec![];
        intersect([[40., 0., 8.], [41., 0., 9.], [40., 1., 8.]], &mut points);
        assert!(points.is_empty());
        intersect([[0., 0., -1.], [2., 0., 1.], [0., 2., 1.]], &mut points);
        assert_eq!(points, [[1., 0.], [0., 1.]]);
    }
}

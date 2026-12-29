//! Connected level platforms for imported grayscale terrain. World distances are
//! explicit; no per-tile height quantization or cumulative region-growth drift.
use std::collections::VecDeque;

/// Flatten only land whose 64/128 m directional grades are gentle. A region
/// stays within +/-4 m of its seed, preventing transitive growth up a hillside.
/// The median is an actual source height; 64 m smooth edge bands leave large
/// interiors exactly level. Sea and steep terrain stay intact; the final relaxation bounds gentle-land edge slopes.
pub fn level_near_flat(h: &mut [u16], side: usize, side_meters: f64, sea: f64, raw_per_meter: f64) {
    if side < 3 || h.len() != side * side || !side_meters.is_finite() || side_meters <= 0.
        || !raw_per_meter.is_finite() || raw_per_meter <= 0. || !sea.is_finite() { return; }
    let original = h.to_vec();
    let cell = side_meters / side as f64;
    let radius = (64. / cell).round().max(1.) as usize;
    let feather = (64. / cell).ceil().max(1.) as u16;
    let band = (4. * raw_per_meter).round() as i32;
    let water = (sea + 1024.) * raw_per_meter;
    let mut eligible = vec![false; h.len()];
    for y in 0..side { for x in 0..side {
        let i = y * side + x;
        let z = f64::from(original[i]);
        if z <= water + 2. * raw_per_meter { continue; }
        let mut gentle = true;
        for distance in [radius, radius.saturating_mul(2)] {
            for (dx, dy) in [(1isize,0isize),(0,1),(1,1),(1,-1)] {
                let step = if dx != 0 && dy != 0 {
                    ((distance as f64) * std::f64::consts::FRAC_1_SQRT_2).round().max(1.0) as isize
                } else {
                    distance as isize
                };
                let sample = |sign: isize| {
                    let xx = (x as isize + dx * step * sign).clamp(0,side as isize-1) as usize;
                    let yy = (y as isize + dy * step * sign).clamp(0,side as isize-1) as usize;
                    (f64::from(original[yy*side+xx]), xx, yy)
                };
                let (a, ax, ay) = sample(-1); let (b, bx, by) = sample(1);
                let span = (((bx as f64-ax as f64).powi(2)+(by as f64-ay as f64).powi(2)).sqrt()*cell).max(cell);
                if (b-a).abs()/raw_per_meter/span > 0.03 { gentle=false; break; }
                // Also reject symmetric peaks/valleys hidden by a zero net grade.
                let reach = (step as f64*cell*(if dx!=0 && dy!=0 {2f64.sqrt()} else {1.})).max(cell);
                if (a-z).abs().max((b-z).abs())/raw_per_meter/reach > 0.06 { gentle=false; break; }
            }
            if !gentle { break; }
        }
        for n in neighbors(i, side).into_iter().flatten() {
            if (i32::from(original[n])-i32::from(original[i])).abs() as f64 > 8.*raw_per_meter {gentle=false;}
        }
        eligible[i] = gentle;
    }}
    let mut core=vec![false;h.len()];
    let mut visited=vec![false;h.len()];
    let mut member=vec![false;h.len()];
    let mut queue=VecDeque::new();
    let minimum_area = (4096. / (cell*cell)).ceil().max(16.) as usize;

    // Order eligible seed candidates from flattest local interior outward so platforms
    // nucleate at true terrace/basin cores rather than arbitrary southern scan-order rims.
    let mut seeds: Vec<(u16, usize)> = (0..h.len())
        .filter(|&i| eligible[i])
        .map(|i| {
            let c = original[i];
            let spread = neighbors(i, side)
                .into_iter()
                .flatten()
                .map(|n| original[n].abs_diff(c))
                .max()
                .unwrap_or(0);
            (spread, i)
        })
        .collect();
    seeds.sort_unstable();

    let feather_f = f64::from(feather);
    for &(_, seed) in &seeds {
        if visited[seed] {continue;}
        visited[seed]=true; queue.push_back(seed);
        let mut region=Vec::new();
        let (mut x0, mut x1, mut y0, mut y1) = (seed % side, seed % side, seed / side, seed / side);
        while let Some(i)=queue.pop_front() {
            region.push(i);member[i]=true;
            let (rx, ry) = (i % side, i / side);
            x0 = x0.min(rx); x1 = x1.max(rx);
            y0 = y0.min(ry); y1 = y1.max(ry);
            for n in neighbors(i,side).into_iter().flatten() {
                if !visited[n] && eligible[n] && (i32::from(original[n])-i32::from(original[seed])).abs()<=band {
                    visited[n]=true;queue.push_back(n);
                }
            }
        }
        if region.len() >= minimum_area {
            let mut values:Vec<_>=region.iter().map(|&i|original[i]).collect();
            let mid=values.len()/2;values.select_nth_unstable(mid);let target=f64::from(values[mid]);
            // Local padded bounding-box Euclidean distance transform from `!member` cells
            // eliminates 45-degree Manhattan BFS diamond rims while staying O(|bbox|).
            let pad = (feather as usize) + 2;
            let bx0 = x0.saturating_sub(pad);
            let by0 = y0.saturating_sub(pad);
            let bx1 = (x1 + pad).min(side - 1);
            let by1 = (y1 + pad).min(side - 1);
            let bw = bx1 - bx0 + 1;
            let bh = by1 - by0 + 1;
            let sub_side = bw.max(bh);
            let mut outside = vec![true; sub_side * sub_side];
            for sy in 0..bh {
                let gy = by0 + sy;
                if gy == 0 || gy + 1 == side {
                    // Treat map outer frame inside the region as deep interior unless non-member borders it.
                }
                for sx in 0..bw {
                    let gx = bx0 + sx;
                    if member[gy * side + gx] {
                        outside[sy * sub_side + sx] = false;
                    }
                }
            }
            // Mirror member status across map borders so plateaus touching the map edge stay flat to the edge.
            for sy in 0..sub_side {
                let gy = (by0 + sy).min(side - 1);
                for sx in 0..sub_side {
                    let gx = (bx0 + sx).min(side - 1);
                    outside[sy * sub_side + sx] = !member[gy * side + gx];
                }
            }
            let dist = if outside.iter().any(|&b| b) {
                crate::plains::euclidean_distance_cells(&outside, sub_side)
            } else {
                vec![feather_f + 1.0; sub_side * sub_side]
            };
            for &i in &region {
                let (gx, gy) = (i % side, i / side);
                let d = (dist[(gy - by0) * sub_side + (gx - bx0)] - 1.0).max(0.0);
                let t = (d / feather_f).min(1.0);
                let weight = t * t * t * (t * (t * 6. - 15.) + 10.);
                core[i] = d >= feather_f;
                h[i] = (f64::from(original[i]) + (target - f64::from(original[i])) * weight).round() as u16;
            }
        }
        for i in region {member[i]=false;}
    }
    drop((seeds, member, visited, queue));
    // Pre-smooth transition bands via wide separable B-spline before fine Jacobi + slope projection
    // so large 16K/32K transition aprons relax smoothly without crease rings.
    let mut smooth_apron: Vec<f32> = h.iter().map(|&v| f32::from(v)).collect();
    crate::plains::box_cascade_square(&mut smooth_apron, side, (radius / 2).clamp(2, 12), 3);
    let mut work: Vec<f64> = (0..h.len())
        .map(|i| {
            if eligible[i] && !core[i] {
                0.5 * f64::from(h[i]) + 0.5 * f64::from(smooth_apron[i])
            } else {
                f64::from(h[i])
            }
        })
        .collect();
    drop(smooth_apron);
    let mut next=work.clone();
    for _ in 0..48 {
        for y in 1..side-1 {for x in 1..side-1 {
            let i=y*side+x;
            if !eligible[i] || core[i] {continue;}
            next[i]=(work[i]*4.+work[i-1]+work[i+1]+work[i-side]+work[i+side])/8.;
        }}
        std::mem::swap(&mut work,&mut next);
    }
    // Project gentle-land edges onto a road-safe slope bound (2% per
    // axis on movable gentle land). Fixed steep terrain keeps its original edge bound.
    let limit=0.02*cell*raw_per_meter;
    drop(next);
    project_slopes(&mut work, &original, &eligible, &core, side, limit);
    for i in 0..h.len() {if eligible[i] {h[i]=work[i].round() as u16;}}
}
/// Eligibility and plateau cores are fixed before the first projection.
/// Record the right and next-row edges that can move once, while keeping the
/// original row order (alternating forward/backward) and right-before-down
/// order within a cell. Each correction still sees all previous corrections.
fn project_slopes(
    work: &mut [f64],
    original: &[u16],
    eligible: &[bool],
    core: &[bool],
    side: usize,
    limit: f64,
) {
    const RIGHT: u8 = 1;
    const NEXT_ROW: u8 = 2;
    let mobile = |i: usize| eligible[i] && !core[i];
    let mut edges = vec![0u8; work.len()];
    for (i, mask) in edges.iter_mut().enumerate() {
        if i % side + 1 < side && (mobile(i) || mobile(i + 1)) {
            *mask |= RIGHT;
        }
        if i + side < work.len() && (mobile(i) || mobile(i + side)) {
            *mask |= NEXT_ROW;
        }
    }
    for pass in 0..96 {
        let mut largest = 0f64;
        for j in 0..edges.len() {
            let i = if pass % 2 == 0 {
                j
            } else {
                edges.len() - 1 - j
            };
            let mask = edges[i];
            if mask == 0 {
                continue;
            }
            let move_a = mobile(i);
            let mut project = |neighbor: usize| {
                let move_b = mobile(neighbor);
                let bound = if eligible[i] && eligible[neighbor] {
                    limit
                } else {
                    limit.max((f64::from(original[i]) - f64::from(original[neighbor])).abs())
                };
                let delta = work[neighbor] - work[i];
                let excess = delta.abs() - bound;
                if excess <= 0. {
                    return;
                }
                largest = largest.max(excess);
                let step = excess * delta.signum();
                if move_a && move_b {
                    work[i] += step * 0.5;
                    work[neighbor] -= step * 0.5;
                } else if move_a {
                    work[i] += step;
                } else {
                    work[neighbor] -= step;
                }
            };
            if mask & RIGHT != 0 {
                project(i + 1);
            }
            if mask & NEXT_ROW != 0 {
                project(i + side);
            }
        }
        if largest < 0.1 {
            break;
        }
    }
}

fn neighbors(i:usize,n:usize)->[Option<usize>;4] {
    [if i%n>0 {Some(i-1)}else{None},if i%n+1<n {Some(i+1)}else{None},
     if i>=n {Some(i-n)}else{None},if i+n<n*n {Some(i+n)}else{None}]
}





#[cfg(test)]
mod tests {

    // Previous all-cell traversal, retained as the oracle for the filtered scan.
    fn project_all(
        work: &mut [f64],
        original: &[u16],
        eligible: &[bool],
        core: &[bool],
        side: usize,
        limit: f64,
    ) {
        for pass in 0..96 {
            let mut largest = 0f64;
            for j in 0..work.len() {
                let i = if pass % 2 == 0 { j } else { work.len() - 1 - j };
                for neighbor in [
                    if i % side + 1 < side {
                        Some(i + 1)
                    } else {
                        None
                    },
                    if i + side < work.len() {
                        Some(i + side)
                    } else {
                        None
                    },
                ]
                .into_iter()
                .flatten()
                {
                    let move_a = eligible[i] && !core[i];
                    let move_b = eligible[neighbor] && !core[neighbor];
                    if !move_a && !move_b {
                        continue;
                    }
                    let bound = if eligible[i] && eligible[neighbor] {
                        limit
                    } else {
                        limit.max((f64::from(original[i]) - f64::from(original[neighbor])).abs())
                    };
                    let delta = work[neighbor] - work[i];
                    let excess = delta.abs() - bound;
                    if excess <= 0. {
                        continue;
                    }
                    largest = largest.max(excess);
                    let step = excess * delta.signum();
                    if move_a && move_b {
                        work[i] += step * 0.5;
                        work[neighbor] -= step * 0.5;
                    } else if move_a {
                        work[i] += step;
                    } else {
                        work[neighbor] -= step;
                    }
                }
            }
            if largest < 0.1 {
                break;
            }
        }
    }
    #[test]
    fn projection_matches_dense_reference_on_random_and_boundary_samples() {
        let mut seed = 0x1f12_e0c3u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 8
        };
        for side in [3, 4, 7, 8, 15, 16, 31, 32, 63, 64, 65, 128usize] {
            let count = side * side;
            let original: Vec<_> = (0..count).map(|_| (random() % 65536) as u16).collect();
            for case in 0..8 {
                let mut eligible = vec![true; count];
                let mut core = vec![false; count];
                let mut work = Vec::with_capacity(count);
                for i in 0..count {
                    let edge =
                        i < side || i >= count - side || i % side == 0 || i % side == side - 1;
                    match case {
                        0 => eligible[i] = false,
                        1 => core[i] = true,
                        2 => eligible[i] = edge,
                        3 => core[i] = edge,
                        4 => eligible[i] = i == count - 1,
                        5 => eligible[i] = i == 0,
                        6 => {
                            eligible[i] = random() % 4 != 0;
                            core[i] = eligible[i] && random() % 3 == 0;
                        }
                        _ => {}
                    }
                    work.push((random() % 65536) as f64 + (i % 8) as f64 / 8.);
                }
                let mut reference = work.clone();
                let limit = 0.02 * (8192. / side as f64) * (65535. / 2048.);
                project_all(&mut reference, &original, &eligible, &core, side, limit);
                super::project_slopes(&mut work, &original, &eligible, &core, side, limit);
                for (i, (got, want)) in work.iter().zip(reference).enumerate() {
                    assert_eq!(
                        got.to_bits(),
                        want.to_bits(),
                        "side={side} case={case} cell={i}"
                    );
                }
            }
        }
    }

    #[test]
    fn wave_platform_is_exact_and_cliffs_and_water_are_preserved() {
        let n=128;let raw=65535./2048.;
        let encode=|z:f64|((z+1024.)*raw).round() as u16;
        let mut h=vec![0;n*n];
        for y in 0..n {for x in 0..n {
            h[y*n+x]=encode(if x<88 {-800.+(x as f64/5.).sin()*0.8+(y as f64/7.).sin()*0.3} else {-800.+(x-88) as f64*5.});
        }}
        let original=h.clone();
        super::level_near_flat(&mut h,n,1024.,-870.,raw);
        assert!(h[64*n+16..64*n+64].iter().all(|&v|v==h[64*n+16]));
        for y in 0..n {for x in 104..n {assert_eq!(h[y*n+x],original[y*n+x]);}}
        let mut sea=vec![encode(-871.);n*n];let original=sea.clone();
        super::level_near_flat(&mut sea,n,1024.,-870.,raw);assert_eq!(sea,original);
        let mut invalid=vec![42;9];super::level_near_flat(&mut invalid,3,f64::NAN,-870.,raw);assert_eq!(invalid,vec![42;9]);
    }

    #[test]
    fn circular_basin_levels_with_isotropic_euclidean_rim_instead_of_manhattan_diamond() {
        let n = 128usize;
        let raw = 65535.0 / 2048.0;
        let encode = |z: f64| ((z + 1024.0) * raw).round() as u16;
        let mut h = vec![0u16; n * n];
        for y in 0..n {
            for x in 0..n {
                let r = ((x as f64 - 64.0).hypot(y as f64 - 64.0) * 8.0 - 360.0).max(0.0);
                let ripple = ((x as f64 * 0.35).sin() + (y as f64 * 0.31).cos()) * 0.4;
                let z = if r == 0.0 { -800.0 + ripple } else { -800.0 + r * 0.35 };
                h[y * n + x] = encode(z);
            }
        }
        super::level_near_flat(&mut h, n, 1024.0, -870.0, raw);
        let center = h[64 * n + 64];
        // Both axis and 45-degree diagonal points at equal Euclidean radius (144 m = 18 cells) sit inside the flat core.
        assert_eq!(h[64 * n + (64 + 18)], center);
        assert_eq!(h[(64 + 13) * n + (64 + 13)], center);
    }
}

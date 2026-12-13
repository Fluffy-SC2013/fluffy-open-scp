//! Derived docking paths. Only the switch and main shipping lanes are authored.
use super::{
    map_editor::Draft, map_editor_terrain::raw_per_meter, map_ground_routes::sample_height,
};
use sc_map::transport::{Route, SHIPPING_MAIN, SHIPPING_SHORE};
use std::collections::BTreeMap;
type P = [f32; 3];
const OFFSET: f32 = 32.;

pub(super) fn migrate(mut draft: Draft) -> Draft {
    let legacy = draft.routes.iter().any(|r| r.kind == "shore");
    draft.auto_shore.get_or_insert(legacy);
    draft.routes.retain(|r| r.kind != "shore");
    draft
}

fn distance(a: P, b: P) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn lerp(a: P, b: P, t: f32) -> P {
    std::array::from_fn(|k| a[k] + t * (b[k] - a[k]))
}

// Build a narrow distance band from interpolated shoreline crossings. March
// its 32 m isoline, indexing shared edges so neighbouring cells join exactly.
fn contours(h: &[u16], n: usize, sea: f32, rpm: f32) -> Vec<Vec<P>> {
    let mut field = vec![OFFSET + 16.; h.len()];
    let level = (sea + 1024.) * rpm;
    for i in 0..h.len() {
        let (x, y) = (i % n, i / n);
        let a = h[i] as f32 - level;
        if a >= 0. {
            field[i] = 0.;
        }
        for j in [i + 1, i + n] {
            if j >= h.len() || (j == i + 1 && x + 1 == n) {
                continue;
            }
            let b = h[j] as f32 - level;
            if (a >= 0.) == (b >= 0.) {
                continue;
            }
            let t = a / (a - b);
            let px = x as f32 + if j == i + 1 { t } else { 0. };
            let py = y as f32 + if j == i + n { t } else { 0. };
            for yy in y.saturating_sub(6)..=(y + 7).min(n - 1) {
                for xx in x.saturating_sub(6)..=(x + 7).min(n - 1) {
                    let v = &mut field[yy * n + xx];
                    *v = v.min(8. * (xx as f32 - px).hypot(yy as f32 - py));
                }
            }
        }
    }
    let mut edges = BTreeMap::new();
    let mut points = BTreeMap::new();
    let world = |i: usize| {
        [
            (i % n) as f32 * 8. - n as f32 * 4.,
            (i / n) as f32 * 8. - n as f32 * 4.,
            sea + 7.,
        ]
    };
    for i in 0..h.len() - n {
        if i % n == n - 1 {
            continue;
        }
        let mut hits = [0; 4];
        let mut count = 0;
        for (a, b) in [
            (i, i + 1),
            (i + 1, i + n + 1),
            (i + n, i + n + 1),
            (i, i + n),
        ] {
            if (field[a] > OFFSET) == (field[b] > OFFSET) {
                continue;
            }
            let key = 2 * a + usize::from(b == a + n);
            hits[count] = key;
            count += 1;
            points.entry(key).or_insert_with(|| {
                lerp(
                    world(a),
                    world(b),
                    (OFFSET - field[a]) / (field[b] - field[a]),
                )
            });
        }
        // At a saddle stop both runs instead of cutting across a shoal.
        if count == 2 {
            for (a, b) in [(hits[0], hits[1]), (hits[1], hits[0])] {
                edges.entry(a).or_insert_with(Vec::new).push(b);
            }
        }
    }
    let mut lines = Vec::new();
    let starts: Vec<_> = edges
        .iter()
        .filter(|(_, v)| v.len() == 1)
        .map(|(&k, _)| k)
        .chain(edges.keys().copied())
        .collect();
    for mut key in starts {
        let mut p = Vec::new();
        while let Some(adj) = edges.remove(&key) {
            let v = points[&key];
            if p.last().is_none_or(|&q| distance(q, v) >= 22.) {
                p.push(v)
            }
            let Some(next) = adj.into_iter().find(|k| edges.contains_key(k)) else {
                break;
            };
            key = next;
        }
        if p.len() >= 9 {
            lines.push(p)
        }
    }
    lines
}

// A docking parcel requires dry land on the left and open water on the right.
// Check both sides locally, including around islands and narrow inlets.
fn facing(a: P, b: P, depth: &impl Fn(P) -> f32) -> i8 {
    let len = distance(a, b);
    if len < 1. {
        return 0;
    }
    let (nx, ny) = ((a[1] - b[1]) / len, (b[0] - a[0]) / len);
    let mut sign = 0;
    for i in 0..=8 {
        let p = lerp(a, b, i as f32 / 8.);
        if depth(p) < 1.5 {
            return 0;
        }
        let probe = |s: f32| depth([p[0] + nx * s, p[1] + ny * s, p[2]]);
        let side = if probe(48.) < 0. && probe(-32.) >= 1.5 && probe(-16.) >= 1.5 {
            1
        } else if probe(-48.) < 0. && probe(32.) >= 1.5 && probe(16.) >= 1.5 {
            -1
        } else {
            return 0;
        };
        if sign != 0 && sign != side {
            return 0;
        }
        sign = side;
    }
    sign
}

fn nearest(
    p: &[P],
    routes: &[Route],
    mains: &[usize],
    depth: &impl Fn(P) -> f32,
    limit: f32,
) -> Option<(usize, usize, usize, P)> {
    // Only accept a wet line of sight to a main lane. Never attach across
    // an island or create an isolated docking lane on an inland lake.
    // A shore line can contribute two ends at a direct junction. Reserve
    // both, including for near-coincident points snapped by attach().
    let key = |v: P| v.map(|x| if x == 0. { 0 } else { x.to_bits() });
    let mut degree = BTreeMap::new();
    for route in routes {
        for segment in route.vertices.windows(2) {
            for &v in segment {
                *degree.entry(key(v)).or_insert(0usize) += 1;
            }
        }
    }
    let crowded = |v| degree.get(&key(v)).copied().unwrap_or(0) > 2;
    let mut best = limit;
    let mut chosen = None;
    for &index in mains {
        for (j, seg) in routes[index].vertices.windows(2).enumerate() {
            let (a, b) = (seg[0], seg[1]);
            let (x, y) = (b[0] - a[0], b[1] - a[1]);
            let len2 = x * x + y * y;
            if len2 < 0.01 {
                continue;
            }
            // Move subsequent branches along the main by one fine terrain
            // cell instead of repeatedly joining the same endpoint.
            let margin = 8. / len2.sqrt();
            let lo = if crowded(a) { margin } else { 0. };
            let hi = if crowded(b) { 1. - margin } else { 1. };
            if lo > hi {
                continue;
            }
            for (k, &v) in p.iter().enumerate() {
                let t = (((v[0] - a[0]) * x + (v[1] - a[1]) * y) / len2).clamp(lo, hi);
                let q = if t == 0. {
                    a
                } else if t == 1. {
                    b
                } else {
                    lerp(a, b, t)
                };
                let d = distance(v, q);
                if d > best || (v[2] - q[2]).abs() > 1. || crowded(q) {
                    continue;
                }
                let steps = (d / 4.).ceil().max(1.) as usize;
                if (0..=steps).all(|s| depth(lerp(v, q, s as f32 / steps as f32)) >= 1.5) {
                    best = d;
                    chosen = Some((index, j, k, q));
                }
            }
        }
    }
    chosen
}

// Use the same border-most endpoint as the boat portal. Repair small drafting
// gaps within one Eco cell; a disconnected main must not seed docking parcels.
fn connected_mains(
    d: &Draft,
    routes: &mut Vec<Route>,
    mains: &[usize],
    depth: &impl Fn(P) -> f32,
) -> Vec<usize> {
    let border = |p: P| {
        let half = d.side_meters / 2.;
        let region_d = ((p[0] as f64).abs() - half)
            .abs()
            .min(((p[1] as f64).abs() - half).abs());
        d.cities
            .iter()
            .map(|c| {
                let (w, h) = c.extent();
                let (hw, hh) = (w / 2., h / 2.);
                let lx = (p[0] as f64 - c.x).abs();
                let ly = (p[1] as f64 - c.y).abs();
                let dx = if ly <= hh + 64. {
                    (lx - hw).abs()
                } else {
                    (lx - hw).max(0.).hypot((ly - hh).max(0.))
                };
                let dy = if lx <= hw + 64. {
                    (ly - hh).abs()
                } else {
                    (lx - hw).max(0.).hypot((ly - hh).max(0.))
                };
                dx.min(dy)
            })
            .fold(region_d, f64::min)
    };
    let ends = |r: &Route| [r.vertices[0], *r.vertices.last().unwrap()];
    let &root = mains
        .iter()
        .min_by(|&&a, &&b| {
            let score = |i: usize| {
                ends(&routes[i])
                    .map(border)
                    .into_iter()
                    .fold(f64::INFINITY, f64::min)
            };
            score(a).total_cmp(&score(b))
        })
        .unwrap();
    let mut connected = vec![root];
    loop {
        let before = connected.len();
        for &i in mains {
            if connected.contains(&i) {
                continue;
            }
            if connected.iter().any(|&j| {
                routes[i]
                    .vertices
                    .iter()
                    .any(|v| routes[j].vertices.contains(v))
            }) {
                connected.push(i);
                continue;
            }
            let endpoints = ends(&routes[i]);
            if let Some((j, segment, k, q)) = nearest(&endpoints, routes, &connected, depth, 16.) {
                let main = &mut routes[j].vertices;
                if main[segment] != q && main[segment + 1] != q {
                    main.insert(segment + 1, q);
                }
                if endpoints[k] != q {
                    routes.push(Route {
                        entry_id: SHIPPING_MAIN,
                        vertices: vec![endpoints[k], q],
                    });
                }
                connected.push(i);
            }
        }
        if connected.len() == before {
            return connected;
        }
    }
}

fn attach(mut p: Vec<P>, routes: &mut Vec<Route>, mains: &[usize], depth: &impl Fn(P) -> f32) {
    if p.len() < 9 {
        return;
    }
    let chosen = nearest(&p, routes, mains, depth, f32::INFINITY);
    let Some((index, j, k, q)) = chosen else {
        return;
    };
    let main = &mut routes[index].vertices;
    if q != main[j] && q != main[j + 1] {
        main.insert(j + 1, q);
    }
    if distance(p[k], q) < 0.01 {
        p[k] = q
    } else {
        routes.push(Route {
            entry_id: SHIPPING_MAIN,
            vertices: vec![q, p[k]],
        });
    }
    routes.push(Route {
        entry_id: SHIPPING_SHORE,
        vertices: p,
    });
}

pub(super) fn append(d: &Draft, h: &[u16], routes: &mut Vec<Route>) -> Result<(), String> {
    if d.auto_shore != Some(true) {
        return Ok(());
    }
    let mains: Vec<_> = routes
        .iter()
        .enumerate()
        .filter(|(_, r)| r.entry_id == SHIPPING_MAIN && r.vertices.len() > 1)
        .map(|(i, _)| i)
        .collect();
    if mains.is_empty() {
        return Ok(());
    }
    let n = (d.side_meters / 8.).round() as usize;
    if n < 2 || n * n != h.len() {
        return Err("mapEditor.invalidDraft".into());
    }
    let sea = d.sea_level as f32;
    let depth = |p: P| sea - sample_height(d, h, n, p[0], p[1]);
    let mains = connected_mains(d, routes, &mains, &depth);
    for line in contours(h, n, sea, raw_per_meter(d) as f32) {
        let mut run = Vec::new();
        let mut previous = 0;
        for pair in line.windows(2) {
            let side = facing(pair[0], pair[1], &depth);
            if side != previous {
                if previous < 0 {
                    run.reverse()
                }
                attach(std::mem::take(&mut run), routes, &mains, &depth);
                previous = side;
            }
            if side != 0 {
                if run.is_empty() {
                    run.push(pair[0])
                }
                run.push(pair[1]);
            }
        }
        if previous < 0 {
            run.reverse()
        }
        attach(run, routes, &mains, &depth);
    }
    Ok(())
}

// The encoder uses shared Catmull-Rom tangents. A sharp bend can turn the
// dock normal away from its bank even when both control chords are valid.
// Split at that bend to use endpoint tangents, then recheck both neighbours.
pub(super) fn guard_curves(d: &Draft, h: &[u16], routes: &mut Vec<Route>) {
    let n = (d.side_meters / 8.).round() as usize;
    let depth = |p: P| d.sea_level as f32 - sample_height(d, h, n, p[0], p[1]);
    let mut i = 0;
    while i < routes.len() {
        let v = &routes[i].vertices;
        if routes[i].entry_id != SHIPPING_SHORE || v.len() < 3 {
            i += 1;
            continue;
        }
        let tangent = |k: usize| {
            let a = k.saturating_sub(1);
            let b = (k + 1).min(v.len() - 1);
            let t: P = std::array::from_fn(|j| (v[b][j] - v[a][j]) / (b - a) as f32);
            t
        };
        let bad = (0..v.len() - 1).find(|&k| {
            let (a, b) = (v[k], v[k + 1]);
            let (ta, tb) = (tangent(k), tangent(k + 1));
            let point = |t: f32| -> P {
                let u = 1. - t;
                std::array::from_fn(|j| {
                    a[j] + (b[j] - a[j]) * t * t * (3. - 2. * t) + t * u * (u * ta[j] - t * tb[j])
                })
            };
            (0..12).any(|j| facing(point(j as f32 / 12.), point((j + 1) as f32 / 12.), &depth) != 1)
        });
        if let Some(k) = bad {
            let cut = k.max(1);
            let tail = v[cut..].to_vec();
            routes[i].vertices.truncate(cut + 1);
            routes.push(Route {
                entry_id: SHIPPING_SHORE,
                vertices: tail,
            });
        } else {
            i += 1;
        }
    }
}

// EcoPath requires every junction to be an endpoint of every incident path.
// Work on the transport copy only; the saved main-lane controls stay intact.
pub(super) fn split_junctions(routes: &mut Vec<Route>) {
    let key = |v: &P| v.map(|x| if x == 0. { 0 } else { x.to_bits() });
    let water = |r: &Route| matches!(r.entry_id, SHIPPING_MAIN | SHIPPING_SHORE);
    let mut counts = BTreeMap::new();
    for r in routes.iter().filter(|r| water(r)) {
        for v in &r.vertices {
            *counts.entry(key(v)).or_insert(0usize) += 1;
        }
    }
    for mut r in std::mem::take(routes) {
        if water(&r) {
            for j in (1..r.vertices.len().saturating_sub(1)).rev() {
                if counts[&key(&r.vertices[j])] > 1 {
                    routes.push(Route {
                        entry_id: r.entry_id,
                        vertices: r.vertices[j..].to_vec(),
                    });
                    r.vertices.truncate(j + 1);
                }
            }
        }
        routes.push(r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mod_flow::map_editor::defaults;
    #[test]
    fn many_shores_near_one_endpoint_keep_all_connections() {
        let mut routes = vec![Route {
            entry_id: SHIPPING_MAIN,
            vertices: vec![[0., 0., 0.], [512., 0., 0.]],
        }];
        for i in 1..=14 {
            let shore = (0..9).map(|k| [-(k as f32) - 1., (i * 16) as f32, 0.]).collect();
            attach(shore, &mut routes, &[0], &|_| 10.);
        }
        assert_eq!(routes.len(), 29);
        split_junctions(&mut routes);
        sc_map::transport::encode_paths_smooth(&routes).unwrap();
    }

    #[test]
    #[ignore = "requires a disposable copy of a saved auto-shore project"]
    fn build_saved_shore_project() {
        let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_SHORE_PROJECT").unwrap());
        assert!(root.canonicalize().unwrap().starts_with(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp").canonicalize().unwrap()
        ));
        let ticket = crate::mod_flow::map_project::project_schema(&root).unwrap().unwrap();
        let (tx, _) = std::sync::mpsc::channel();
        let built = crate::mod_flow::map_project::build_saved(&root, &ticket, tx).unwrap();
        assert_eq!(crate::mod_flow::digest(&std::fs::read(&built.path).unwrap()), built.sha256);
        let release = crate::distribution::finalize(&root, &built).unwrap().expect("SCMOD enabled");
        assert_eq!(release["expandedChecks"], sc_map::native_8k::release::CONTRACT);
        crate::distribution::assert_expanded_cache_guard(&root);
    }

    #[test]
    fn joins_one_cell_gaps_but_rejects_disconnected_or_dry_links() {
        let d = defaults(523);
        let line = |a, b| Route {
            entry_id: SHIPPING_MAIN,
            vertices: vec![a, b],
        };
        let lanes = vec![
            line([0., 4096., 0.], [0., 0., 0.]),
            line([15., 2500., 0.], [500., 2500., 0.]),
            line([17., 900., 0.], [500., 900., 0.]),
        ];
        let mut wet = lanes.clone();
        assert_eq!(
            connected_mains(&d, &mut wet, &[0, 1, 2], &|_| 10.),
            vec![0, 1]
        );
        split_junctions(&mut wet);
        sc_map::transport::encode_paths_smooth(&wet).unwrap();
        assert_eq!(
            connected_mains(&d, &mut lanes.clone(), &[0, 1, 2], &|_| 0.),
            vec![0]
        );
    }

    #[test]
    fn automatic_shore_migrates_once_and_can_be_disabled() {
        let mut d = migrate(defaults(523));
        assert_eq!(d.auto_shore, Some(true));
        assert!(d.routes.iter().all(|r| r.kind != "shore"));
        d.auto_shore = Some(false);
        assert_eq!(migrate(d).auto_shore, Some(false));
    }

    #[test]
    fn water_right_on_both_banks_and_islands_with_real_path_encoding() {
        for shape in 0..5 {
            let mut d = defaults(523);
            d.side_meters = 2048.;
            d.auto_shore = Some(true);
            let h: Vec<_> = (0..256 * 256)
                .map(|i| {
                    let x = (i % 256) as f32 * 8. - 1024.;
                    let y = (i / 256) as f32 * 8. - 1024.;
                    let z = match shape {
                        0 => x,
                        1 => -x,
                        2 => y,
                        3 => -y,
                        _ => (512. - x.hypot(y)).min(x.hypot(y) - 200.),
                    };
                    ((154. + z.clamp(-20., 20.)) * 32.) as u16
                })
                .collect();
            let mut routes = vec![Route {
                entry_id: SHIPPING_MAIN,
                vertices: vec![[-800., -800., -863.], [-800., 800., -863.]],
            }];
            if shape == 1 {
                for p in &mut routes[0].vertices {
                    p[0] = 800.;
                }
            }
            if shape == 2 || shape == 3 {
                for p in &mut routes[0].vertices {
                    p.swap(0, 1);
                    if shape == 3 {
                        p[1] = 800.;
                    }
                }
            }
            let original = routes.clone();
            append(&d, &h, &mut routes).unwrap();
            split_junctions(&mut routes);
            guard_curves(&d, &h, &mut routes);
            sc_map::transport::encode_paths_smooth(&routes).unwrap();
            let depth = |p: P| -870. - sample_height(&d, &h, 256, p[0], p[1]);
            let mut count = 0;
            for lane in routes.iter().filter(|r| r.entry_id == SHIPPING_SHORE) {
                for pair in lane.vertices.windows(2) {
                    assert_eq!(facing(pair[0], pair[1], &depth), 1);
                    if shape == 4 {
                        assert!(pair[0][0].hypot(pair[0][1]) > 520.);
                    }
                    count += 1;
                }
            }
            assert!(count > 40, "shape {shape}: {count}");
            let mut empty = Vec::new();
            append(&d, &h, &mut empty).unwrap();
            assert!(empty.is_empty());
            d.auto_shore = Some(false);
            let mut off = original.clone();
            append(&d, &h, &mut off).unwrap();
            assert_eq!(off, original);
        }
    }
}

//! Place the retail 30360939 interchange on a compiled ground highway.
use super::{
    map_editor::Draft,
    map_ground_routes::{CompiledRoute, sample_height},
};
use sc_map::{
    interchange::Placement,
    transport::{HIGHWAY_GROUND, Route},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Exit {
    pub route_id: String,
    pub city_uid: String,
    pub fraction: f32,
    pub side: Side,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    Right,
}

pub fn validate(d: &Draft) -> Result<(), String> {
    if d.highway_exits.len() > 256
        || d.highway_exits.iter().any(|e| {
            !(0.0..=1.0).contains(&e.fraction)
                || !d
                    .routes
                    .iter()
                    .any(|r| r.id == e.route_id && r.kind == "highway" && r.vertices.len() >= 2)
                || !d.cities.iter().any(|c| c.uid == e.city_uid)
        })
    {
        return Err("mapEditor.invalidExit".into());
    }
    Ok(())
}

type Point = [f32; 3];
fn distance(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn length(v: &[Point]) -> f32 {
    v.windows(2).map(|p| distance(p[0], p[1])).sum()
}
fn sample(v: &[Point], mut s: f32) -> Point {
    for w in v.windows(2) {
        let len = distance(w[0], w[1]);
        if len > 0. && s <= len {
            return std::array::from_fn(|i| w[0][i] + (w[1][i] - w[0][i]) * s / len);
        }
        s -= len;
    }
    v[v.len() - 1]
}
const HALF: f32 = 128.;
const RUN: f32 = 160.;

#[derive(Clone, Copy)]
struct Frame {
    center: Point,
    axis: [f32; 2],
}

impl Frame {
    fn at(self, along: f32) -> Point {
        let [x, y, z] = self.center;
        [x + self.axis[0] * along, y + self.axis[1] * along, z]
    }
}

// Keep the authored stations for locating every exit. For the first 32 m the
// carriageway follows the rigid socket exactly. A cubic then matches the grade
// and direction of the original highway at the far end of the transition.
fn approach(v: &[Point], station: f32, frame: Frame, sign: f32, run: f32) -> Vec<Point> {
    let straight = run / 5.;
    let start = frame.at(sign * HALF);
    let a = frame.at(sign * (HALF + straight));
    let end = station + sign * run;
    let b = sample(v, end);
    let step = (run / 8.).min(8.);
    let p = sample(v, end - sign * step);
    let q = sample(v, end + sign * step);
    let scale = (run - straight) / distance(p, q).max(0.001);
    let mut out = vec![start, a];
    for i in 1..=6 {
        let t = i as f32 / 6.;
        let u = 1. - t;
        out.push(std::array::from_fn(|k| {
            let forward = if k == 2 { 0. } else { frame.axis[k] * sign };
            a[k] + (b[k] - a[k]) * t * t * (3. - 2. * t) + forward * (run - straight) * t * u * u
                - (q[k] - p[k]) * scale * t * t * u
        }));
    }
    *out.last_mut().unwrap() = b;
    out
}

struct Layout {
    frames: Vec<Frame>,
    // One more highway section than exits. Gaps are occupied by the model.
    sections: Vec<Vec<Point>>,
}

fn layout(v: &[Point], stations: &[f32]) -> Result<Layout, String> {
    let len = length(v);
    let mut frames = Vec::new();
    let mut from = 0.;
    for &s in stations {
        if s - HALF <= from || s + HALF >= len {
            return Err("mapEditor.exitClearance".into());
        }
        let a = sample(v, s - HALF);
        let b = sample(v, s + HALF);
        let width = distance(a, b);
        if width < 248. {
            return Err("mapEditor.exitClearance".into());
        }
        frames.push(Frame {
            center: sample(v, s),
            axis: [(b[0] - a[0]) / width, (b[1] - a[1]) / width],
        });
        from = s + HALF;
    }
    let mut sections = Vec::new();
    let mut from = 0.;
    for i in 0..=frames.len() {
        let to = stations.get(i).map_or(len, |s| s - HALF);
        // Reserve an untouched middle between nearby junctions and leave
        // bridge, tunnel and route endpoints in their original positions.
        let room = (to - from) / if i > 0 && i < frames.len() { 2. } else { 1. };
        let run = RUN.min(room * 0.9);
        let left = if i > 0 { run } else { 0. };
        let right = if i < frames.len() { run } else { 0. };
        let mut section = if i > 0 {
            approach(v, from, frames[i - 1], 1., run)
        } else {
            vec![v[0]]
        };
        let mut s = 0.;
        for pair in v.windows(2) {
            s += distance(pair[0], pair[1]);
            if s > from + left + 0.01 && s < to - right - 0.01 {
                section.push(pair[1]);
            }
        }
        if i < frames.len() {
            section.extend(approach(v, to, frames[i], -1., run).into_iter().rev());
        } else {
            section.push(v[v.len() - 1]);
        }
        sections.push(section);
        from = to + 2. * HALF;
    }
    Ok(Layout { frames, sections })
}

// Preview and terrain grading use the same centerline as the packaged roads.
// Keep the original polyline for fraction picking and allow incomplete drafts.
pub(super) fn fitted_span(d: &Draft, route: &CompiledRoute, index: usize) -> Option<Vec<Point>> {
    let span = &route.spans[index];
    if span.entry_id != HIGHWAY_GROUND || d.highway_exits.is_empty() {
        return None;
    }
    let total: f32 = route.spans.iter().map(|s| length(&s.vertices)).sum();
    let offset: f32 = route.spans[..index]
        .iter()
        .map(|s| length(&s.vertices))
        .sum();
    let len = length(&span.vertices);
    let mut stations: Vec<_> = d
        .highway_exits
        .iter()
        .filter(|e| e.route_id == route.route.id)
        .map(|e| e.fraction * total - offset)
        .filter(|s| *s >= 0. && *s <= len)
        .collect();
    if stations.is_empty() {
        return None;
    }
    stations.sort_by(f32::total_cmp);
    Some(
        layout(&span.vertices, &stations)
            .ok()?
            .sections
            .into_iter()
            .flatten()
            .collect(),
    )
}

pub fn build(
    d: &Draft,
    compiled: &[CompiledRoute],
    heights: &[u16],
    routes: &mut Vec<Route>,
) -> Result<Vec<Placement>, String> {
    validate(d)?;
    let mut positions = Vec::new();
    for route in compiled {
        let mut exits: Vec<_> = d
            .highway_exits
            .iter()
            .filter(|e| e.route_id == route.route.id)
            .collect();
        if exits.is_empty() {
            continue;
        }
        exits.sort_by(|a, b| a.fraction.total_cmp(&b.fraction));
        let total: f32 = route.spans.iter().map(|s| length(&s.vertices)).sum();
        let mut offset = 0.;
        let mut consumed = 0;
        for span in &route.spans {
            let v = &span.vertices;
            let len = length(v);
            let here: Vec<_> = exits
                .iter()
                .map(|e| (*e, e.fraction * total - offset))
                .filter(|(_, s)| *s >= 0. && *s <= len)
                .collect();
            offset += len;
            if here.is_empty() {
                continue;
            }
            if span.entry_id != HIGHWAY_GROUND {
                return Err("mapEditor.exitNeedsGround".into());
            }
            let index = routes
                .iter()
                .position(|r| {
                    r.entry_id == HIGHWAY_GROUND
                        && r.vertices.len() == v.len()
                        && r.vertices.iter().zip(v).all(|(a, b)| a[..2] == b[..2])
                })
                .ok_or("mapEditor.invalidExit")?;
            let original = routes.remove(index);
            let v = &original.vertices;
            let stations: Vec<_> = here.iter().map(|(_, s)| *s).collect();
            let fit = layout(v, &stations)?;
            let mut sections = fit.sections.into_iter();
            for ((e, _), Frame { center, axis }) in here.into_iter().zip(fit.frames) {
                let sign = if e.side == Side::Left { -1. } else { 1. };
                let x = [sign * axis[0], sign * axis[1]];
                let y = [-x[1], x[0]];
                let point = |dx: f32, dy: f32| {
                    [
                        center[0] + dx * x[0] + dy * y[0],
                        center[1] + dx * x[1] + dy * y[1],
                        center[2],
                    ]
                };
                routes.push(Route {
                    entry_id: HIGHWAY_GROUND,
                    vertices: sections.next().unwrap(),
                });
                let mouth = point(0., -128.);
                let city = d
                    .cities
                    .iter()
                    .find(|c| c.uid == e.city_uid)
                    .ok_or("mapEditor.invalidExit")?;
                let (w, h) = city.extent();
                let mut near = 0f32;
                let mut far = f32::INFINITY;
                for (i, (c, half)) in [
                    (city.x as f32, w as f32 / 2.),
                    (city.y as f32, h as f32 / 2.),
                ]
                .into_iter()
                .enumerate()
                {
                    let dir = -y[i];
                    if dir.abs() < 1e-6 {
                        if (mouth[i] - c).abs() > half {
                            return Err("mapEditor.exitFacesAway".into());
                        }
                    } else {
                        let l = (c - half - mouth[i]) / dir;
                        let r = (c + half - mouth[i]) / dir;
                        near = near.max(l.min(r));
                        far = far.min(l.max(r));
                    }
                }
                let run = if near > 0. { near + 122. } else { 154. };
                if run > far {
                    return Err("mapEditor.exitFacesAway".into());
                }
                let mut end = point(0., -128. - run);
                end[2] = sample_height(
                    d,
                    heights,
                    (heights.len() as f64).sqrt() as usize,
                    end[0],
                    end[1],
                );
                for (p, q) in [
                    (center, point(-128., 0.)),
                    (center, point(128., 0.)),
                    (center, mouth),
                ] {
                    routes.push(Route {
                        entry_id: sc_map::interchange::INTERNAL,
                        vertices: vec![p, q],
                    });
                }
                routes.push(Route {
                    entry_id: sc_map::interchange::CITY_ROAD,
                    vertices: vec![mouth, end],
                });
                positions.push(Placement {
                    city: city.uid.parse().map_err(|_| "mapEditor.invalidCity")?,
                    position: point(0., -88.),
                    rotation: [x[0], x[1], 0., y[0], y[1], 0., 0., 0., 1.],
                });
                consumed += 1;
            }
            routes.push(Route {
                entry_id: HIGHWAY_GROUND,
                vertices: sections.next().unwrap(),
            });
        }
        if consumed != exits.len() {
            return Err("mapEditor.invalidExit".into());
        }
    }
    Ok(positions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mod_flow::{map_editor, map_ground_routes};
    fn check_seams(fit: &Layout) {
        for (i, frame) in fit.frames.iter().enumerate() {
            for (section, sign) in [(&fit.sections[i], -1.), (&fit.sections[i + 1], 1.)] {
                let (a, b) = if sign < 0. {
                    (section[section.len() - 1], section[section.len() - 2])
                } else {
                    (section[0], section[1])
                };
                assert_eq!(a, frame.at(sign * HALF));
                let delta = [b[0] - a[0], b[1] - a[1]];
                assert_eq!(a[2], b[2]);
                assert!((delta[0] * frame.axis[1] - delta[1] * frame.axis[0]).abs() < 0.001);
                assert!(sign * (delta[0] * frame.axis[0] + delta[1] * frame.axis[1]) > 0.);
            }
        }
    }

    #[test]
    fn curved_and_adjacent_exits_keep_the_original_endpoints_and_outer_bends() {
        let mut v: Vec<Point> = (-50..=50)
            .map(|i| {
                let x = i as f32 * 20.;
                [x, x * x / 2400., x / 40.]
            })
            .collect();
        for _ in 0..2 {
            let mid = length(&v) / 2.;
            for stations in [vec![mid], vec![mid - 180., mid + 180.]] {
                let fit = layout(&v, &stations).unwrap();
                check_seams(&fit);
                assert_eq!(fit.sections[0][..20], v[..20]);
                let last = fit.sections.last().unwrap();
                assert_eq!(last[last.len() - 20..], v[v.len() - 20..]);
                for section in fit.sections {
                    assert!(
                        section
                            .windows(2)
                            .all(|p| (p[1][0] - p[0][0]) * (v[1][0] - v[0][0]) > 0.)
                    );
                }
            }
            v.reverse();
        }
    }

    #[test]
    #[ignore = "requires OPENSCP_INTERCHANGE_PROJECT with highway exits"]
    fn saved_interchange_approaches_are_tangent_and_encodable() {
        let root =
            std::path::PathBuf::from(std::env::var_os("OPENSCP_INTERCHANGE_PROJECT").unwrap());
        let manifest =
            serde_json::from_slice(&std::fs::read(root.join("package.json")).unwrap()).unwrap();
        let draft = map_editor::load(&root, &manifest, 1).unwrap();
        assert!(!draft.highway_exits.is_empty());
        let mut heights = super::super::map_editor_terrain::height_field(&root, &draft).unwrap();
        super::super::map_editor_terrain::apply_coastal_freeboard(&draft, &mut heights).unwrap();
        let mut compiled = map_ground_routes::compile(&draft, &heights).unwrap();
        map_ground_routes::roadbed_compiled(&draft, &mut compiled, &mut heights);
        let mut routes = map_ground_routes::transport_routes(&draft, &compiled, &heights).unwrap();
        let exits = build(&draft, &compiled, &heights, &mut routes).unwrap();
        assert_eq!(exits.len(), draft.highway_exits.len());
        let mut checked = 0;
        for socket in routes
            .iter()
            .filter(|r| r.entry_id == sc_map::interchange::INTERNAL)
        {
            let [center, tip] = socket.vertices[..] else {
                panic!()
            };
            for highway in routes.iter().filter(|r| r.entry_id == HIGHWAY_GROUND) {
                let v = &highway.vertices;
                let next = if v[0] == tip {
                    v[1]
                } else if v.last() == Some(&tip) {
                    v[v.len() - 2]
                } else {
                    continue;
                };
                let error = (0..3)
                    .map(|i| (next[i] - tip[i] - (tip[i] - center[i]) * 0.25).abs())
                    .fold(0f32, f32::max);
                println!("socket {tip:?}, 32m alignment error {error} m");
                assert!(error < 0.001);
                checked += 1;
            }
        }
        assert_eq!(checked, 2 * exits.len());
        sc_map::transport::encode_paths(&routes).unwrap();
    }

    #[test]
    fn retail_highway_exit_placement_errors() {
        let mut draft = map_editor::defaults(1);
        let mut highway = draft
            .routes
            .iter()
            .find(|r| r.kind == "highway")
            .unwrap()
            .clone();
        highway.vertices = vec![[-1500., 0., 0.], [1500., 0., 0.]];
        highway.snap_to_ground = Some(false);
        draft.routes = vec![highway.clone()];
        draft.cities[0].size = 2048.;
        draft.cities[0].y = 1300.;
        let heights = [32768; 4];
        let mut compiled = map_ground_routes::compile(&draft, &heights).unwrap();
        let paths = map_ground_routes::transport_routes(&draft, &compiled, &heights).unwrap();
        draft.highway_exits.push(Exit {
            route_id: highway.id,
            city_uid: draft.cities[0].uid.clone(),
            fraction: 0.5,
            side: Side::Right,
        });
        assert_eq!(
            build(&draft, &compiled, &heights, &mut paths.clone())
                .err()
                .as_deref(),
            Some("mapEditor.exitFacesAway")
        );
        draft.highway_exits[0].side = Side::Left;
        draft.highway_exits.push(draft.highway_exits[0].clone());
        assert_eq!(
            build(&draft, &compiled, &heights, &mut paths.clone())
                .err()
                .as_deref(),
            Some("mapEditor.exitClearance")
        );
        draft.highway_exits.pop();
        compiled[0].spans[0].entry_id = sc_map::transport::HIGHWAY_BRIDGE;
        assert_eq!(
            build(&draft, &compiled, &heights, &mut paths.clone())
                .err()
                .as_deref(),
            Some("mapEditor.exitNeedsGround")
        );
    }
}

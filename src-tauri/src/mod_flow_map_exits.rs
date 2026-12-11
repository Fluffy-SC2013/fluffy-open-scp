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
fn slice(v: &[Point], start: f32, end: f32, a: Point, b: Point) -> Vec<Point> {
    let mut out = vec![a];
    let mut s = 0.;
    for w in v.windows(2) {
        s += distance(w[0], w[1]);
        if s > start && s < end {
            out.push(w[1]);
        }
    }
    out.push(b);
    out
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
            let mut from = 0.;
            let mut previous = v[0];
            for (e, s) in here {
                if s - 128. <= from || s + 128. >= len {
                    return Err("mapEditor.exitClearance".into());
                }
                let a = sample(v, s - 128.);
                let b = sample(v, s + 128.);
                let width = distance(a, b);
                if width < 248. {
                    return Err("mapEditor.exitClearance".into());
                }
                let axis = [(b[0] - a[0]) / width, (b[1] - a[1]) / width];
                let center = sample(v, s);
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
                let first = point(-128. * sign, 0.);
                let last = point(128. * sign, 0.);
                routes.push(Route {
                    entry_id: HIGHWAY_GROUND,
                    vertices: slice(v, from, s - 128., previous, first),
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
                previous = last;
                from = s + 128.;
                consumed += 1;
            }
            routes.push(Route {
                entry_id: HIGHWAY_GROUND,
                vertices: slice(v, from, len, previous, v[v.len() - 1]),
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

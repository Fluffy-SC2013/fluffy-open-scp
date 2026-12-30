//! Highway exit placement uses the distance along the selected lane, not vertex index.
use super::*;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};

#[derive(Default)]
pub(super) struct Exits {
    sliders: Vec<Entity<SliderState>>,
    lane: usize,
    resolved: Option<Value>,
}

fn roads(d: &Value) -> impl Iterator<Item = &Value> {
    d["routes"].as_array().into_iter().flatten().filter(|r| {
        r["kind"] == "highway" && r["vertices"].as_array().is_some_and(|v| v.len() >= 2)
    })
}

fn path(d: &Value, e: &Exits) -> Vec<Vec2> {
    let Some(road) = roads(d).nth(e.lane) else {
        return vec![];
    };
    let route = e
        .resolved
        .as_ref()
        .and_then(Value::as_array)
        .and_then(|rows| rows.iter().find(|r| r["id"] == road["id"]))
        .unwrap_or(road);
    route["vertices"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| {
            Vec2::new(
                v[0].as_f64().unwrap_or_default() as f32,
                v[1].as_f64().unwrap_or_default() as f32,
            )
        })
        .collect()
}
fn distance(vertices: &[Vec2]) -> f32 {
    vertices.windows(2).map(|v| v[1].distance(v[0])).sum()
}
pub(crate) fn nearest(vertices: &[Vec2], p: Vec2) -> Option<f32> {
    let mut start = 0.;
    let mut min = f32::INFINITY;
    let mut fraction = None;
    for segment in vertices.windows(2) {
        let a = segment[0];
        let direction = segment[1] - a;
        let length = direction.length();
        if length == 0. {
            continue;
        }
        let t = ((p - a).dot(direction) / direction.length_squared()).clamp(0., 1.);
        let dist = p.distance(a + t * direction);
        if dist < min {
            min = dist;
            fraction = Some(start + t * length);
        }
        start += length;
    }
    fraction.map(|v| (v / start).clamp(0., 1.))
}
fn sample(vertices: &[Vec2], mut distance: f32) -> Vec2 {
    for seg in vertices.windows(2) {
        let length = seg[1].distance(seg[0]);
        if length > 0. && distance <= length {
            return seg[0].lerp(seg[1], (distance / length).clamp(0., 1.));
        }
        distance -= length;
    }
    *vertices.last().unwrap()
}
fn entries(d: &Value) -> &[Value] {
    d["highwayExits"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}
impl Exits {
    pub(super) fn resolve(&mut self, routes: Value) {
        self.resolved = Some(routes);
    }
    pub(super) fn refresh(&mut self, d: &Value, cx: &mut Context<Studio>) {
        self.sliders.clear();
        for (i, entry) in entries(d).iter().enumerate() {
            let value = entry["fraction"].as_f64().unwrap_or_default() as f32;
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(1.)
                    .step(0.001)
                    .default_value(value)
            });
            cx.subscribe(
                &slider,
                move |s, entity, SliderEvent::Change(value): &SliderEvent, cx| {
                    if s.shell.working {
                        return;
                    }
                    if let Some(a) = s.shell.flow.cities.as_mut()
                        && a.exits.sliders.get(i) == Some(&entity)
                    {
                        a.draft["highwayExits"][i]["fraction"] = json!(value.start());
                        a.modified = true;
                        s.saved = false;
                        cx.notify()
                    }
                },
            )
            .detach();
            self.sliders.push(slider);
        }
    }
    pub(super) fn marks(&self, d: &Value) -> Vec<Vec<Vec2>> {
        let vertices = path(d, self);
        let Some(road) = roads(d).nth(self.lane).filter(|_| vertices.len() > 1) else {
            return vec![];
        };
        let size = d["sideMeters"].as_f64().unwrap_or(8192.) as f32;
        let project = |point: Vec2| point / Vec2::new(size, -size) + Vec2::splat(0.5);
        let mut lines = vec![vertices.iter().copied().map(project).collect()];
        let total = distance(&vertices);
        for entry in entries(d).iter().filter(|v| v["routeId"] == road["id"]) {
            let at = total * entry["fraction"].as_f64().unwrap_or_default() as f32;
            let center = sample(&vertices, at);
            let axis =
                (sample(&vertices, at + 128.) - sample(&vertices, at - 128.)).normalize_or_zero();
            let normal = axis.perp() * if entry["side"] == "left" { 1. } else { -1. };
            let mouth = center + normal * 128.;
            let mut tip = 128.;
            if let Some(city) = cities(d).iter().find(|c| c["uid"] == entry["cityUid"]) {
                let n = |key: &str| city[key].as_f64().unwrap_or_default() as f32;
                let mut near = 0f32;
                let mut far = f32::INFINITY;
                for (offset, dim, dir) in [
                    (n("x") - mouth.x, "width", normal.x),
                    (n("y") - mouth.y, "height", normal.y),
                ] {
                    let half = if city[dim].is_number() {
                        n(dim)
                    } else {
                        n("size")
                    } * 0.5;
                    if dir.abs() < 1e-6 {
                        if offset.abs() > half {
                            far = f32::NEG_INFINITY;
                        }
                    } else {
                        let a = (offset - half) / dir;
                        let b = (offset + half) / dir;
                        near = near.max(a.min(b));
                        far = far.min(a.max(b));
                    }
                }
                let run = if near > 0. { near + 122. } else { 154. };
                if run <= far {
                    tip += run;
                }
            }
            let end = center + normal * tip;
            lines.push(
                [
                    center,
                    end,
                    end - axis * 24. - normal * 30.,
                    end,
                    end + axis * 24. - normal * 30.,
                ]
                .map(project)
                .to_vec(),
            );
        }
        lines
    }
}
impl Studio {
    pub(super) fn place_exit(&mut self, uv: Vec2, cx: &mut Context<Self>) {
        if self.shell.working || uv.min_element() < 0. || uv.max_element() > 1. {
            return;
        }
        let a = active(self);
        let d = &mut a.draft;
        if entries(d).len() >= 256 {
            return;
        }
        let side = d["sideMeters"].as_f64().unwrap_or(8192.) as f32;
        let point = (uv - Vec2::splat(0.5)) * Vec2::new(side, -side);
        let Some(fraction) = nearest(&path(d, &a.exits), point) else {
            return;
        };
        let Some(route) = roads(d).nth(a.exits.lane) else {
            return;
        };
        let Some(city) = cities(d).iter().min_by(|a, b| {
            let dist = |c: &Value| {
                Vec2::new(
                    c["x"].as_f64().unwrap_or_default() as f32,
                    c["y"].as_f64().unwrap_or_default() as f32,
                )
                .distance(point)
            };
            dist(a).total_cmp(&dist(b))
        }) else {
            return;
        };
        let entry =
            json!({"routeId":route["id"],"cityUid":city["uid"],"fraction":fraction,"side":"left"});
        if !d["highwayExits"].is_array() {
            d["highwayExits"] = json!([])
        }
        d["highwayExits"].as_array_mut().unwrap().push(entry);
        a.exits.refresh(d, cx);
        a.modified = true;
        self.saved = false;
        cx.notify();
    }
}
pub(super) fn controls(a: &Layout, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut out = scroll("exit-controls")
        .gap_2()
        .child(heading(l.t("高速公路出入口", "Highway exits")));
    let road = roads(&a.draft).nth(a.exits.lane);
    for (i, r) in roads(&a.draft).enumerate() {
        out = out.child(
            item(("exit-route", i), i == a.exits.lane, cx, move |s, _, cx| {
                active(s).exits.lane = i;
                cx.notify()
            })
            .child(r["id"].as_str().unwrap_or_default().to_owned()),
        );
    }
    if let Some(road) = road {
        out=out.child(muted(p,l.t("点击地图沿高速放置出入口。预览草稿可按实际路线校准。","Click the map to place an exit. Preview the draft to align with the resolved route.")));
        for (i, e) in entries(&a.draft)
            .iter()
            .enumerate()
            .filter(|(_, e)| e["routeId"] == road["id"])
        {
            out = out.child(heading(format!(
                "{} {} · {:.1}%",
                l.t("出入口", "Exit"),
                i + 1,
                e["fraction"].as_f64().unwrap_or_default() * 100.
            )));
            if let Some(slider) = a.exits.sliders.get(i) {
                out = out.child(Slider::new(slider));
            }
            let mut choices = row().flex_wrap().flex_none();
            for (j, city) in cities(&a.draft).iter().enumerate() {
                let label = city[l.t("nameZh", "nameEn")]
                    .as_str()
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| city["uid"].as_str().unwrap_or_default())
                    .to_owned();
                choices = choices.child(ctl(
                    ("exit-city", 64 * i + j),
                    label,
                    e["cityUid"] == city["uid"],
                    cx,
                    move |s, _, cx| {
                        s.mutate_map(cx, |a| {
                            a.draft["highwayExits"][i]["cityUid"] =
                                a.draft["cities"][j]["uid"].clone()
                        })
                    },
                ));
            }
            out = out.child(choices);
            let mut actions = row().flex_none();
            for (key, label) in [
                ("left", l.t("左侧", "Left")),
                ("right", l.t("右侧", "Right")),
            ] {
                actions = actions.child(ctl(
                    (key, i),
                    label,
                    e["side"] == key,
                    cx,
                    move |s, _, cx| {
                        s.mutate_map(cx, |a| a.draft["highwayExits"][i]["side"] = json!(key))
                    },
                ));
            }
            out = out.child(actions.child(ctl(
                ("exit-delete", i),
                l.t("移除", "Remove"),
                false,
                cx,
                move |s, _, cx| {
                    if !s.shell.working {
                        s.mutate_map(cx, |a| {
                            a.draft["highwayExits"].as_array_mut().unwrap().remove(i);
                        });
                        let a = active(s);
                        a.exits.refresh(&a.draft, cx);
                    }
                },
            )));
        }
    } else {
        out = out.child(muted(
            p,
            l.t(
                "先在 3D 地形与路网中绘制并保存至少两个高速公路控制点。",
                "Draw and save at least two highway control points in 3D terrain and routes first.",
            ),
        ));
    }
    stack().flex_1().child(out)
}

//! annex.ts sideAnchor, nextLink, evaluateTrial, and NearbyEditor.vue's
//! placement history. Trial coordinates never enter the authored scene.
use super::*;
use std::{cell::Cell, path::Path, rc::Rc};

#[derive(Default)]
pub(super) struct Planner {
    pub(super) open: bool,
    pub(super) thumbs: HashMap<String, Option<annex::thumb::Preview>>,
    pub(super) loading: bool,
    fields: Option<[Entity<InputState>; 2]>,
    pub(super) selected: usize,
    cursor: Vec2,
    size: HashMap<String, Vec2>,
    trials: Vec<Trial>,
}
#[derive(Clone)]
struct Trial {
    row: Value,
    pos: Vec2,
    depth: Option<f32>,
}
fn dim(root: &Path, asset: &str) -> Option<Vec2> {
    let model = workflow::project_model(root, asset).ok()?;
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = -min;
    for point in model.meshes.iter().flat_map(|(mesh, _)| &mesh.positions) {
        let pt = Vec2::new(point[0], point[1]);
        min = min.min(pt);
        max = max.max(pt);
    }
    let size = max - min;
    (size.is_finite() && size.min_element() > 0.).then_some(size)
}
fn inspect(root: PathBuf, asset: String, rows: Vec<Value>) -> HashMap<String, Vec2> {
    let mut out = HashMap::new();
    if let Some(size) = dim(&root, &asset) {
        out.insert(String::new(), size);
    }
    for row in rows {
        let Some(path) = row["model"].as_str() else {
            continue;
        };
        let dir = match row["project"].as_str() {
            None => root.clone(),
            Some(key) if key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit()) => {
                root.join("annexes").join(key)
            }
            _ => continue,
        };
        if let Some(size) = dim(&dir, path) {
            out.insert(path.into(), size);
        }
    }
    out
}
fn radius(item: &Value) -> f32 {
    item["radius"].as_f64().unwrap_or(0.) as f32
}
fn limit(item: &Value) -> usize {
    item["limit"].as_u64().unwrap_or_default() as usize
}
fn count(item: &Value, trials: &[Trial]) -> usize {
    trials
        .iter()
        .filter(|point| point.row["slot"] == item["slot"])
        .count()
}
impl Planner {
    fn current(&self, rows: &[Value]) -> Vec<Trial> {
        let mut keep = vec![];
        let mut broken = false;
        for pt in &self.trials {
            let row = rows.iter().find(|row| row["slot"] == pt.row["slot"]);
            let linked = pt.depth.is_some();
            if let Some(item) = row
                && item["model"] == pt.row["model"]
                && item["mode"] == pt.row["mode"]
                && (!linked
                    || !broken && radius(item) == radius(&pt.row) && limit(item) == limit(&pt.row))
                && pt.pos.length() <= radius(item)
                && count(item, &keep) < limit(item)
            {
                keep.push(pt.clone());
            } else if linked {
                broken = true;
            }
        }
        keep
    }
    fn candidate(&self, item: &Value, trials: &[Trial]) -> Option<Trial> {
        let mode = item["mode"].as_str().unwrap_or("nearby");
        let mut point = Trial {
            row: item.clone(),
            pos: self.cursor,
            depth: None,
        };
        if mode != "nearby" {
            let size = self.size.get(item["model"].as_str()?)?;
            let host = self.size.get("")?;
            if mode == "adjacent" {
                let (y, depth) = trials
                    .iter()
                    .rev()
                    .find_map(|p| Some((p.pos.y, p.depth?)))
                    .unwrap_or((0., host.y));
                point.depth = Some(size.y);
                point.pos = Vec2::new(0., y + (depth + size.y) / 2.);
            } else {
                point.pos = Vec2::new(
                    (host.x + size.x) / 2. * if mode == "left" { -1. } else { 1. },
                    0.,
                );
            }
        }
        Some(point)
    }
}
#[derive(PartialEq, Debug)]
enum Verdict {
    Full,
    Outside,
    WrongSide,
    Occupied,
    Inside,
}
fn evaluate(item: &Value, trials: &[Trial], candidate: Option<&Trial>) -> Verdict {
    if count(item, trials) >= limit(item) {
        return Verdict::Full;
    }
    let Some(pt) = candidate else {
        return Verdict::WrongSide;
    };
    if pt.pos.length() > radius(item) {
        Verdict::Outside
    } else if pt.pos == Vec2::ZERO || trials.iter().any(|t| t.pos == pt.pos) {
        Verdict::Occupied
    } else {
        Verdict::Inside
    }
}
fn undo(trials: &mut Vec<Trial>, item: &Value) {
    if let Some(last) = trials.iter().rposition(|pt| pt.row["slot"] == item["slot"]) {
        if trials.remove(last).depth.is_some() {
            let mut i = 0;
            trials.retain(|pt| {
                i += 1;
                i <= last || pt.depth.is_none()
            });
        }
    }
}
pub(super) fn toggle(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> impl IntoElement {
    let l = p.language;
    let open = b.assets.planner.open;
    ctl(
        "trial-toggle",
        if open {
            l.t("附楼管理", "Manage")
        } else {
            l.t("连接试摆", "Try placement")
        },
        open,
        cx,
        move |s, _, cx| {
            if open {
                return s.edit_behavior(cx, |b, _| b.assets.planner.open = false);
            }
            let Some(b) = s.shell.flow.behavior.as_ref() else {
                return;
            };
            let Some(root) = b.base.path.parent().map(Path::to_path_buf) else {
                return;
            };
            let data = &b.draft.data;
            let asset = data["assetPath"]
                .as_str()
                .or_else(|| data["nativeLotm"].as_str())
                .unwrap_or_default()
                .to_string();
            let rows = array(&data["nearbyDraft"]).to_vec();
            let project = b.project.clone();
            s.read_service(
                cx,
                move |_| Ok(inspect(root, asset, rows)),
                move |s, dims, cx| {
                    s.edit_behavior(cx, |b, _| {
                        if project == b.project {
                            let plan = &mut b.assets.planner;
                            plan.trials = plan.current(array(&b.draft.data["nearbyDraft"]));
                            plan.size = dims;
                            plan.open = true;
                        }
                    })
                },
            )
        },
    )
    .debug_selector(|| "trial-toggle".into())
}
fn board(
    points: Vec<Vec2>,
    at: Vec2,
    radius: f32,
    extent: f32,
    locked: bool,
    ok: bool,
    p: Palette,
    cx: &Context<Studio>,
) -> impl IntoElement {
    let dims = Rc::new(Cell::new((Vec2::ZERO, 0f32)));
    let bounds = dims.clone();
    let surface = canvas(
        |_, _, _| (),
        move |area, _, w, _| {
            let wh = Vec2::new(area.size.width.into(), area.size.height.into());
            let center = Vec2::new(area.origin.x.into(), area.origin.y.into()) + wh * 0.5;
            let scale = wh.min_element() / (2. * extent);
            dims.set((center, scale));
            let screen = |v: Vec2| center + Vec2::new(v.x, -v.y) * scale;
            let mut paint = |c: Vec2, size: Vec2, color: u32| {
                let corner = c - size * 0.5;
                w.paint_quad(fill(
                    Bounds::new(
                        point(px(corner.x), px(corner.y)),
                        gpui::size(px(size.x), px(size.y)),
                    ),
                    rgb(color),
                ));
            };
            paint(center, Vec2::new(wh.x, 1.), p.active);
            paint(center, Vec2::new(1., wh.y), p.active);
            for i in 0..144 {
                paint(
                    screen(Vec2::from_angle(i as f32 * std::f32::consts::TAU / 144.) * radius),
                    Vec2::splat(1.5),
                    p.brand,
                );
            }
            paint(center, Vec2::splat(10.), p.brand);
            for pos in points {
                paint(screen(pos), Vec2::splat(7.), 0xfec44f);
            }
            for i in 0..32 {
                paint(
                    screen(at) + Vec2::from_angle(i as f32 * std::f32::consts::TAU / 32.) * 8.,
                    Vec2::splat(2.),
                    if ok { p.brand } else { p.danger },
                );
            }
        },
    )
    .size_full();
    div()
        .id("trial-map")
        .debug_selector(|| "trial-map".into())
        .h(px(280.))
        .flex_none()
        .w_full()
        .bg(rgb(p.bg))
        .child(surface)
        .on_click(cx.listener(move |s, e: &ClickEvent, _, cx| {
            let (center, scale) = bounds.get();
            if locked || scale <= 0. {
                return;
            }
            let pos = (Vec2::new(e.position().x.into(), e.position().y.into()) - center) / scale;
            s.edit_behavior(cx, |b, _| {
                b.assets.planner.fields = None;
                b.assets.planner.cursor = Vec2::new(pos.x, -pos.y).round()
            })
        }))
}
pub(super) fn draw(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let rows = array(&b.draft.data["nearbyDraft"]);
    let l = p.language;
    let plan = &b.assets.planner;
    let idx = plan.selected.min(rows.len() - 1);
    let item = &rows[idx];
    let trials = plan.current(rows);
    let point = plan.candidate(item, &trials);
    let at = point.as_ref().map_or(Vec2::ZERO, |pt| pt.pos);
    let verdict = evaluate(item, &trials, point.as_ref());
    let locked = item["mode"].as_str().is_some_and(|mode| mode != "nearby");
    let mut bar = row().flex_wrap();
    for (i, r) in rows.iter().enumerate() {
        bar = bar.child(ctl(
            ("trial-slot", i),
            format!(
                "{}  {}/{}",
                r["name"].as_str().unwrap_or_default(),
                count(r, &trials),
                limit(r)
            ),
            i == idx,
            cx,
            move |s, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    b.assets.planner.selected = i;
                    b.assets.planner.fields = None;
                    b.assets.planner.cursor = Vec2::ZERO;
                })
            },
        ));
    }
    let reason = match verdict {
        Verdict::Full => l.t("已达上限", "Limit reached"),
        Verdict::Outside => l.t("超出半径", "Out of range"),
        Verdict::Occupied => l.t("位置已占用", "Occupied"),
        Verdict::WrongSide => l.t("无法读取连接尺寸", "Missing connection dimensions"),
        Verdict::Inside => l.t("可放置", "Available"),
    };
    let mut actions = row().flex_wrap();
    if !locked {
        if let Some(fields) = &plan.fields {
            for (name, field) in ["X (m)", "Y (m)"].into_iter().zip(fields) {
                actions = actions
                    .child(muted(p, name))
                    .child(div().w(px(94.)).child(Input::new(field)));
            }
            actions = actions.child(
                ctl(
                    "trial-enter",
                    l.t("应用", "Apply"),
                    true,
                    cx,
                    |s, _, cx| {
                        let Some(fields) = s
                            .shell
                            .flow
                            .behavior
                            .as_ref()
                            .and_then(|b| b.assets.planner.fields.as_ref())
                        else {
                            return;
                        };
                        let [Some(x), Some(y)] = fields.each_ref().map(|f| {
                            val(f, cx)
                                .trim()
                                .parse::<f32>()
                                .ok()
                                .filter(|v| v.is_finite())
                        }) else {
                            s.failed = Some(
                                s.language
                                    .t("请填写有效的坐标。", "Enter valid coordinates.")
                                    .to_string(),
                            );
                            cx.notify();
                            return;
                        };
                        s.edit_behavior(cx, |b, _| {
                            b.assets.planner.cursor = Vec2::new(x, y);
                            b.assets.planner.fields = None;
                        })
                    },
                )
                .debug_selector(|| "trial-enter".into()),
            );
        } else {
            actions = actions.child(
                ctl(
                    "trial-edit",
                    l.t("编辑坐标", "Edit coordinates"),
                    false,
                    cx,
                    move |s, w, cx| {
                        let fields = at.to_array().map(|v| field(w, cx, v.to_string()));
                        fields[0].update(cx, |input, cx| input.focus(w, cx));
                        s.edit_behavior(cx, |b, _| b.assets.planner.fields = Some(fields));
                    },
                )
                .debug_selector(|| "trial-edit".into()),
            );
        }
    }
    if verdict == Verdict::Inside && (locked || plan.fields.is_none()) {
        actions = actions.child(
            ctl(
                "trial-place",
                l.t("试摆", "Place"),
                true,
                cx,
                |s, _, cx| {
                    s.edit_behavior(cx, |b, _| {
                        let plan = &mut b.assets.planner;
                        let rows = array(&b.draft.data["nearbyDraft"]);
                        let Some(item) = rows.get(plan.selected).or_else(|| rows.last()) else {
                            return;
                        };
                        plan.trials = plan.current(rows);
                        let next = plan.candidate(item, &plan.trials);
                        if evaluate(item, &plan.trials, next.as_ref()) == Verdict::Inside {
                            plan.trials.push(next.unwrap())
                        }
                    })
                },
            )
            .debug_selector(|| "trial-place".into()),
        );
    }
    let id = item.clone();
    actions = actions
        .child(ctl(
            "trial-undo",
            l.t("撤回", "Undo"),
            false,
            cx,
            move |s, _, cx| s.edit_behavior(cx, |b, _| undo(&mut b.assets.planner.trials, &id)),
        ))
        .child(ctl(
            "trial-clear",
            l.t("清空", "Clear"),
            false,
            cx,
            |s, _, cx| s.edit_behavior(cx, |b, _| b.assets.planner.trials.clear()),
        ))
        .child(ctl(
            "trial-radius",
            l.t("统一半径", "Apply radius to all"),
            false,
            cx,
            move |s, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    b.mutate(|d| {
                        if let Some(rows) = d.data["nearbyDraft"].as_array_mut()
                            && let Some(radius) = rows.get(idx).map(|item| item["radius"].clone())
                        {
                            for item in rows {
                                item["radius"] = radius.clone();
                            }
                        }
                    })
                })
            },
        ));
    let extent = rows.iter().map(radius).fold(1f32, f32::max) * 1.15;
    let mut card = panel(p)
        .flex_none()
        .child(bar)
        .child(muted(
            p,
            if locked {
                l.t(
                    "连接点自动对齐。试摆不写入项目。",
                    "Anchors snap automatically. Trials are not saved.",
                )
            } else {
                l.t(
                    "点击图中位置试摆。试摆不写入项目。",
                    "Click a position on the map. Trials are not saved.",
                )
            },
        ))
        .child(board(
            trials.iter().map(|pt| pt.pos).collect(),
            at,
            radius(item),
            extent,
            locked,
            verdict == Verdict::Inside,
            p,
            cx,
        ))
        .child(muted(
            p,
            format!(
                "X {:.2} · Y {:.2} · {:.1} m / {} m · {reason}",
                at.x,
                at.y,
                at.length(),
                radius(item)
            ),
        ))
        .child(actions);
    for point in &trials {
        card = card.child(muted(
            p,
            format!(
                "{} · X {:.2} · Y {:.2}",
                point.row["name"].as_str().unwrap_or_default(),
                point.pos.x,
                point.pos.y
            ),
        ));
    }
    card
}
#[cfg(test)]
mod tests {
    use super::{Planner, Vec2, Verdict, evaluate, json, undo};
    #[test]
    fn studio_annex_sides_chain_undo_radius_and_occupancy() {
        let mut p = Planner::default();
        p.size.insert("".into(), Vec2::new(20., 30.));
        p.size.insert("a".into(), Vec2::new(8., 12.));
        p.size.insert("b".into(), Vec2::new(10., 5.));
        let mut a = json!({"mode":"adjacent","slot":0,"model":"a","radius":100,"limit":2});
        let mut b = json!({"mode":"adjacent","slot":1,"model":"b","radius":100,"limit":1});
        let first = p.candidate(&a, &[]).unwrap();
        assert_eq!(first.pos, Vec2::new(0., 21.));
        p.trials.push(first);
        let second = p.candidate(&b, &p.trials).unwrap();
        assert_eq!(second.pos, Vec2::new(0., 29.5));
        p.trials.push(second);
        assert_eq!(evaluate(&b, &p.trials, None), Verdict::Full);
        a["radius"] = json!(50);
        assert!(p.current(&[a.clone(), b.clone()]).is_empty());
        undo(&mut p.trials, &a);
        assert!(p.trials.is_empty());
        a["mode"] = json!("left");
        b["mode"] = json!("right");
        assert_eq!(p.candidate(&a, &[]).unwrap().pos.x, -14.);
        assert_eq!(p.candidate(&b, &[]).unwrap().pos.x, 15.);
        a["radius"] = json!(10);
        assert_eq!(
            evaluate(&a, &[], p.candidate(&a, &[]).as_ref()),
            Verdict::Outside
        );
        a["mode"] = json!("nearby");
        assert_eq!(
            evaluate(&a, &[], p.candidate(&a, &[]).as_ref()),
            Verdict::Occupied
        );
        p.cursor = Vec2::new(6., 8.);
        assert_eq!(
            evaluate(&a, &[], p.candidate(&a, &[]).as_ref()),
            Verdict::Inside
        );
    }
}

#[cfg(all(test, feature = "overview-tests"))]
pub(super) fn check_coordinates(view: &gpui::Entity<Studio>, cx: &mut gpui::VisualTestContext) {
    fn click(cx: &mut gpui::VisualTestContext, id: &'static str) {
        let bounds = cx.debug_bounds(id).expect(id);
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    }
    let prev = cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let b = s.shell.flow.behavior.as_mut().unwrap();
            let prev = b.draft.data.clone();
            b.draft.data["source"] = json!("lotm");
            b.draft.data["nearbyDraft"] =
                json!([{"name":"Annex","mode":"nearby","slot":0,"radius":100,"limit":2}]);
            cx.notify();
            prev
        })
    });
    cx.run_until_parked();
    click(cx, "asset-attached-annex");
    click(cx, "trial-toggle");
    click(cx, "trial-edit");
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            let fields = s
                .shell
                .flow
                .behavior
                .as_ref()
                .unwrap()
                .assets
                .planner
                .fields
                .clone()
                .unwrap();
            for (field, v) in fields.iter().zip(["20", "-12"]) {
                field.update(cx, |input, cx| input.set_value(v, w, cx));
            }
        })
    });
    cx.run_until_parked();
    click(cx, "trial-enter");
    click(cx, "trial-place");
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let b = s.shell.flow.behavior.as_mut().unwrap();
            let plan = &mut b.assets.planner;
            assert_eq!(plan.trials[0].pos, Vec2::new(20., -12.));
            assert_eq!(b.draft.data["nearbyDraft"][0]["slot"], 0);
            *plan = Planner::default();
            b.draft.data = prev;
            cx.notify()
        })
    });
    cx.run_until_parked();
}

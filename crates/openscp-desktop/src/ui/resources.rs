//! GPUI city resource editor for terrain templates, local saves and EGB files.
use super::*;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
use sc_properties::region_map::{self, RegionSummary};
use serde_json::{Value, json};
use service::resources::{self, Brush, Document, POLLUTION, WIND};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
#[path = "map_resource_overview.rs"]
mod overview;
#[path = "resource_tiles.rs"]
mod tiles;
use tiles::Tiles;
const LAYERS: [(u32, &str, &str, u32); 7] = [
    (0xd779c976, "煤炭", "Coal", 0xbba99a),
    (0xd74af22b, "矿石", "Ore", 0xe9ba68),
    (0x76d10ff2, "石油", "Oil", 0xa39ae3),
    (0x0f92dc56, "地下水", "Water table", 0x69adeb),
    (WIND, "风向", "Wind", 0x73cdd0),
    (0x1d716f2e, "辐射", "Radiation", 0x8fc377),
    (POLLUTION, "土地污染", "Ground pollution", 0xcc92ca),
];
#[derive(Default, Clone, Copy, PartialEq)]
pub(super) enum Mode {
    #[default]
    Inspect,
    Paint,
    Erase,
}
#[derive(Default)]
pub(super) struct Fields {
    project: String,
    pub doc: Option<Document>,
    pub modified: bool,
    package: Option<PathBuf>,
    loaded: Vec<PathBuf>,
    choosing: bool,
    advanced: bool,
    overview: Option<overview::Summary>,
    pub(super) terrain: Option<Box<studio_tools::region::ResourcePreview>>,
    save_directory: Option<PathBuf>,
    regions: Vec<RegionSummary>,
    city: usize,
    pub(super) layer: usize,
    mode: Mode,
    cursor: Vec2,
    gesture: Option<usize>,
    last: Option<Vec2>,
    controls: Vec<Entity<SliderState>>,
    bounds: Rc<Cell<(Vec2, f32)>>,
    gesture_bounds: Option<(Vec2, f32)>,
    tiles: Rc<RefCell<Tiles>>,
}
fn error(e: String, l: Locale) -> CommandError {
    let message = match e.as_str() {
        "resource.changed" | "Map source changed on disk" => l.t(
            "地图源文件已改变，无法应用之前的笔划。",
            "The map source changed. Saved strokes cannot be applied.",
        ),
        "The map resource schema changed on disk" => l.t(
            "项目已在外部修改，请重新加载。",
            "The resource project changed externally. Reload to continue.",
        ),
        "resource.limit" => l.t(
            "已达到项目的笔划或单元格上限。",
            "The stroke or cell limit was reached.",
        ),
        _ => l.t("无法编辑地图资源", "Cannot edit map resources"),
    };
    support::invalid(format!("{message} · {e}"))
}
fn world(bounds: [f64; 4], pos: Vec2) -> [f64; 2] {
    let [x0, y0, x1, y1] = bounds;
    [
        x0 + (x1 - x0) * f64::from(pos.x),
        y0 + (y1 - y0) * f64::from(pos.y),
    ]
}
// Interpolate only pointer drags. Explicit keyboard stamps and wind arrows
// always represent exactly one edit.
fn drag_steps(bounds: [f64; 4], from: Vec2, to: Vec2, radius: f64) -> usize {
    let a = world(bounds, from);
    let b = world(bounds, to);
    let distance = (a[0] - b[0]).hypot(a[1] - b[1]);
    // Keep small deposits connected when event delivery is coalesced.
    ((distance / radius).ceil() as usize).clamp(1, 4096)
}
impl Fields {
    pub fn release(&mut self, cx: &mut Context<Studio>) {
        if let Some(mut terrain) = self.terrain.take() {
            terrain.release(cx);
        }
        self.release_tiles(cx);
    }
    fn release_tiles(&mut self, cx: &mut Context<Studio>) {
        let images = self.tiles.borrow_mut().release();
        if !images.is_empty() {
            cx.defer(move |cx| {
                for image in images {
                    cx.drop_image(image, None)
                }
            })
        }
    }
    pub(super) fn install(&mut self, doc: Document, changed: bool, cx: &mut Context<Studio>) {
        self.release(cx);
        self.doc = Some(doc);
        self.choosing = false;
        self.overview = None;
        self.modified = changed;
        self.regions.clear();
        self.package = None;
        self.save_directory = None;
        self.controls.clear();
        self.set_layer(0, 0, cx)
    }
    fn available(&self, city: usize, i: usize) -> bool {
        self.doc
            .as_ref()
            .and_then(|v| v.sites.get(city))
            .is_some_and(|s| {
                if LAYERS[i].0 == WIND {
                    s.wind.is_some()
                } else {
                    s.grids.iter().any(|m| m.id == LAYERS[i].0)
                }
            })
    }
    fn set_layer(&mut self, city: usize, i: usize, cx: &mut Context<Studio>) {
        let Some(d) = &self.doc else { return };
        if city >= d.sites.len() {
            return;
        }
        self.city = city;
        self.layer = if self.available(city, i) {
            i
        } else {
            (0..LAYERS.len())
                .find(|&j| self.available(city, j))
                .unwrap_or(0)
        };
        self.mode = Mode::Inspect;
        self.gesture = None;
        self.last = None;
        self.cursor = Vec2::splat(0.5);
        let wind = d.sites[city].wind.unwrap_or_default() as f32;
        let radius = self.control(0, cx).unwrap_or(48.);
        let value = self.control(1, cx).unwrap_or(32768.);
        self.controls.clear();
        for (min, max, step, initial) in [
            (8., 512., 8., radius),
            (1., 65534., 1., value),
            (0., 359., 1., wind),
        ] {
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(min)
                    .max(max)
                    .step(step)
                    .default_value(initial)
            });
            cx.subscribe(&slider, |_, _, _: &SliderEvent, cx| cx.notify())
                .detach();
            self.controls.push(slider)
        }
        let size = d.sites[city]
            .grids
            .iter()
            .find(|m| m.id == LAYERS[self.layer].0)
            .map(|m| m.size);
        self.release_tiles(cx);
        if let Some(side) = size {
            self.tiles = Rc::new(RefCell::new(Tiles::new(side)))
        }
        cx.notify()
    }
    fn control(&self, i: usize, cx: &App) -> Option<f32> {
        self.controls.get(i).map(|v| v.read(cx).value().start())
    }
    fn invalidate(&mut self, cx: &mut Context<Studio>) {
        let Some(doc) = &mut self.doc else { return };
        let mut tiles = self.tiles.borrow_mut();
        for patch in doc.drain_changes() {
            if let Some(v) = self.terrain.as_mut() {
                v.invalidate(patch.site, patch.layer);
            }
            if patch.site == self.city && patch.layer == LAYERS[self.layer].0 {
                tiles.invalidate(patch)
            }
        }
        cx.notify()
    }
    fn pointer(&self, point: Point<Pixels>) -> Option<Vec2> {
        // The first dab reveals Undo and may reflow the toolbar. Keep the
        // same transform for the entire pointer gesture, including mouse-up.
        let (origin, side) = self
            .gesture
            .and(self.gesture_bounds)
            .unwrap_or_else(|| self.bounds.get());
        let v = (xy(point) - origin) / side;
        (side > 0. && v.min_element() >= 0. && v.max_element() < 1.).then_some(v)
    }
}
impl Studio {
    pub(super) fn load_fields(&mut self, project: String, cx: &mut Context<Self>) {
        let l = self.language;
        self.service(
            cx,
            move |a| {
                let loaded = overview::terrain_sources(a, None).unwrap_or_default();
                resources::open(a, &project)
                    .map(|doc| (project, doc, loaded))
                    .map_err(|e| error(e, l))
            },
            |s, (project, doc, loaded), cx| {
                let fields = &mut s.shell.flow.fields;
                fields.release(cx);
                *fields = Fields {
                    project,
                    loaded,
                    ..Default::default()
                };
                if let Some(doc) = doc {
                    fields.install(doc, false, cx);
                    let id = LAYERS[fields.layer].0;
                    s.preview_resource_map(id, cx);
                }
            },
        )
    }
    pub(super) fn source_fields(&mut self, source: Value, cx: &mut Context<Self>) {
        let f = &self.shell.flow.fields;
        if f.modified || self.shell.working {
            return;
        }
        let l = self.language;
        let revision = f.doc.as_ref().and_then(|d| d.revision.clone());
        self.service(
            cx,
            move |_| Document::new(source, revision).map_err(|e| error(e, l)),
            |s, d, cx| {
                s.shell.flow.fields.install(d, true, cx);
                let id = LAYERS[s.shell.flow.fields.layer].0;
                s.preview_resource_map(id, cx);
            },
        )
    }
    fn pick_field_path(&mut self, pick: usize, cx: &mut Context<Self>) {
        let l = self.language;
        let project = self.shell.flow.fields.project.clone();
        let title = match pick {
            0 => l.t("选择地区地形包", "Choose a terrain package"),
            1 => l.t("选择区域存档目录", "Choose a region save folder"),
            3 => l.t("选择游戏目录", "Select game directory"),
            _ => l.t("打开 EGB 快照", "Open an EGB snapshot"),
        };
        let q = cx.prompt_for_paths(PathPromptOptions {
            files: pick != 1 && pick != 3,
            directories: pick == 1 || pick == 3,
            multiple: false,
            prompt: Some(title.into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut files))) = q.await
                && let Some(file) = files.pop()
            {
                let _ = this.update(cx, |s, cx| {
                    let f = &mut s.shell.flow.fields;
                    if f.project != project || s.shell.working || f.modified {
                        return;
                    }
                    match pick {
                        0 => s.list_terrain(file, cx),
                        3 => s.service(
                            cx,
                            move |app| overview::terrain_sources(app, Some(file)),
                            |s, loaded, _| s.shell.flow.fields.loaded = loaded,
                        ),
                        1 => {
                            f.save_directory = Some(file);
                            cx.notify()
                        }
                        _ => {
                            s.source_fields(json!({"packagePath":"","group":"","egbFile":file}), cx)
                        }
                    }
                });
            }
        })
        .detach()
    }
    pub(super) fn save_fields(&mut self, cx: &mut Context<Self>) {
        let f = &self.shell.flow.fields;
        let Some(doc) = &f.doc else { return };
        if !f.modified || self.shell.working {
            return;
        }
        let (schema, revision, project) = (doc.snapshot(), doc.revision.clone(), f.project.clone());
        let l = self.language;
        self.service(
            cx,
            move |a| resources::commit(a, &project, schema, revision).map_err(|e| error(e, l)),
            |s, revision, _| {
                let f = &mut s.shell.flow.fields;
                f.doc.as_mut().unwrap().revision = Some(revision);
                f.modified = false;
                s.saved = true
            },
        )
    }
    pub(super) fn stamp_region(
        &mut self,
        site: usize,
        pos: Vec2,
        begin: bool,
        cx: &mut Context<Self>,
    ) {
        let f = &mut self.shell.flow.fields;
        if f.city != site {
            if !begin || !f.available(site, f.layer) {
                return;
            }
            let mode = f.mode;
            let layer = f.layer;
            self.choose_grid(site, layer, mode, cx);
        }
        if begin {
            self.field_stamp(pos, true, cx)
        } else {
            self.drag_field(pos, cx)
        }
    }
    pub(super) fn finish_region_stroke(&mut self) {
        let f = &mut self.shell.flow.fields;
        f.gesture = None;
        f.last = None;
    }
    fn drag_field(&mut self, pos: Vec2, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let f = &self.shell.flow.fields;
        if f.gesture.is_some()
            && LAYERS[f.layer].0 != WIND
            && let (Some(from), Some(doc), Some(radius)) = (f.last, &f.doc, f.control(0, cx))
        {
            let steps = drag_steps(doc.sites[f.city].bounds, from, pos, f64::from(radius));
            for i in 1..steps {
                self.field_stamp(from.lerp(pos, i as f32 / steps as f32), false, cx);
                if self.shell.flow.fields.gesture.is_none() {
                    return;
                }
            }
        }
        self.field_stamp(pos, false, cx)
    }
    pub(super) fn field_stamp(&mut self, pos: Vec2, begin: bool, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let f = &mut self.shell.flow.fields;
        f.cursor = pos;
        cx.notify();
        let layer = LAYERS[f.layer].0;
        if f.mode == Mode::Inspect || !f.available(f.city, f.layer) || (!begin && layer == WIND) {
            return;
        }
        let radius = if layer == WIND {
            0.
        } else {
            f.control(0, cx).unwrap() as f64
        };
        let value = if layer == WIND {
            f.control(2, cx).unwrap() as i32
        } else if f.mode == Mode::Erase || layer == POLLUTION {
            0
        } else {
            f.control(1, cx).unwrap() as i32
        };
        let Some(d) = &mut f.doc else { return };
        if begin {
            f.gesture = Some(d.count());
            f.last = None
        }
        let Some(gesture) = f.gesture else { return };
        let site = &d.sites[f.city];
        let center = world(site.bounds, pos);
        if f.last.is_some_and(|v| {
            let last = world(site.bounds, v);
            (last[0] - center[0]).hypot(last[1] - center[1]) < (radius * 0.14).max(0.25)
        }) {
            return;
        }
        let brush = Brush {
            site: f.city,
            layer,
            center,
            radius,
            value,
        };
        if let Err(e) = d.stamp(brush, gesture) {
            self.failed = Some(error_text(error(e, self.language)));
            f.gesture = None;
            return;
        }
        f.modified = true;
        f.last = Some(pos);
        self.saved = false;
        self.failed = None;
        f.invalidate(cx)
    }
    pub(super) fn field_history(&mut self, redo: bool, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let f = &mut self.shell.flow.fields;
        let Some(doc) = &mut f.doc else { return };
        if redo {
            if !doc.can_redo() {
                return;
            }
            if let Err(e) = doc.redo() {
                self.failed = Some(e);
                cx.notify();
                return;
            }
        } else if doc.count() > 0 {
            doc.undo()
        } else {
            return;
        }
        f.gesture = None;
        f.modified = true;
        self.saved = false;
        f.invalidate(cx)
    }
}

fn point_at(pos: Vec2) -> Point<Pixels> {
    point(px(pos.x), px(pos.y))
}
fn stroke(w: &mut Window, points: &[Vec2], width: f32, color: u32) {
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(point_at(points[0]));
    for p in &points[1..] {
        path.line_to(point_at(*p))
    }
    if let Ok(path) = path.build() {
        w.paint_path(path, rgb(color))
    }
}
impl Fields {
    fn canvas(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let d = self.doc.as_ref().unwrap();
        let site = &d.sites[self.city];
        let layer = LAYERS[self.layer].0;
        let tiles = self.tiles.clone();
        if let Some(grid) = site.grids.iter().find(|m| m.id == layer) {
            // Every event mutates the canonical grid immediately. Only the
            // last values in this frame produce textures, once per dirty tile.
            tiles.borrow_mut().update(grid, LAYERS[self.layer].3);
        }
        let bounds = self.bounds.clone();
        let cursor = self.cursor;
        let wind = site.wind.filter(|_| layer == WIND);
        let radius = if self.mode == Mode::Inspect || layer == WIND {
            0.
        } else {
            self.control(0, cx).unwrap_or(0.) / ((site.bounds[2] - site.bounds[0]) as f32)
        };
        let canvas = canvas(
            |_, _, _| (),
            move |b, _, w, _| {
                let size = xy(point(b.size.width, b.size.height));
                let side = size.min_element();
                let top = xy(b.origin) + (size - Vec2::splat(side)) * 0.5;
                bounds.set((top, side));
                if side < 1. {
                    return;
                }
                let rect = Bounds::new(point_at(top), gpui::size(px(side), px(side)));
                w.paint_quad(fill(rect, rgb(0x14202d)));
                tiles.borrow_mut().paint(w, top, side);
                if let Some(degrees) = wind {
                    let dir = Vec2::from_angle(((degrees - 90) as f32).to_radians());
                    let center = top + Vec2::splat(side * 0.5);
                    let to = center + dir * side * 0.2;
                    let end = to - dir * side * 0.05;
                    let r = dir.perp() * side * 0.035;
                    stroke(w, &[center - dir * side * 0.2, to], 4., 0x73cdd0);
                    stroke(w, &[end - r, to, end + r], 4., 0x73cdd0);
                }
                let mark = top + cursor * side;
                let circle = (0..=40)
                    .map(|i| {
                        mark + Vec2::from_angle(std::f32::consts::TAU * i as f32 / 40.)
                            * (side * radius).max(5.)
                    })
                    .collect::<Vec<_>>();
                stroke(w, &circle, 1.5, 0xf8fbff)
            },
        )
        .size_full();
        div()
            .flex_1()
            .min_h_0()
            .bg(rgb(p.bg))
            .overflow_hidden()
            .cursor_crosshair()
            .child(canvas)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    s.focus.focus(w);
                    let f = &mut s.shell.flow.fields;
                    f.gesture = None;
                    f.gesture_bounds = Some(f.bounds.get());
                    if let Some(v) = f.pointer(e.position) {
                        s.field_stamp(v, true, cx)
                    }
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                let f = &mut s.shell.flow.fields;
                if !e.dragging() {
                    f.gesture = None
                }
                if let Some(v) = f.pointer(e.position) {
                    s.drag_field(v, cx)
                } else {
                    f.last = None;
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, cx| {
                    let f = &s.shell.flow.fields;
                    if f.gesture.is_some()
                        && let Some(v) = f.pointer(e.position)
                    {
                        s.drag_field(v, cx);
                    }
                    s.shell.flow.fields.gesture = None;
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.shell.flow.fields.gesture = None),
            )
    }
    fn field_keys(&self, pos: Vec2, key: &str) -> Option<Vec2> {
        let dir = match key {
            "left" => -Vec2::X,
            "right" => Vec2::X,
            "up" => -Vec2::Y,
            "down" => Vec2::Y,
            _ => return None,
        };
        Some((pos + dir / 128.).clamp(Vec2::ZERO, Vec2::splat(0.999999)))
    }
}
impl Studio {
    pub(super) fn choose_grid(
        &mut self,
        city: usize,
        i: usize,
        mode: Mode,
        cx: &mut Context<Self>,
    ) {
        if self.shell.working {
            return;
        }
        let f = &mut self.shell.flow.fields;
        if f.city != city || f.layer != i {
            f.set_layer(city, i, cx)
        }
        f.last = None;
        f.gesture = None;
        f.mode = mode;
        if let Some(v) = f.terrain.as_mut() {
            v.select(f.city, LAYERS[f.layer].0);
        }
        cx.notify()
    }
    pub(super) fn fields_view(&self, p: Palette, cx: &Context<Self>, mut top: Div) -> Div {
        let l = p.language;
        let f = &self.shell.flow.fields;
        let busy = self.shell.working;
        if let Some(summary) = &f.overview
            && let Some(doc) = &f.doc
        {
            return stack().flex_1().gap_2().child(top).child(summary.show(
                doc,
                f.terrain.as_deref(),
                p,
                cx,
            ));
        }
        if f.doc.is_some() && !f.choosing {
            if f.terrain.is_none()
                && f.doc
                    .as_ref()
                    .is_some_and(|doc| doc.source["egbFile"].is_null())
            {
                let layer = LAYERS[f.layer].0;
                top = top.child(ctl(
                    "resource-terrain",
                    l.t("3D 地区预览", "3D region preview"),
                    false,
                    cx,
                    move |s, _, cx| s.preview_resource_map(layer, cx),
                ));
            }
            top = top.child(
                ctl(
                    "resource-overview",
                    l.t("项目概览", "Project overview"),
                    false,
                    cx,
                    |s, _, cx| {
                        if s.shell.working {
                            return;
                        }
                        let f = &mut s.shell.flow.fields;
                        f.overview = f.doc.as_ref().map(overview::Summary::new);
                        f.gesture = None;
                        cx.notify();
                    },
                )
                .debug_selector(|| "studio-resource-overview".into()),
            );
            if !f.modified {
                top = top.child(ctl(
                    "resource-switch",
                    l.t("更换来源", "Change source"),
                    false,
                    cx,
                    |s, _, cx| {
                        if !s.shell.working {
                            s.shell.flow.fields.choosing = true;
                            cx.notify();
                        }
                    },
                ));
            }
        }
        top = top
            .child(ctl(
                "reload-grid",
                l.t("重新加载", "Reload"),
                false,
                cx,
                |s, w, cx| s.discard_flow(w, cx),
            ))
            .when(f.modified, |v| {
                v.child(ctl(
                    "save-grid",
                    l.t("保存资源", "Save resources"),
                    true,
                    cx,
                    |s, _, cx| s.save_fields(cx),
                ))
            });
        let mut out = stack().gap_2().min_h_0().flex_1().child(top);
        if (f.doc.is_none() || f.choosing) && f.package.is_none() {
            return out.child(f.source_setup(p, cx));
        }
        if let Some(dir) = &f.save_directory {
            out = out.child(
                row()
                    .child(muted(p, dir.display().to_string()).truncate())
                    .child(ctl("unset-save", "×", false, cx, |s, _, cx| {
                        s.shell.flow.fields.save_directory = None;
                        cx.notify()
                    })),
            )
        }
        if let Some(path) = &f.package {
            let mut list = scroll("source-regions");
            for (i, r) in f.regions.iter().enumerate() {
                let name = if l.0 {
                    &r.display_name_en
                } else {
                    &r.display_name
                };
                let source = json!({"packagePath":path,"group":format!("{:08X}",r.group),"saveDirectory":f.save_directory});
                list = list.child(
                    item(("source-region", i), false, cx, move |s, _, cx| {
                        s.source_fields(source.clone(), cx)
                    })
                    .child(div().child(name.clone().unwrap_or_else(|| r.numeric_id.clone())))
                    .child(muted(p, format!("{:08X}", r.group))),
                )
            }
            return out.child(
                panel(p)
                    .flex_1()
                    .child(
                        row()
                            .child(heading(l.t("选择地区", "Select a region")))
                            .child(ctl(
                                "map-change-terrain",
                                l.t("返回", "Back"),
                                false,
                                cx,
                                |s, _, cx| {
                                    if !s.shell.working {
                                        s.shell.flow.fields.package = None;
                                        cx.notify();
                                    }
                                },
                            )),
                    )
                    .child(muted(p, path.display().to_string()))
                    .child(list),
            );
        }
        let Some(doc) = &f.doc else { return out };
        let city = &doc.sites[f.city];
        let mut cities = scroll("city-list");
        let layer = f.layer;
        for (i, v) in doc.sites.iter().enumerate() {
            cities = cities.child(
                item(("city", i), i == f.city, cx, move |s, _, cx| {
                    s.choose_grid(i, layer, Mode::Inspect, cx)
                })
                .child(div().truncate().child(overview::city_name(
                    v,
                    f.terrain.as_deref(),
                    l,
                ))),
            )
        }
        let left = panel(p)
            .w(px(175.))
            .flex_none()
            .child(heading(l.t("城市地块", "City sites")))
            .child(muted(
                p,
                doc.source["group"].as_str().unwrap_or_default().to_owned(),
            ))
            .child(cities);
        let mut right = scroll("brush-controls")
            .gap_2()
            .child(heading(l.t("资源图层", "Resource layers")));
        let city_index = f.city;
        for (i, (_, zh, en, color)) in LAYERS.iter().enumerate() {
            if f.available(f.city, i) {
                right = right.child(
                    item(("layer", i), i == f.layer, cx, move |s, _, cx| {
                        s.choose_grid(city_index, i, Mode::Inspect, cx)
                    })
                    .child(div().w(px(9.)).h(px(9.)).rounded_sm().bg(rgb(*color)))
                    .child(div().child(l.t(zh, en))),
                )
            }
        }
        let (id, zh, en, _) = LAYERS[f.layer];
        let mut actions = row().flex_wrap();
        for (i, (caption, mode)) in [
            (l.t("查看", "Inspect"), Mode::Inspect),
            (
                if id == WIND {
                    l.t("放置风向", "Place wind")
                } else {
                    l.t("绘制", "Paint")
                },
                Mode::Paint,
            ),
            (l.t("擦除", "Erase"), Mode::Erase),
        ]
        .into_iter()
        .enumerate()
        {
            if (mode == Mode::Erase && id == WIND) || (mode == Mode::Paint && id == POLLUTION) {
                continue;
            }
            actions = actions.child(
                ctl(
                    ("resource-mode", i),
                    caption,
                    f.mode == mode,
                    cx,
                    move |s, _, cx| s.choose_grid(city_index, layer, mode, cx),
                )
                .debug_selector(move || format!("studio-grid-mode-{i}").into()),
            )
        }
        right = right.child(heading(l.t("笔刷", "Brush"))).child(actions);
        for (i, caption) in [
            l.t("半径（米）", "Radius (m)"),
            l.t("资源量", "Amount"),
            l.t("风向（度）", "Wind (°)"),
        ]
        .into_iter()
        .enumerate()
        {
            if (id == WIND) != (i == 2) || (i == 1 && (f.mode == Mode::Erase || id == POLLUTION)) {
                continue;
            }
            right = right
                .child(
                    row()
                        .justify_between()
                        .child(div().child(caption))
                        .child(muted(
                            p,
                            format!("{:.0}", f.control(i, cx).unwrap_or_default()),
                        )),
                )
                .child(Slider::new(&f.controls[i]).disabled(busy));
        }
        right = right
            .child(heading(l.t("城市信息", "City details")))
            .child(muted(
                p,
                format!("{}  {:08X}", l.t("环境", "Environment"), city.environment),
            ));
        if doc.source["egbFile"].is_null() {
            let [x0, y0, x1, y1] = city.bounds;
            right = right.child(muted(
                p,
                format!(
                    "{}  {:.0}, {:.0}",
                    l.t("坐标", "Coordinates"),
                    (x0 + x1) * 0.5,
                    (y0 + y1) * 0.5
                ),
            ));
        }
        right = right.child(muted(
            p,
            if f.modified {
                l.t("更改尚未保存", "Unsaved changes")
            } else {
                l.t("已保存", "Saved")
            },
        ));
        let [x, y] = world(city.bounds, f.cursor);
        let mut stats = format!("X {x:.0}   Y {y:.0}");
        if let Some(g) = city.grids.iter().find(|g| g.id == id) {
            let cell = (f.cursor * g.size as f32).as_uvec2();
            let value = g.values[cell.y as usize * g.size + cell.x as usize];
            stats.push_str(&format!(
                "    ·   {} × {}   ·   {}  {value}",
                g.size,
                g.size,
                l.t("当前值", "Value")
            ))
        } else if let Some(w) = city.wind.filter(|_| id == WIND) {
            stats.push_str(&format!("   ·   {w}°"))
        }
        let stage = panel(p)
            .flex_1()
            .min_w_0()
            .child(
                row()
                    .flex_wrap()
                    .child(heading(l.t(zh, en)))
                    .child(muted(p, format!("{} / 4096", doc.count())))
                    .when(doc.count() > 0, |v| {
                        v.child(ctl(
                            "undo-field",
                            l.t("撤销", "Undo"),
                            false,
                            cx,
                            |s, _, cx| s.field_history(false, cx),
                        ))
                    })
                    .when(doc.can_redo(), |v| {
                        v.child(ctl(
                            "redo-field",
                            l.t("重做", "Redo"),
                            false,
                            cx,
                            |s, _, cx| s.field_history(true, cx),
                        ))
                    }),
            )
            .child(if let Some(preview) = &f.terrain {
                preview.show(p, cx, f.mode, doc)
            } else {
                f.canvas(p, cx)
                    .debug_selector(|| "studio-resource-grid".into())
            })
            .child(muted(p, stats));
        out.child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .gap_2()
                .child(left)
                .child(stage)
                .child(panel(p).w(px(240.)).flex_none().child(right)),
        )
        .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
            let key = e.keystroke.key.as_str();
            let f = &mut s.shell.flow.fields;
            if e.keystroke.modifiers.control && matches!(key, "y" | "z") {
                s.field_history(key == "y" || e.keystroke.modifiers.shift, cx)
            } else if let Some(pos) = f.field_keys(f.cursor, key) {
                f.cursor = pos;
                cx.notify()
            } else if matches!(key, "enter" | "space" | " ") {
                let pos = f.cursor;
                s.field_stamp(pos, true, cx);
                s.shell.flow.fields.gesture = None
            } else {
                return;
            }
            cx.stop_propagation()
        }))
    }
}

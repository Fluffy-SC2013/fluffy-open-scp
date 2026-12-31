//! North-up city selection in the authored region coordinate system.
//! The terrain texture is independent of form and selection changes.
use super::*;
use image::{Frame, Rgba, RgbaImage};
use openscp_project::MapProject;
use std::{cell::Cell, rc::Rc};

fn meters(c: &Value, k: &str) -> f32 {
    c[k].as_f64().unwrap_or_default() as f32
}
fn to_plan(x: f32, y: f32, side: f32) -> Vec2 {
    Vec2::new(0.5 + x / side, 0.5 - y / side)
}
#[derive(Clone, Copy)]
struct Plot {
    center: Vec2,
    extent: Vec2,
}
impl Plot {
    fn new(c: &Value, side: f32) -> Self {
        let extent = |field: &str| {
            c[field]
                .as_f64()
                .unwrap_or_else(|| c["size"].as_f64().unwrap_or_default()) as f32
        };
        Self {
            center: to_plan(meters(c, "x"), meters(c, "y"), side),
            extent: Vec2::new(extent("width"), extent("height")) / side,
        }
    }
    fn contains(self, q: Vec2) -> bool {
        (q - self.center).abs().cmple(self.extent * 0.5).all()
    }
}
fn hit(plots: &[Plot], q: Vec2) -> Option<usize> {
    // All old plots remain accessible in the list, even in overlapping drafts.
    plots
        .iter()
        .enumerate()
        .filter(|(_, c)| c.contains(q))
        .min_by(|(_, a), (_, b)| {
            let area = |p: &Plot| p.extent.x * p.extent.y;
            area(a).total_cmp(&area(b))
        })
        .map(|(i, _)| i)
}
fn relief(root: PathBuf) -> Result<Arc<RenderImage>, String> {
    let (map, data) = MapProject::open(&root)?;
    relief_image(
        &data,
        map.side(),
        map.raw_per_meter() as f32,
        map.water() as f32,
    )
}

fn relief_image(data: &[u16], n: usize, scale: f32, sea: f32) -> Result<Arc<RenderImage>, String> {
    if data.len() != n * n || n == 0 {
        return Err("map.terrain.invalidGrid".into());
    }
    let side = n.min(512);
    let sample =
        |x: usize, y: usize| data[(n - 1 - y * n / side) * n + x * n / side] as f32 / scale - 1024.;
    let image = RgbaImage::from_fn(side as u32, side as u32, |x, y| {
        let (x, y) = (x as usize, y as usize);
        let z = sample(x, y);
        let h = z - sea;
        let (low, high, t) = if h < 0. {
            ([25., 54., 85.], [59., 130., 158.], (h / 100. + 1.).max(0.))
        } else {
            ([79., 133., 112.], [202., 190., 149.], (h / 300.).min(1.))
        };
        let slope = z * 2. - sample(x.saturating_sub(1), y) - sample(x, y.saturating_sub(1));
        let shade = (slope * 1.5).clamp(-38., 38.);
        let c = |i: usize| (low[i] + (high[i] - low[i]) * t + shade) as u8;
        Rgba([c(2), c(1), c(0), 255])
    });
    Ok(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}
struct LayerPreview {
    id: String,
    noise: Arc<RenderImage>,
    coverage: f64,
}
pub(super) struct Plan {
    layer: Option<LayerPreview>,
    coverage: Option<(f64, f64)>,
    bounds: Rc<Cell<(Vec2, f32)>>,
    plots: Arc<[Plot]>,
    routes: Arc<[Vec<Vec2>]>,
    image: Option<Arc<RenderImage>>,
    pending: bool,
    error: Option<String>,
}
pub(super) struct Geometry {
    plots: Arc<[Plot]>,
    routes: Arc<[Vec<Vec2>]>,
}
impl Geometry {
    pub(super) fn new(d: &Value) -> Self {
        let side = meters(d, "sideMeters");
        let plots = cities(d).iter().map(|c| Plot::new(c, side)).collect();
        let routes = d["routes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| {
                let path = r["vertices"].as_array()?;
                if path.len() < 2 {
                    return None;
                }
                Some(
                    path.iter()
                        .map(|v| {
                            to_plan(
                                v[0].as_f64().unwrap_or_default() as f32,
                                v[1].as_f64().unwrap_or_default() as f32,
                                side,
                            )
                        })
                        .collect(),
                )
            })
            .collect();
        Self { plots, routes }
    }
}
impl Plan {
    pub(super) fn new(d: &Value) -> Self {
        Self::from_geometry(Geometry::new(d))
    }
    pub(super) fn from_geometry(geometry: Geometry) -> Self {
        Self {
            bounds: Default::default(),
            plots: geometry.plots,
            routes: geometry.routes,
            image: None,
            layer: None,
            coverage: None,
            pending: false,
            error: None,
        }
    }
    pub(super) fn add_plot(&mut self, d: &Value) {
        let next = Self::new(d);
        self.plots = next.plots;
        self.routes = next.routes;
    }
    pub(super) fn release(&mut self, cx: &mut Context<Studio>) {
        if let Some(layer) = self.layer.take() {
            cx.defer(move |cx| cx.drop_image(layer.noise, None))
        }
        if let Some(old) = self.image.take() {
            cx.defer(move |cx| cx.drop_image(old, None))
        }
    }
    pub(super) fn load(&mut self, root: PathBuf, cx: &mut Context<Studio>) {
        let ticket = self.bounds.clone();
        self.pending = true;
        let task = cx.background_executor().spawn(async move { relief(root) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, move |s, cx| {
                let Some(layout) = &mut s.shell.flow.cities else {
                    return;
                };
                let plan = &mut layout.plan;
                if !Rc::ptr_eq(&plan.bounds, &ticket) {
                    return;
                }
                plan.pending = false;
                match result {
                    Ok(img) => plan.image = Some(img),
                    Err(e) => plan.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach()
    }
    pub(super) fn show(
        &self,
        a: &Layout,
        visible: [bool; 4],
        p: Palette,
        cx: &Context<Studio>,
    ) -> Div {
        let brush = matches!(a.tab, Tab::Brush(_));
        let width = meters(&a.draft, "sideMeters");
        let tiles = a
            .raster
            .as_ref()
            .filter(|_| !matches!(a.tab, Tab::Resources(_)))
            .map(|v| v.images.clone());
        let cursor = if brush && a.tab != Tab::Brush(8) {
            a.paint.hover.map(|q| {
                (
                    q,
                    a.paint.sliders[0].read(cx).value().start() / width,
                    a.tab == Tab::Brush(10),
                )
            })
        } else {
            None
        };
        let mut arrows = vec![];
        if a.tab == Tab::Brush(8) {
            for city in self.plots.iter() {
                let angle = a.draft["strokes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .rev()
                    .find(|s| {
                        s["kind"] == "wind"
                            && city.contains(to_plan(meters(s, "x"), meters(s, "y"), width))
                    })
                    .map(|s| meters(s, "strength"))
                    .unwrap_or(90.);
                arrows.push((city.center, angle.to_radians()));
            }
        }
        let l = p.language;
        let selected = a.tab;
        let exits = if visible[3] && selected == Tab::Exits {
            a.exits.marks(&a.draft)
        } else {
            vec![]
        };
        let (bounds, plots, routes, image) = (
            self.bounds.clone(),
            self.plots.clone(),
            self.routes.clone(),
            self.image.clone(),
        );
        let route_draft = a
            .drawing
            .as_ref()
            .filter(|_| a.tab == Tab::Components)
            .map(|r| r.points.clone());
        let drawing = canvas(
            |_, _, _| (),
            move |b, _, w, _| {
                let size = xy(point(b.size.width, b.size.height));
                let side = size.min_element() - 8.;
                let origin = xy(b.origin) + (size - Vec2::splat(side)) * 0.5;
                bounds.set((origin, side));
                if side < 2. {
                    return;
                }
                let at = |q: Vec2| {
                    let pos = origin + side * q;
                    point(px(pos.x), px(pos.y))
                };
                let rect = Bounds::new(at(Vec2::ZERO), gpui::size(px(side), px(side)));
                w.paint_quad(fill(rect, rgb(p.bg)));
                if let Some(tiles) = &tiles {
                    let n = raster::TILES;
                    for (i, tile) in tiles.iter().enumerate() {
                        let start = Vec2::new((i % n) as f32, (i / n) as f32);
                        let pos = |q: Vec2| (origin + side * q / n as f32).round();
                        let from = pos(start);
                        let wh = pos(start + Vec2::ONE) - from;
                        let bounds = Bounds::new(
                            point(px(from.x), px(from.y)),
                            gpui::size(px(wh.x), px(wh.y)),
                        );
                        let _ = w.paint_image(bounds, Corners::default(), tile.clone(), 0, false);
                    }
                } else if let Some(img) = &image {
                    let _ = w.paint_image(rect, Corners::default(), img.clone(), 0, false);
                } else {
                    for i in 1..8 {
                        let t = i as f32 / 8.;
                        w.paint_quad(fill(
                            Bounds::new(at(Vec2::new(0., t)), gpui::size(px(side), px(1.))),
                            rgb(p.line),
                        ));
                        w.paint_quad(fill(
                            Bounds::new(at(Vec2::new(t, 0.)), gpui::size(px(1.), px(side))),
                            rgb(p.line),
                        ));
                    }
                }
                w.paint_quad(outline(rect, rgb(p.line), BorderStyle::Solid));
                if let Some(points) = &route_draft {
                    let mut path = PathBuilder::stroke(px(2.));
                    for (i, &q) in points.iter().enumerate() {
                        if i == 0 {
                            path.move_to(at(q));
                        } else {
                            path.line_to(at(q));
                        }
                        w.paint_quad(
                            fill(
                                Bounds::new(
                                    at(q - Vec2::splat(4. / side)),
                                    gpui::size(px(8.), px(8.)),
                                ),
                                rgb(0x50ceff),
                            )
                            .corner_radii(px(4.)),
                        );
                    }
                    if points.len() > 1
                        && let Ok(line) = path.build()
                    {
                        w.paint_path(line, rgb(0x50ceff));
                    }
                }
                for route in routes.iter().filter(|_| visible[3]) {
                    let mut line = PathBuilder::stroke(px(1.5));
                    line.move_to(at(route[0]));
                    for q in &route[1..] {
                        line.line_to(at(*q))
                    }
                    if let Ok(path) = line.build() {
                        w.paint_path(path, rgb(if image.is_some() { 0xffe3a7 } else { p.muted }))
                    }
                }
                for (i, path) in exits.iter().enumerate() {
                    let mut line = PathBuilder::stroke(px(3.));
                    line.move_to(at(path[0]));
                    for point in &path[1..] {
                        line.line_to(at(*point));
                    }
                    if let Ok(line) = line.build() {
                        w.paint_path(line, rgb(if i == 0 { 0x59acf8 } else { 0xffc55a }));
                    }
                }
                if let Some((q, radius, erase)) = cursor {
                    let r = (radius * side).max(2.);
                    let target = Bounds::new(
                        at(q - Vec2::splat(r / side)),
                        gpui::size(px(2. * r), px(2. * r)),
                    );
                    w.paint_quad(
                        outline(
                            target,
                            rgb(if erase { 0xff534a } else { 0xffff88 }),
                            BorderStyle::Solid,
                        )
                        .border_widths(px(2.))
                        .corner_radii(px(r)),
                    );
                }
                for (q, angle) in &arrows {
                    let dir = Vec2::new(angle.cos(), -angle.sin()) * (32. / side);
                    let mut arrow = PathBuilder::stroke(px(3.));
                    arrow.move_to(at(*q - dir));
                    arrow.line_to(at(*q + dir));
                    for sign in [-1., 1.] {
                        arrow.move_to(at(*q + dir));
                        arrow.line_to(at(*q + dir * 0.6 + dir.perp() * sign * 0.4));
                    }
                    if let Ok(path) = arrow.build() {
                        w.paint_path(path, rgb(0xffff88));
                    }
                }
                for (i, c) in plots.iter().enumerate().filter(|_| visible[0]) {
                    let rect = Bounds::new(
                        at(c.center - c.extent / 2.),
                        gpui::size(px(side * c.extent.x), px(side * c.extent.y)),
                    );
                    let selected = selected == Tab::City(i);
                    let tone = if selected {
                        p.brand
                    } else if image.is_some() {
                        0xeef4ff
                    } else {
                        p.muted
                    };
                    if selected {
                        w.paint_quad(fill(rect, rgba((p.primary << 8) | 0x1a)))
                    }
                    w.paint_quad(
                        outline(rect, rgb(tone), BorderStyle::Solid)
                            .border_widths(px(if selected { 3. } else { 1. })),
                    );
                }
            },
        )
        .size_full();
        let mut view = panel(p)
            .flex_1()
            .child(
                row()
                    .flex_wrap()
                    .child(heading(l.t("区域概览", "Region overview")))
                    .when(a.draft["generation"]["mode"] != "empty", |d| {
                        d.child(ctl(
                            "map-preview",
                            l.t("预览草稿", "Preview draft"),
                            false,
                            cx,
                            |s, _, cx| s.preview_map_draft(cx),
                        ))
                    })
                    .child(muted(
                        p,
                        format!(
                            "{} × {} m",
                            meters(&a.draft, "sideMeters"),
                            meters(&a.draft, "sideMeters")
                        ),
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .debug_selector(|| "map-plan".into())
                    .cursor_crosshair()
                    .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                        if brush && let Some(a) = &mut s.shell.flow.cities {
                            let (origin, side) = a.plan.bounds.get();
                            if side > 0. {
                                let uv = (xy(e.position) - origin) / side;
                                let inside = uv.min_element() >= 0. && uv.max_element() <= 1.;
                                a.paint.hover = inside.then_some(uv);
                                if e.dragging() && inside {
                                    s.map_stamp(uv, false, cx);
                                }
                                cx.notify();
                            }
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|s, _, _, _| {
                            if let Some(a) = &mut s.shell.flow.cities {
                                a.paint.drag = None;
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|s, _, _, _| {
                            if let Some(a) = &mut s.shell.flow.cities {
                                a.paint.drag = None;
                            }
                        }),
                    )
                    .child(drawing)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                            let Some(a) = s.shell.flow.cities.as_ref() else {
                                return;
                            };
                            let (origin, side) = a.plan.bounds.get();
                            if side > 0. && a.tab == Tab::Exits {
                                s.focus.focus(w);
                                s.place_exit((xy(e.position) - origin) / side, cx);
                            } else if side > 0. && matches!(a.tab, Tab::Brush(_)) {
                                s.focus.focus(w);
                                s.map_stamp((xy(e.position) - origin) / side, true, cx);
                            } else if side > 0. && a.tab == Tab::Components && a.drawing.is_some() {
                                s.route_point((xy(e.position) - origin) / side, cx);
                            } else if side > 0.
                                && visible[0]
                                && let Some(i) =
                                    hit(&a.plan.plots, (xy(e.position) - origin) / side)
                            {
                                s.focus.focus(w);
                                s.city_tab(Tab::City(i), false, cx)
                            }
                        }),
                    ),
            );
        if let Some((min, max)) = a.stats {
            view = view.child(muted(
                p,
                format!("{} {min:.1} – {max:.1} m", l.t("海拔", "Elevation")),
            ))
        }
        if !a.preview.pending.get()
            && let Some((water, flat)) = self.coverage
        {
            view = view.child(coverage_label(p, water, flat));
        }
        if self.pending || a.preview.pending.get() {
            view = view.child(muted(p, l.t("更新地图预览…", "Updating map preview…")))
        } else if let Some(error) = &self.error {
            view = view.child(muted(
                p,
                format!(
                    "{} · {error}",
                    l.t("地形预览不可用", "Terrain preview unavailable")
                ),
            ))
        } else if !brush && selected != Tab::Exits {
            view = view.child(muted(
                p,
                l.t(
                    "点击地块选择城市。线条表示已保存的路线控制点连线。",
                    "Select a city by clicking its plot. Lines connect saved route controls.",
                ),
            ))
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::{Plot, hit, relief, to_plan};
    use serde_json::json;
    #[test]
    fn rectangular_city_bounds_and_hits_match_world_axes() {
        let a = Plot::new(
            &json!({"x":-2048,"y":2048,"width":2048,"height":1024,"size":8192}),
            8192.,
        );
        let b = Plot::new(&json!({"x":2048,"y":-2048,"size":2048}), 8192.);
        let q = |x, y| to_plan(x, y, 8192.);
        assert_eq!(a.center.to_array(), [0.25, 0.25]);
        assert_eq!(hit(&[a, b], q(-1200., 2300.)), Some(0));
        assert_eq!(hit(&[a, b], q(-2048., 2600.)), None);
        assert_eq!(hit(&[a, b], q(2000., -1600.)), Some(1));
        assert_eq!(hit(&[a, b], q(0., 0.)), None);
        let region = Plot::new(&json!({"x":0,"y":0,"size":8192}), 8192.);
        assert_eq!(hit(&[region, a], a.center), Some(1))
    }
    #[test]
    #[ignore = "Read-only project from OPENSCP_NATIVE_PROJECT"]
    fn native_region_preview() {
        let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_NATIVE_PROJECT").unwrap());
        for pass in 1..=2 {
            let now = std::time::Instant::now();
            let image = relief(root.clone()).unwrap();
            assert_eq!(image.size(0).width.0, 512);
            eprintln!("Native city plan {pass}: {:?}", now.elapsed())
        }
    }
}
/// useMapProject.ts watches the unsaved draft and invalidates stale previews
/// after 180 ms. Formatting and pending text edits remain local to the form.
#[derive(Default)]
pub(super) struct Preview {
    ticket: Rc<Cell<u64>>,
    last: std::cell::RefCell<Option<(Value, Tab, bool)>>,
    pending: Cell<bool>,
}
impl Preview {
    pub(super) fn cancel(&self) {
        self.ticket.set(self.ticket.get().wrapping_add(1));
        if self.pending.replace(false) {
            self.last.borrow_mut().take();
        }
    }
    pub(super) fn watch(
        &self,
        a: &Layout,
        app: Option<Arc<Services>>,
        l: Locale,
        cx: &Context<Studio>,
        force: bool,
    ) {
        let Some(app) = app else { return };
        if a.draft["generation"]["mode"] == "empty" {
            return;
        }
        // Resource stamps do not affect generator fields. Keep their hot path out of
        // JSON cloning, terrain generation and the delayed worker ticket entirely.
        let mut draft = json!({});
        for (key, value) in a.draft.as_object().into_iter().flatten() {
            if key != "strokes" {
                draft[key] = value.clone();
            }
        }
        let landform = (a.configuring || a.paint.terrain.is_empty())
            && a.tab == Tab::Generation
            && draft["generation"]["landform"].is_object();
        draft["strokes"] = Value::Array(if landform {
            Vec::new()
        } else {
            a.paint.terrain.clone()
        });
        let tab = a.tab;
        if a.form.changed(cx) {
            let mut form = a.form.clone();
            if form.flush(cx, l).is_err() {
                return;
            }
            update(
                tab,
                &form.value,
                &mut draft,
                &mut a.recipe.clone(),
                &mut a.metadata.clone(),
            );
        }
        let target = match tab {
            Tab::Resources(_) => tab,
            _ => Tab::Generation,
        };
        if !force
            && self
                .last
                .borrow()
                .as_ref()
                .is_some_and(|(d, t, quick)| *d == draft && *t == target && *quick == landform)
        {
            return;
        }
        self.cancel();
        *self.last.borrow_mut() = Some((draft.clone(), target, landform));
        self.pending.set(true);
        let stamp = self.ticket.get();
        let ticket = self.ticket.clone();
        let project = a.project.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            if landform && !force {
                executor.timer(std::time::Duration::from_millis(32)).await;
                if ticket.get() != stamp {
                    return;
                }
                let quick = draft.clone();
                let image = executor
                    .spawn(async move {
                        let preview = openscp_project::LandformPreview::thumbnail(quick).ok()?;
                        landform_image(&preview).ok()
                    })
                    .await;
                if ticket.get() != stamp {
                    return;
                }
                if let Some(image) = image {
                    let _ = this.update(cx, |s, cx| {
                        if let Some(a) = s
                            .shell
                            .flow
                            .cities
                            .as_mut()
                            .filter(|a| Rc::ptr_eq(&a.preview.ticket, &ticket))
                        {
                            a.plan.release(cx);
                            a.plan.error = None;
                            a.plan.image = Some(image);
                            a.plan.coverage = None;
                            a.stats = None;
                            cx.notify();
                        }
                    });
                }
                executor.timer(std::time::Duration::from_millis(350)).await;
            } else if !force {
                executor.timer(std::time::Duration::from_millis(180)).await;
            }
            if ticket.get() != stamp {
                return;
            }
            let result = executor
                .spawn(async move {
                    if landform {
                        let preview = openscp_project::LandformPreview::generate(draft)
                            .map_err(support::invalid)?;
                        let image = landform_image(&preview).map_err(support::invalid)?;
                        Ok(DraftImage {
                            image,
                            stats: Some(preview.range),
                            coverage: Some((preview.water, preview.flat)),
                            routes: None,
                            live: None,
                            layer: None,
                        })
                    } else {
                        draft_image(&app, project, draft, tab, l)
                    }
                })
                .await;
            if ticket.get() != stamp {
                return;
            }
            let _ = this.update(cx, |s, cx| {
                let Some(a) = s
                    .shell
                    .flow
                    .cities
                    .as_mut()
                    .filter(|a| Rc::ptr_eq(&a.preview.ticket, &ticket))
                else {
                    return;
                };
                a.preview.pending.set(false);
                a.plan.release(cx);
                a.plan = Plan::new(&a.draft);
                match result {
                    Ok(DraftImage {
                        image,
                        stats,
                        routes,
                        live,
                        layer,
                        coverage,
                    }) => {
                        a.plan.coverage = coverage;
                        a.plan.layer = layer;
                        if let Some(mut old) = a.raster.take() {
                            old.release(cx);
                        }
                        a.raster = live;
                        a.render_layers(s.map_visibility, cx);
                        a.stats = stats;
                        if let Some(routes) = routes {
                            a.exits.resolve(routes);
                        }
                        a.plan.image = Some(image);
                    }
                    Err(error) => {
                        a.stats = None;
                        a.plan.error = Some(error_text(error));
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }
}
impl Studio {
    fn preview_map_draft(&mut self, cx: &mut Context<Self>) {
        if let Some(a) = &self.shell.flow.cities {
            a.preview
                .watch(a, self.shell.services.clone(), self.language, cx, true);
            cx.notify();
        }
    }
}
fn coverage_label(p: Palette, water: f64, flat: f64) -> Div {
    let l = p.language;
    muted(
        p,
        format!(
            "{} {water:.1}% · {} {flat:.1}% {}",
            l.t("水域", "Water"),
            l.t("平地", "Flat land"),
            l.t("（64 米见方内高差 ≤ 2 米）", "(≤ 2 m rise per 64 m square)")
        ),
    )
}

fn landform_image(preview: &openscp_project::LandformPreview) -> Result<Arc<RenderImage>, String> {
    relief_image(
        &preview.heights,
        preview.side,
        sc_map::native_height::RAW_PER_METER as f32,
        preview.sea_level as f32,
    )
}

struct DraftImage {
    image: Arc<RenderImage>,
    stats: Option<(f64, f64)>,
    coverage: Option<(f64, f64)>,
    routes: Option<Value>,
    live: Option<raster::Raster>,
    layer: Option<LayerPreview>,
}
fn draft_image(
    app: &Services,
    project: String,
    draft: Value,
    tab: Tab,
    l: Locale,
) -> Result<DraftImage, CommandError> {
    let data = command(
        app,
        &project,
        "map-editor-preview",
        json!({"draft":draft}),
        l,
    )?;
    let terrain = &data["generationPreviews"]["terrain"];
    let stats = terrain["minHeight"]
        .as_f64()
        .zip(terrain["maxHeight"].as_f64());
    let mut raster = &terrain["png"];
    let mut preview = None;
    if let Tab::Resources(i) = tab
        && let Some(layer) = layers::list(&draft).get(i)
        && let Some(result) = data["generationPreviews"]["resources"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|v| v["id"] == layer["id"])
    {
        raster = &result["resultPng"];
        let noise = decode_preview(&result["noisePng"])?;
        preview = Some(LayerPreview {
            id: layer["id"].as_str().unwrap_or_default().to_owned(),
            noise: Arc::new(RenderImage::new(vec![Frame::new(noise)])),
            coverage: result["landCoverage"].as_f64().unwrap_or_default(),
        });
    }
    let image = decode_preview(raster)?;
    let live = if matches!(tab, Tab::Resources(_)) {
        None
    } else {
        Some(raster::Raster::from_preview(&data, &image)?)
    };
    Ok(DraftImage {
        image: Arc::new(RenderImage::new(vec![Frame::new(image)])),
        stats,
        routes: Some(data["resolvedRoutes"].clone()),
        live,
        layer: preview,
        coverage: None,
    })
}

fn decode_preview(raster: &Value) -> Result<RgbaImage, CommandError> {
    use base64::Engine;
    let png = base64::engine::general_purpose::STANDARD
        .decode(raster.as_str().unwrap_or_default())
        .map_err(support::invalid)?;
    let image = image::load_from_memory(&png)
        .map_err(support::invalid)?
        .into_rgba8();
    // Grayscale images are channel-invariant. The live raster also consumes
    // these pixels in terrain order so keep their native RGBA layout.
    Ok(image)
}

fn figure(p: Palette, title: &'static str, picture: &Arc<RenderImage>) -> Div {
    stack()
        .gap_2()
        .flex_1()
        .min_w_0()
        .child(muted(p, title))
        .child(
            div().relative().w_full().pb(relative(1.)).child(
                img(picture.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            ),
        )
}
impl Plan {
    pub(super) fn package_preview(&self, a: &Layout, p: Palette) -> Div {
        let l = p.language;
        let mut out = panel(p).p_3().flex_none().gap_2().min_w_0();
        let terrain = a.tab == Tab::Generation;
        if terrain {
            out = out.child(heading(l.t(
                "生成高度图预览（北向上，笔刷前）",
                "Generated height preview (north up, before brushes)",
            )));
        }
        if let Some(err) = self.error.as_ref() {
            return out.child(muted(p, err.clone()).text_color(rgb(p.danger)));
        }
        if a.preview.pending.get() || self.pending {
            out = out.child(muted(
                p,
                if terrain && a.draft["generation"]["landform"].is_object() {
                    l.t(
                        "正在计算完整地形与平地面积…",
                        "Calculating full terrain and flat area…",
                    )
                } else {
                    l.t("更新地图预览…", "Updating map preview…")
                },
            ));
        }
        let Some(image) = self.image.as_ref() else {
            return out;
        };
        match a.tab {
            Tab::Resources(i) => {
                if let Some(layer) = self.layer.as_ref()
                    && layers::list(&a.draft)
                        .get(i)
                        .is_some_and(|r| r["id"] == layer.id.as_str())
                {
                    out = out
                        .child(
                            row()
                                .flex_none()
                                .items_start()
                                .child(figure(p, l.t("原始噪声", "Raw noise"), &layer.noise))
                                .child(figure(
                                    p,
                                    l.t(
                                        "资源分布（笔刷前）",
                                        "Resource distribution (before brushes)",
                                    ),
                                    image,
                                )),
                        )
                        .child(muted(
                            p,
                            format!(
                                "{} {:.1}% {}",
                                l.t("当前层覆盖地图面积", "Map coverage"),
                                layer.coverage,
                                l.t("（算法参数预览）", "(generator preview)")
                            ),
                        ))
                        .debug_selector(|| "package-layer-images".into());
                }
            }
            Tab::Generation if self.layer.is_none() => {
                if !a.preview.pending.get()
                    && let Some((water, flat)) = self.coverage
                {
                    out = out.child(coverage_label(p, water, flat));
                }
                out = out.child(
                    div().relative().w_full().pb(relative(1.)).child(
                        img(image.clone())
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
                );
                if let Some((min, max)) = a.stats {
                    out = out.child(muted(
                        p,
                        format!("{} {min:.1} ～ {max:.1} m", l.t("高度范围", "Height range")),
                    ));
                }
            }
            _ => {}
        }
        out
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
#[ignore = "Export a contact sheet of the nine editor previews"]
fn studio_landform_contact_sheet() {
    use sc_map::procedural::landform::Style;
    let mut sheet = RgbaImage::from_pixel(3 * 520 - 8, 3 * 520 - 8, Rgba([12, 22, 42, 255]));
    for (i, style) in Style::PRESETS.into_iter().enumerate() {
        let mut d = json!({"version":1,"sideMeters":8192.,"seaLevel":-870.,
            "cities":[{"uid":"1026","x":0.,"y":0.,"size":8192.,"nameZh":"城","nameEn":"City"}],
            "strokes":[],"routes":[],"generation":{"mode":"empty","seed":523,"frequency":4.,"asset":""}});
        config::set_mode(&mut d, "landscape");
        d["generation"]["landform"]["style"] = json!(style);
        let preview = openscp_project::LandformPreview::generate(d).unwrap();
        let frame = landform_image(&preview).unwrap();
        for (k, c) in frame.as_bytes(0).unwrap().chunks_exact(4).enumerate() {
            sheet.put_pixel(
                (i % 3 * 520 + k % 512) as u32,
                (i / 3 * 520 + k / 512) as u32,
                Rgba([c[2], c[1], c[0], c[3]]),
            );
        }
    }
    sheet
        .save(std::env::temp_dir().join("landforms.png"))
        .unwrap();
}

//! Studio owns a separate scene. A resource edit must never overwrite the
//! package viewer's camera, selected region, package aliases or image cache.
use super::*;
use crate::ui::shell::resources::Mode;
use sc_properties::region_state::StateMap;
use service::resources::{Document, POLLUTION, WIND};
#[path = "brush.rs"]
mod brush;

pub(in crate::ui::shell) struct ResourcePreview {
    data: Plan,
    surface: brush::Terrain,
    dirty: Vec<(usize, u32)>,
    picking: bool,
    wind: bool,
    camera: Orbit,
    selected: Option<usize>,
    controls: [bool; 4],
    resource: Option<usize>,
    layers: Vec<(String, usize)>,
    frame: Option<(Shot, Image)>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<(MouseButton, Vec2, Vec2)>,
    error: Option<String>,
}
impl Studio {
    pub(in crate::ui::shell) fn preview_resource_map(
        &mut self,
        layer: u32,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = &self.shell.flow.fields.doc else {
            return;
        };
        if self.shell.working || doc.source["egbFile"].is_string() {
            return;
        }
        let path = doc.source["packagePath"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let group = doc.source["group"].as_str().unwrap_or_default().to_owned();
        let maps: Vec<_> = doc
            .sites
            .iter()
            .map(|s| {
                (
                    s.uid.clone(),
                    s.bounds.map(|v| v as f32),
                    s.grids
                        .iter()
                        .map(|g| StateMap {
                            id: g.id,
                            size: g.size,
                            values: g.values.clone(),
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        let gpu = self.gpu.clone();
        self.read_service(
            cx,
            move |_| crate::ui::shell::packages::preview_job::prepare(|| {
                let group_title = group.clone();
                let mut dto = map_panel_region_3d(path, group).map_err(support::invalid)?;
                // Saves can contribute a city grid that has no counterpart
                // in the bootstrap package. Preserve all static curves and
                // read-only channels even when the user replaces a site.
                let layers = dto.static_layers.get_or_insert_with(|| {
                    sc_properties::region_bootstrap::StaticLayers {
                        sources: vec![],
                        regional_units: vec![],
                        template: group_title,
                        cities: vec![],
                    }
                });
                for (site, bounds, mut grids) in maps {
                    if let Some(source) = layers.sources.iter_mut().find(|s| s.site == site) {
                        source.maps.retain(|m| !grids.iter().any(|g| g.id == m.id));
                        source.maps.append(&mut grids);
                        source.bounds = Some(bounds);
                    } else {
                        layers.sources.push(StateSource {
                            site,
                            origin: [bounds[0], bounds[1]],
                            bounds: Some(bounds),
                            maps: grids,
                            curves: vec![],
                        });
                    }
                }
                let gpu = match gpu {
                    Some(gpu) => gpu,
                    None => pollster::block_on(Gpu::new()).map_err(support::invalid)?,
                };
                let data = prepare(&gpu, dto, &std::sync::atomic::AtomicBool::new(false))
                    .map_err(support::invalid)?;
                Ok((gpu, data))
            }),
            move |s, (gpu, data), _| {
                s.gpu.get_or_insert(gpu);
                let fields = &mut s.shell.flow.fields;
                let Some(doc) = &mut fields.doc else { return };
                let layers = doc
                    .sites
                    .iter()
                    .enumerate()
                    .map(|(i, site)| (site.uid.clone(), i))
                    .collect();
                let resource = brush::slot(layer);
                let surface = brush::Terrain::new(&data);
                fields.terrain = Some(Box::new(ResourcePreview {
                    camera: data.home(),
                    data,
                    selected: None,
                    surface,
                    dirty: vec![],
                    picking: false,
                    wind: layer == WIND,
                    resource,
                    layers,
                    controls: [true; 4],
                    frame: None,
                    bounds: Default::default(),
                    drag: None,
                    error: None,
                }));
            },
        );
    }
    fn close_resource_map(&mut self, city: Option<usize>, cx: &mut Context<Self>) {
        if let Some(mut preview) = self.shell.flow.fields.terrain.take() {
            preview.release(cx);
        }
        if let Some(city) = city {
            self.choose_grid(city, 0, Mode::Inspect, cx);
        }
        cx.notify();
    }
}
fn current(s: &mut Studio) -> Option<&mut ResourcePreview> {
    s.shell.flow.fields.terrain.as_deref_mut()
}
impl ResourcePreview {
    pub(in crate::ui::shell) fn city_title(&self, uid: &str, l: Locale) -> Option<String> {
        self.data
            .sites
            .iter()
            .find(|p| p.uid == uid && p.kind == "city")
            .map(|p| site_name(l, p))
    }
    pub(in crate::ui::shell) fn release(&mut self, cx: &mut Context<Studio>) {
        if let Some((_, image)) = self.frame.take() {
            crate::ui::frame_retirement::retire(cx, image);
        }
    }
    fn draw(&mut self, size: [u32; 2], doc: &Document, cx: &mut Context<Studio>) {
        let Some(engine) = self.data.engine.as_mut() else {
            return;
        };
        engine.constrain(&mut self.camera);
        let shot = Shot {
            size,
            camera: self.camera,
            layers: visible(self.controls, self.resource, self.data.water),
            resource: self.resource,
            opacity: 0.75,
        };
        if !engine.streaming()
            && self.dirty.is_empty()
            && self.frame.as_ref().is_some_and(|v| v.0 == shot)
        {
            return;
        }
        for (site, id) in self.dirty.drain(..) {
            if let Some(site) = doc.sites.get(site) {
                self.surface.upload(engine, site, id);
            }
        }
        let Some(mut engine) = self.data.engine.take() else { return };
        let ticket = self.bounds.clone();
        let task = crate::ui::shell::packages::preview_job::draw(cx.background_executor(), move || {
            let pixels = engine.draw(shot)?;
            let image = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
            Ok((engine, image))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let Some(v) = current(s).filter(|v| Rc::ptr_eq(&ticket, &v.bounds)) else {
                    return;
                };
                match result {
                    Ok((engine, image)) => {
                        v.release(cx);
                        v.frame = Some((shot, image));
                        v.data.engine = Some(engine);
                    }
                    Err(err) => v.error = Some(err.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(in crate::ui::shell) fn show(
        &self,
        p: Palette,
        cx: &Context<Studio>,
        mode: Mode,
        doc: &Document,
    ) -> Div {
        let l = p.language;
        let mut top = row()
            .flex_none()
            .flex_wrap()
            .child(ctl(
                "return-grid",
                l.t("二维网格", "2D grid"),
                false,
                cx,
                |s, _, cx| s.close_resource_map(None, cx),
            ))
            .child(ctl(
                "region-home",
                l.t("复位视角", "Reset view"),
                false,
                cx,
                |s, _, cx| {
                    if let Some(v) = current(s) {
                        v.camera = v.data.home();
                        cx.notify();
                    }
                },
            ));
        if let Some(site) = self.selected.and_then(|i| self.data.sites.get(i)) {
            top = top.child(heading(site_name(l, site)));
            if let Some((_, i)) = self.layers.iter().find(|v| v.0 == site.uid).cloned() {
                top = top.child(ctl(
                    "edit-resource-city",
                    l.t("编辑此城市", "Edit this city"),
                    true,
                    cx,
                    move |s, _, cx| s.close_resource_map(Some(i), cx),
                ));
            }
        }
        let mut layers = row().flex_wrap().flex_none();
        for (i, (zh, en, _)) in KINDS.iter().copied().enumerate() {
            if self.data.available[i] {
                layers = layers.child(ctl(
                    ("resource-preview", i),
                    l.t(zh, en),
                    self.resource == Some(i),
                    cx,
                    move |s, _, cx| {
                        if let Some(v) = current(s) {
                            v.wind = false;
                            v.resource = (v.resource != Some(i)).then_some(i);
                            cx.notify();
                        }
                    },
                ));
            }
        }
        for (id, zh, en) in [
            (WIND, "风向", "Wind"),
            (0x1d716f2e, "辐射", "Radiation"),
            (POLLUTION, "土地污染", "Ground pollution"),
        ] {
            if doc.sites.iter().any(|s| {
                if id == WIND {
                    s.wind.is_some()
                } else {
                    s.grids.iter().any(|g| g.id == id)
                }
            }) {
                let selected = if id == WIND {
                    self.wind
                } else {
                    self.resource == brush::slot(id)
                };
                layers = layers.child(ctl(
                    ("preview-other", id as usize),
                    l.t(zh, en),
                    selected,
                    cx,
                    move |s, _, cx| {
                        if let Some(v) = current(s) {
                            v.wind = !selected && id == WIND;
                            v.resource = if selected { None } else { brush::slot(id) };
                            cx.notify();
                        }
                    },
                ));
            }
        }
        let wind = self.wind;
        let mut switches = row().flex_wrap().flex_none();
        for (i, title) in [
            l.t("地块", "Plots"),
            l.t("植被", "Vegetation"),
            l.t("水面", "Water"),
            l.t("道路", "Roads"),
        ]
        .into_iter()
        .enumerate()
        {
            switches = switches.child(
                Switch::new(("resource-display", i))
                    .label(title)
                    .checked(self.controls[i])
                    .on_click(cx.listener(move |s, on: &bool, _, cx| {
                        if let Some(v) = current(s) {
                            v.controls[i] = *on;
                            cx.notify();
                        }
                    })),
            );
        }
        let overlay = Overlay {
            marks: self
                .data
                .sites
                .iter()
                .enumerate()
                .filter(|_| self.controls[0])
                .map(|(i, site)| Mark {
                    pos: orbit::anchor(site, self.data.sea),
                    gw: site.kind == "greatwork",
                    selected: self.selected == Some(i),
                    text: if wind
                        && let Some(deg) = doc
                            .sites
                            .iter()
                            .find(|s| s.uid == site.uid)
                            .and_then(|s| s.wind)
                    {
                        let arrow = ["↑", "↗", "→", "↘", "↓", "↙", "←", "↖"]
                            [((deg.rem_euclid(360) + 22) / 45) as usize % 8];
                        format!("{}  {arrow} {deg}°", site_name(l, site))
                    } else {
                        site_name(l, site)
                    },
                })
                .collect(),
            origin: self.data.origin,
            span: self.data.extent,
            sea: self.data.sea,
            peak: self.data.peak,
        };
        let bounds = self.bounds.clone();
        let owner = cx.weak_entity();
        let frame = self.frame.clone();
        let hit_labels = Labels::default();
        let painted = hit_labels.clone();
        let canvas = canvas(
            |_, _, _| (),
            move |b, _, w, cx| {
                bounds.set(b);
                if b.size.width <= px(1.) || b.size.height <= px(1.) {
                    return;
                }
                if let Some((shot, image)) = frame {
                    let _ = w.paint_image(b, Corners::default(), image, 0, false);
                    overlay.paint(&painted, b, shot, w, cx, l);
                }
                let size = dimensions(b, w.scale_factor());
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |s, cx| {
                        if s.shell.page == Page::Develop
                            && let Some(doc) = s.shell.flow.fields.doc.as_ref()
                            && let Some(v) = s
                                .shell
                                .flow
                                .fields
                                .terrain
                                .as_mut()
                                .filter(|v| Rc::ptr_eq(&v.bounds, &bounds))
                        {
                            v.draw(size, doc, cx);
                        }
                    });
                });
            },
        )
        .size_full();
        let mut stage = div()
            .id("resource-region-stage")
            .flex_1()
            .min_h_0()
            .bg(rgb(p.bg))
            .overflow_hidden()
            .child(canvas)
            .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                if let Some(v) = current(s) {
                    v.camera
                        .scroll(e.delta.pixel_delta(px(40.)).y.into(), v.data.extent);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left)
                    && current(s).is_some_and(|v| v.picking)
                {
                    brush::apply(s, xy(e.position), false, cx);
                    return;
                }
                if let Some(v) = current(s)
                    && let Some((button, start, last)) = v.drag
                    && e.pressed_button == Some(button)
                {
                    let pos = xy(e.position);
                    if button != MouseButton::Left || pos.distance(start) > 4. {
                        v.camera.drag(
                            pos - last,
                            v.bounds.get().size.height.into(),
                            button == MouseButton::Right,
                        );
                        v.drag = Some((button, start, pos));
                        cx.notify();
                    }
                }
            }));
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            let labels = hit_labels.clone();
            stage = stage
                .on_mouse_down(
                    button,
                    cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                        if button == MouseButton::Left && mode != Mode::Inspect {
                            brush::apply(s, xy(e.position), true, cx);
                            return;
                        }
                        if let Some(v) = current(s) {
                            let pos = xy(e.position);
                            v.drag = Some((button, pos, pos));
                        }
                    }),
                )
                .on_mouse_up_out(
                    button,
                    cx.listener(|s, _, _, _| {
                        s.finish_region_stroke();
                        if let Some(v) = current(s) {
                            v.picking = false;
                            v.drag = None;
                        }
                    }),
                )
                .on_mouse_up(
                    button,
                    cx.listener(move |s, e: &MouseUpEvent, _, cx| {
                        s.finish_region_stroke();
                        let Some(v) = current(s) else { return };
                        v.picking = false;
                        if let Some((MouseButton::Left, start, last)) = v.drag.take()
                            && button == MouseButton::Left
                            && start == last
                            && start.distance(xy(e.position)) <= 4.
                            && let Some((shot, _)) = &v.frame
                        {
                            let b = v.bounds.get();
                            let uv = (xy(e.position) - xy(b.origin))
                                / Vec2::new(b.size.width.into(), b.size.height.into());
                            v.selected = labels.hit(xy(e.position)).or_else(|| {
                                shot.camera
                                    .hit(uv, shot.aspect(), &v.data.sites, v.data.sea)
                            });
                            if let Some(city) = v.selected.and_then(|i| v.data.sites.get(i))
                                && let Some((_, i)) =
                                    v.layers.iter().find(|(uid, _)| uid == &city.uid).cloned()
                            {
                                s.choose_grid(i, s.shell.flow.fields.layer, Mode::Inspect, cx);
                            }
                            cx.notify();
                        }
                    }),
                );
        }
        panel(p)
            .flex_1()
            .when_some(self.error.as_ref(), |d, e| d.child(crate::ui::feedback::banner(p, e)))
            .child(top)
            .child(layers)
            .child(stage)
            .child(switches)
            .when(self.frame.is_none() && self.error.is_none(), |d| {
                d.child(muted(p, l.t("正在生成地区预览…", "Rendering region…")))
            })
    }
}

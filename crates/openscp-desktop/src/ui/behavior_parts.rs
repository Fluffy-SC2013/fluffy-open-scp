//! AssetComponentLibrary.vue / workbenchDecals.createPlacedDecal.
//! Resolve package aliases inside the editor lease. Persist decal source
//! paths and the complete placement data, never the package handle itself.
use super::*;
use service::{decal_library, package_service};
#[path = "behavior_layout.rs"]
pub(super) mod layout;
#[path = "behavior_performance.rs"]
pub(in crate::ui::shell) mod performance;
#[path = "behavior_prop_layout.rs"]
mod prop_layout;
pub(super) use layout::surface_click;
use std::{cell::Cell, rc::Rc};

#[path = "behavior_decal_shelf.rs"]
mod designs;
#[derive(Default)]
pub(super) struct Library {
    gallery: packages::ProjectGallery,
    pub(super) shelf: lot::shelves::Shelf,
    pub(super) prepared: Option<(
        crate::ui::shell::studio_tools::raster::project::Target,
        Value,
    )>,
    designs: Vec<Option<Arc<RenderImage>>>,
    pub kind: usize,
    pub(super) performance: usize,
    pub(super) effects: Vec<sc_store::EffectAnnotation>,
    effect_collapsed: std::collections::HashSet<String>,
    query: Option<Entity<InputState>>,
    props: Vec<Value>,
    prop_collapsed: [bool; prop_groups::COUNT],
    loaded_directory: Option<String>,
    loaded: bool,
    pub(super) selected: Option<Value>,
    pub(super) dragging: Option<Value>,
    z: i32,
    light_height: Option<i32>,
    mode: layout::Placement,
    auto: prop_layout::Layout,
    missed: bool,
}
impl Library {
    fn elevation(&self, is_light: bool) -> i32 {
        if is_light {
            self.light_height.unwrap_or(4)
        } else {
            self.z
        }
    }
    fn adjust_height(&mut self, delta: i32) {
        if self.kind == 0 {
            self.light_height = Some(self.elevation(true) + delta);
        } else {
            self.z += delta;
        }
    }
    pub(super) fn project_art(&mut self, base: &BehaviorSource) {
        self.shelf = lot::shelves::Shelf::read(base);
        self.designs = designs::thumbs(&base.authored);
    }
    fn query(&self, cx: &App) -> String {
        self.query
            .as_ref()
            .map(|q| val(q, cx).trim().to_lowercase())
            .unwrap_or_default()
    }
    fn search_field(&self, p: Palette, title: &'static str) -> Div {
        stack()
            .gap_1()
            .flex_none()
            .child(muted(p, title))
            .when_some(self.query.as_ref(), |d, q| d.child(Input::new(q)))
    }
}
/// Keep placeholders in sync with the active locale without replacing the
/// field entity or losing text when the user switches languages.
pub(super) fn translated_input(
    w: &mut Window,
    cx: &mut Context<Studio>,
    zh: &'static str,
    en: &'static str,
    rows: usize,
) -> Entity<InputState> {
    cx.new(|cx| {
        cx.observe_global_in::<Palette>(w, move |state: &mut InputState, w, cx| {
            let hint = cx.global::<Palette>().language.t(zh, en);
            state.set_placeholder(hint, w, cx);
        })
        .detach();
        let hint = cx.global::<Palette>().language.t(zh, en);
        let input = InputState::new(w, cx).placeholder(hint);
        if rows > 1 {
            input.multi_line(true).rows(rows)
        } else {
            // A single-line GPUI Input propagates Enter after PressEnter.
            // Reject the resulting text event, just like a browser input.
            input.validate(|value, _| !value.contains(['\r', '\n']))
        }
    })
}
pub(super) fn activate(s: &mut Studio, w: &mut Window, cx: &mut Context<Studio>, n: usize) {
    let selected = s.editor_directory();
    if n == 1 {
        prop_layout::init(s, w, cx);
    }
    let query = if n == 1 {
        translated_input(w, cx, "搜索模型…", "Search models…", 1)
    } else if n == 4 {
        translated_input(
            w,
            cx,
            "搜索标签 / 效果 TGI / 批注…",
            "Search tags / effect TGI / notes…",
            1,
        )
    } else {
        field(w, cx, "")
    };
    cx.subscribe(&query, |_, _, e: &gpui_component::input::InputEvent, cx| {
        if matches!(e, gpui_component::input::InputEvent::Change) {
            cx.notify();
        }
    })
    .detach();
    s.edit_behavior(cx, |b, _| {
        b.assets.section = if n == 5 {
            Section::Paths
        } else {
            Section::Parts
        };
        let lib = &mut b.assets.parts;
        lib.kind = n;
        lib.selected = None;
        lib.query = Some(query);
    });
    if n == 4 {
        s.read_service(
            cx,
            |a| {
                a.block_on(service::effect_annotations::effect_annotations_list(
                    &a.state, None,
                ))
            },
            |s, entries, cx| {
                s.edit_behavior(cx, |b, _| b.assets.parts.effects = entries);
            },
        );
    } else if n == 1
        && selected.as_ref().is_some_and(|d| !d.is_empty())
        && s.shell
            .flow
            .behavior
            .as_ref()
            .is_some_and(|b| !b.assets.parts.loaded || b.assets.parts.loaded_directory != selected)
    {
        load(s, cx, selected);
    }
}
fn load(s: &mut Studio, cx: &mut Context<Studio>, selected: Option<String>) {
    if let Some(b) = s.shell.flow.behavior.as_mut() {
        b.assets.parts.loaded = false;
        b.assets.parts.loaded_directory = selected.clone();
    }
    let dir = selected.clone();
    s.read_service(
        cx,
        move |a| {
            let dir = dir
                .or(a
                    .block_on(service::settings::settings_get(&a.state))?
                    .game_data_path)
                .unwrap_or_default();
            studio_tools::scope::acquire(a, dir, false, |_| {
                let props = a.block_on(package_service::list_prop_bin_catalog(&a.state))?;
                Ok(array(&serde_json::to_value(props).map_err(support::invalid)?).to_vec())
            })
        },
        move |s, props, cx| {
            s.edit_behavior(cx, |b, _| {
                let lib = &mut b.assets.parts;
                if lib.loaded_directory == selected {
                    lib.props = props;
                    lib.loaded = true;
                }
            });
        },
    );
}
#[path = "behavior_prop_groups.rs"]
mod prop_groups;
#[path = "behavior_effect_library.rs"]
mod effect_library;
#[cfg(test)]
fn catalog(
    a: &Services,
    selected: Option<String>,
) -> Result<(Vec<Value>, Vec<Value>), CommandError> {
    let dir = selected
        .or(a
            .block_on(service::settings::settings_get(&a.state))?
            .game_data_path)
        .unwrap_or_default();
    studio_tools::scope::acquire(a, dir, false, |scope| {
        let props = a.block_on(package_service::list_prop_bin_catalog(&a.state))?;
        let props = serde_json::to_value(props).map_err(support::invalid)?;
        let list = serde_json::to_value(a.block_on(decal_library::list_decal_library(&a.state))?)
            .map_err(support::invalid)?;
        let mut out = vec![];
        for package in array(&list) {
            let Some(path) = package["path"].as_str() else {
                continue;
            };
            if !scope.packages.iter().any(|alias| alias.path == path) {
                continue;
            }
            let Some(id) = package["packageId"].as_u64() else {
                continue;
            };
            let file = a.package(id)?;
            for row in array(&package["atlases"]) {
                let atlas: &Value = &row["tgi"];
                let tgi: package_service::TgiDto =
                    serde_json::from_value(atlas.clone()).map_err(support::invalid)?;
                let Some(entry) = file.entry(tgi.into()) else {
                    continue;
                };
                let Ok(bytes) = file.read(entry) else {
                    continue;
                };
                let Ok(dict) = sc_properties::DecalDictionary::parse(&bytes) else {
                    continue;
                };
                for entry in dict.entries {
                    if let Some(key) = entry.id {
                        out.push(json!({"source":{"packagePath":path,"atlas":atlas},"id":{"typeId":key.type_id,"group":key.group,"instance":key.instance},"placement":true}));
                    }
                }
            }
        }
        Ok((array(&props).to_vec(), out))
    })
}
fn decal(
    a: &Services,
    row: Value,
    l: Locale,
    selected: Option<String>,
) -> Result<Value, CommandError> {
    let dir = selected
        .or(a
            .block_on(service::settings::settings_get(&a.state))?
            .game_data_path)
        .unwrap_or_default();
    studio_tools::scope::acquire(a, dir, false, |_| {
        let request = serde_json::from_value(row.clone()).map_err(support::invalid)?;
        let result = serde_json::to_value(
            a.block_on(decal_library::resolve_workbench_decal(&a.state, request))?,
        )
        .map_err(support::invalid)?;
        let place = &result["placement"];
        if array(&place["basis"]).len() != 9 {
            return Err(support::invalid(l.t(
                "该贴花缺少原版放置数据。",
                "This decal lacks native placement data.",
            )));
        }
        Ok(
            json!({"kind":"decal","_neon":result["texture"]["materialInstance"]==0x73684efcu32, "decalId":row["id"],"decalSource":result["source"],"category":place["category"],"scale":place["scale"],"depth":place["depth"],"materialData":place["materialData"],"transform":{"matrix":place["basis"]},"fields":[]}),
        )
    })
}
pub(super) fn light(kind: &str) -> Value {
    // The local Y vector is the light direction. A new spotlight above the
    // ground points down, not horizontally past the clicked position.
    let mut lamp = json!({"kind":"light","lightType":kind,"color":[1,1,1],"outerRadius":if kind=="Point"{8}else{6},
           "innerRadius":null,"diffuse":null,"length":if kind=="Point"{None}else{Some(12)},
           "cullDistance":"Far","isVolumetric":kind=="Spot","volumetricStrength":if kind=="Spot"{1}else{0},"debugName":null,"fields":[]});
    if kind == "Spot" {
        lamp["transform"] = json!({"matrix":[1,0,0,0,0,-1,0,1,0]});
    }
    lamp
}
// DLC0 48F0C000:163B7AD8. Each of the three adjacent roof panels is a
// separate transform (rows 7, 11 and 12), all referencing prototype zero.
pub(super) const SOLAR_PANEL: u32 = 0xFDBC_38F2;

impl Library {
    pub(super) fn placing_on_surface(&self) -> bool {
        self.selected.as_ref().is_some_and(|u| self.mode.surface || solar(u))
    }
}

fn solar(unit: &Value) -> bool {
    unit["resourceId"].as_u64() == Some(u64::from(SOLAR_PANEL))
}

fn prop(row: &Value) -> Value {
    let bin = match row["resourceId"].as_u64() {
        Some(0x14984c6b | 0x41c2d443) => 9,
        Some(0x14984c6a | 0xc8b42548) => 10,
        Some(0x14984c69 | 0xc8b4254b) => 11,
        Some(0x14984c68 | 0xc8b4254a) => 12,
        Some(0x0ab4dfe1..=0x0ab4dfe3) => 0,
        _ if solar(row) => 2,
        _ => 1,
    };
    let mut unit = json!({"kind":"prop","resourceId":row["resourceId"],"modelTgi":row["model"],"modelPackageId":row["modelPackageId"],"modelPackagePath":row["modelPackagePath"],"bin":bin,"slot":null,"scale":null,"fields":[]});
    if solar(row) {
        unit["scale"] = json!(0.91);
        unit["slot"] = json!(0);
    }
    unit
}
pub(super) fn place(data: &mut Value, mut template: Value, at: [f32; 3]) {
    if template["kind"] == "performance" {
        return performance::place_anchors(data, &template["preset"], at);
    }
    if let Some(object) = template.as_object_mut() {
        object.remove("_neon");
    }
    let mut matrix = array(&template["transform"]["matrix"]).to_vec();
    if matrix.len() != 9 {
        matrix = vec![
            json!(1),
            json!(0),
            json!(0),
            json!(0),
            json!(1),
            json!(0),
            json!(0),
            json!(0),
            json!(1),
        ];
    }
    matrix.extend(at.map(|x| json!(x)));
    template["transform"] = json!({"matrix":matrix});
    append(data, template);
}

pub(super) fn append(data: &mut Value, template: Value) {
    if data["pendingScene"].is_null() {
        data["pendingScene"] =
            json!({"format":"openscp.blend-scene/1","units":[],"errors":[],"lot":null});
    }
    if data["pendingScene"]["units"].is_null() {
        data["pendingScene"]["units"] = json!([]);
    }
    if let Some(rows) = data["pendingScene"]["units"].as_array_mut() {
        rows.push(template);
    }
}
fn drag_source(button: Stateful<Div>, template: Value, cx: &Context<Studio>) -> Stateful<Div> {
    button.on_mouse_down(
        MouseButton::Left,
        cx.listener(move |s, _, _, cx| {
            if let Some(b) = s.shell.flow.behavior.as_mut()
                && !b.assets.locked
                && b.assets.native.is_none()
            {
                b.assets.parts.dragging = Some(template.clone());
                b.assets.tap = None;
                cx.notify();
            }
        }),
    )
}
impl Studio {
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub(in crate::ui::shell) fn smoke_decals(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        assert!(self.smoke && self.shell_test);
        self.shell
            .flow
            .behavior
            .as_mut()
            .unwrap()
            .assets
            .editing_primary = true;
        activate(self, w, cx, 2);
    }
    pub(in crate::ui::shell) fn studio_gallery(&self) -> Option<&packages::ProjectGallery> {
        Some(&self.shell.flow.behavior.as_ref()?.assets.parts.gallery)
    }
    pub(in crate::ui::shell) fn studio_gallery_mut(
        &mut self,
    ) -> Option<&mut packages::ProjectGallery> {
        Some(&mut self.shell.flow.behavior.as_mut()?.assets.parts.gallery)
    }
    pub(in crate::ui::shell) fn project_decal_drag(
        button: Stateful<Div>,
        template: Value,
        cx: &Context<Studio>,
    ) -> Stateful<Div> {
        drag_source(button, template, cx)
    }
}
/// Drop resolves a game-library decal only after a valid viewport release.
pub(super) fn drop_component(
    s: &mut Studio,
    template: Value,
    pointer: Vec2,
    shift: bool,
    cx: &mut Context<Studio>,
) {
    if let Some(row) = template.get("_decal").cloned() {
        let dir = s.editor_directory();
        let l = s.language;
        s.read_service(
            cx,
            move |a| decal(a, row, l, dir),
            move |s, unit, cx| {
                s.edit_behavior(cx, |b, _| layout::place_at(b, unit, pointer, shift));
            },
        );
    } else {
        s.edit_behavior(cx, |b, _| layout::place_at(b, template, pointer, shift));
    }
}
fn choose(s: &mut Studio, cx: &mut Context<Studio>, template: Value) {
    s.edit_behavior(cx, |b, _| b.assets.parts.selected = Some(template));
}
fn draw(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> impl IntoElement {
    let d = &b.draft.data;
    let size =
        Vec2::from(serde_json::from_value::<[f32; 2]>(d["lotSize"].clone()).unwrap_or([32.; 2]))
            .max(Vec2::ONE);
    let centers: Vec<_> = array(&d["pendingScene"]["units"])
        .iter()
        .filter_map(|row| {
            let m = &row["transform"]["matrix"];
            Some((
                Vec2::new(m[9].as_f64()? as f32, -m[10].as_f64()? as f32),
                row["kind"] == "light",
            ))
        })
        .collect();
    let dims = Rc::new(Cell::new((Vec2::ZERO, 0f32)));
    let bounds = dims.clone();
    let board = canvas(
        |_, _, _| (),
        move |box_, _, w, _| {
            let extent = Vec2::new(box_.size.width.into(), box_.size.height.into());
            let scale = ((extent - Vec2::splat(16.)) / size).min_element();
            let center = Vec2::new(box_.origin.x.into(), box_.origin.y.into()) + extent * 0.5;
            dims.set((center, scale));
            let rect = |pt: Vec2, wh: Vec2| {
                Bounds::new(
                    point(px(pt.x - wh.x / 2.), px(pt.y - wh.y / 2.)),
                    gpui::size(px(wh.x), px(wh.y)),
                )
            };
            w.paint_quad(fill(rect(center, size * scale), rgb(p.active)));
            for (pt, lit) in centers {
                w.paint_quad(fill(
                    rect(center + pt * scale, Vec2::splat(6.)),
                    rgb(if lit { 0xfec44f } else { p.brand }),
                ));
            }
        },
    )
    .size_full();
    div()
        .id("parts-lot")
        .debug_selector(|| "parts-lot".into())
        .h(px(260.))
        .w_full()
        .flex_none()
        .bg(rgb(p.bg))
        .child(board)
        .on_click(cx.listener(move |s, e: &ClickEvent, _, cx| {
            let (center, scale) = bounds.get();
            if scale <= 0. {
                return;
            }
            let pt = (Vec2::new(e.position().x.into(), e.position().y.into()) - center) / scale;
            if (pt.abs() - size * 0.5).max_element() > 0. {
                return;
            }
            s.edit_behavior(cx, |b, _| {
                if !b.assets.locked
                    && let Some(template) = b.assets.parts.selected.clone()
                {
                    let z = b.assets.parts.elevation(template["kind"] == "light") as f32;
                    let points = layout::batch(&b.assets.parts, pt, size);
                    b.mutate(|d| {
                        for pos in points {
                            place(&mut d.data, template.clone(), [pos.x, -pos.y, z]);
                        }
                    });
                }
            });
        }))
}
fn end_placement(l: Locale, cx: &Context<Studio>) -> Stateful<Div> {
    ctl(
        "parts-end-placement",
        l.t("结束放置", "Done"),
        false,
        cx,
        |s, _, cx| {
            s.edit_behavior(cx, |b, _| {
                b.assets.parts.selected = None;
                b.assets.parts.missed = false;
            })
        },
    )
    .debug_selector(|| "parts-end-placement".into())
}

pub(super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let lib = &b.assets.parts;
    let mut tools = row().flex_wrap();
    for (n, name, icon) in [
        (1, l.t("道具", "Props"), "Box"),
        (2, l.t("贴花", "Decals"), "Image"),
        (3, l.t("演出", "Performances"), "MapPin"),
        (4, l.t("效果", "Effects"), "Zap"),
        (5, l.t("路径", "Paths"), "Spline"),
        (0, l.t("灯光", "Lights"), "Lightbulb"),
    ] {
        let active = if b.assets.section == Section::Paths {
            n == 5
        } else {
            lib.kind == n
        };
        tools = tools.child(
            row()
                .id(("parts-tab", n))
                .debug_selector(move || {
                    if n == 5 {
                        "asset-paths".into()
                    } else {
                        format!("parts-tab-{n}")
                    }
                })
                .h(px(28.))
                .gap_1()
                .px_1()
                .cursor_pointer().map(crate::ui::pressable)
                .text_size(px(11.))
                .text_color(rgb(if active { p.primary } else { p.muted }))
                .when(active, |d| d.border_b_2().border_color(rgb(p.primary)))
                .child(asset_icon(icon, 12.))
                .child(name)
                .on_click(cx.listener(move |s, _: &ClickEvent, w, cx| activate(s, w, cx, n))),
        );
    }
    let mut card = panel(p).flex_none().child(tools);
    if lib.kind == 2 && b.assets.section == Section::Parts {
        return card.child(designs::view(b, p, cx));
    }
    if b.assets.section == Section::Paths {
        return card.child(paths::view(b, p, cx));
    }
    if lib.kind == 0 {
        let mut lights = row().flex_wrap();
        for (i, (kind, title)) in [
            ("Point", l.t("点光源", "Point")),
            ("Spot", l.t("聚光灯", "Spot")),
            ("Line", l.t("线光源", "Line")),
        ]
        .into_iter()
        .enumerate()
        {
            lights = lights.child(
                drag_source(
                    ctl(
                        ("parts-light", i),
                        title,
                        lib.selected
                            .as_ref()
                            .is_some_and(|s| s["lightType"] == kind),
                        cx,
                        move |s, _, cx| choose(s, cx, light(kind)),
                    ),
                    light(kind),
                    cx,
                )
                .debug_selector(move || format!("parts-light-{i}")),
            );
        }
        card = card
            .child(
                tool_header("Lightbulb", l.t("手动放置", "Manual placement"))
                    .child(div().flex_1())
                    .when(lib.selected.is_some(), |d| d.child(end_placement(l, cx))),
            )
            .child(lights);
    } else if lib.kind == 3 {
        card = card.child(performance::view(b, p, cx));
    } else if lib.kind == 4 {
        return effect_library::view(card, b, p, cx);
    } else if lib.kind == 5 {
        return card.child(paths::view(b, p, cx));
    } else if !lib.loaded {
        card = card.child(ctl(
            "parts-load",
            l.t("读取游戏资源库", "Load game library"),
            false,
            cx,
            |s, _, cx| load(s, cx, s.editor_directory()),
        ));
    } else {
        card = card
            .when_some(lib.query.as_ref(), |d, q| {
                d.child(
                    div()
                        .debug_selector(|| "parts-prop-search".into())
                        .child(Input::new(q)),
                )
            })
            .child(prop_groups::view(b, p, cx));
    }
    if lib.selected.is_none() {
        if lib.kind == 0 {
            return card
                .child(muted(
                    p,
                    l.t(
                        "拖到主视口放置，或选择灯型后在地块图上布灯。",
                        "Drag into the viewport or select a type to place lights on the Lot plan.",
                    ),
                ))
                .child(layout::auto_lights(b, p, cx));
        }
        if lib.kind == 1 {
            return card.child(muted(
                p,
                l.t(
                    "将道具拖入场景，或单击道具开始放置。",
                    "Drag a prop into the scene or click it to start placing.",
                ),
            ));
        }
        return card.child(muted(
            p,
            l.t(
                "选择组件后在地块上点击放置。",
                "Choose a component and click the Lot to place it.",
            ),
        ));
    }
    placement_controls(card, b, p, cx)
}
fn placement_controls(card: Div, b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let lib = &b.assets.parts;
    let l = p.language;
    // The roof brush uses a model hit, not the Lot plan's height or grid.
    if lib.selected.as_ref().is_some_and(solar) {
        let hint = if lib.missed {
            l.t("请点在建筑屋顶上。", "Click on the roof of the building.")
        } else {
            l.t("单击屋顶放置", "Click the roof to place")
        };
        return card.child(
            row()
                .justify_between()
                .child(muted(p, hint).when(lib.missed, |d| d.text_color(rgb(p.danger))))
                .child(end_placement(l, cx)),
        );
    }
    card.child(
        row()
            .child(muted(
                p,
                format!(
                    "{}  {} m",
                    if lib.mode.surface {
                        l.t("表面偏移", "Surface offset")
                    } else {
                        l.t("高度", "Height")
                    },
                    lib.elevation(lib.kind == 0)
                ),
            ))
            .child(ctl("parts-down", "−", false, cx, |s, _, cx| {
                s.edit_behavior(cx, |b, _| b.assets.parts.adjust_height(-1))
            }))
            .child(ctl("parts-up", "+", false, cx, |s, _, cx| {
                s.edit_behavior(cx, |b, _| b.assets.parts.adjust_height(1))
            })),
    )
    .child(layout::tools(b, p, cx))
    // Keep the placement surface immediately below the active brush. The
    // automatic lighting controls must not push it below the viewport.
    .child(draw(b, p, cx))
    .when(lib.kind == 0, |d| d.child(layout::auto_lights(b, p, cx)))
}

#[cfg(test)]
mod tests {
    use super::{Locale, catalog, decal, place, prop, service, workflow};
    #[test]
    #[ignore = "requires OPENSCP_GAME_DATA"]
    fn studio_prop_groups_and_project_only_decal_shelf() {
        use super::{Arc, Page, Palette, Studio, apply_controls, mod_project_list};
        use gpui::{AppContext, TestAppContext, VisualTestContext, px};
        fn click(cx: &mut VisualTestContext, id: &'static str) {
            let bounds = cx.debug_bounds(id).expect(id);
            assert!(
                bounds.size.width > px(0.)
                    && bounds.size.height > px(0.)
                    && bounds.bottom() <= px(1150.),
                "{id} {bounds:?}"
            );
            cx.simulate_click(bounds.center(), Default::default());
            cx.run_until_parked();
        }
        let (_, services, project) = super::super::super::tests::isolated();
        services
            .block_on(service::settings::settings_set_game_directory(
                &services.state,
                service::settings::GameDirectoryRequest {
                    path: std::env::var("OPENSCP_GAME_DATA").unwrap(),
                },
            ))
            .unwrap();
        let selected = services
            .block_on(mod_project_list(&services.state))
            .unwrap()
            .into_iter()
            .find(|p| p.rel_path == project)
            .unwrap();
        let mut app = TestAppContext::single();
        app.update(|cx| {
            gpui_component::init(cx);
            apply_controls(Palette::new(Locale(false), true), cx);
        });
        let mut handle = None;
        let (_, cx) = app.add_window_view(|w, cx| {
            let view = cx.new(|cx| {
                let mut s = Studio::new(w, cx);
                s.smoke = true;
                s.shell.services = Some(Arc::new(services));
                s.shell.compact = true;
                s
            });
            handle = Some(view.clone());
            gpui_component::Root::new(view, w, cx)
        });
        let view = handle.unwrap();
        cx.simulate_resize(gpui::size(px(1350.), px(1150.)));
        cx.update(|w, cx| view.update(cx, |s, cx| s.go(Page::Projects, w, cx)));
        cx.run_until_parked();
        cx.update(|w, cx| {
            view.update(cx, |s, cx| {
                s.choose_project(selected, cx);
                s.focus.focus(w);
            })
        });
        cx.run_until_parked();
        click(cx, "repo-develop");
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert_eq!(s.shell.page, Page::Develop, "{:?}", s.failed);
            assert_eq!(s.shell.project.kind_name, "assets");
            assert!(s.failed.is_none(), "{:?}", s.failed);
            assert!(s.shell.flow.doc.is_some());
        });
        click(cx, "asset-behavior");

        click(cx, "asset-parts");
        let count = cx.update(|_, cx| {
            view.read(cx)
                .shell
                .flow
                .behavior
                .as_ref()
                .unwrap()
                .assets
                .parts
                .props
                .len()
        });
        assert!(count > 8);
        let mut last_y = px(0.);
        for i in 0..super::prop_groups::COUNT {
            let header = cx
                .debug_bounds(format!("parts-prop-group-{i}").leak())
                .unwrap();
            assert!(
                header.origin.y > last_y,
                "Prop groups must follow catalog order"
            );
            last_y = header.origin.y;
        }
        let first = cx.debug_bounds("parts-prop-0").unwrap();
        let second = cx.debug_bounds("parts-prop-1").unwrap();
        let third = cx.debug_bounds("parts-prop-2").unwrap();
        assert_eq!(first.origin.y, third.origin.y);
        assert!(
            first.right() < second.origin.x
                && second.right() < third.origin.x
                && first.size.height >= px(58.)
        );
        eprintln!("Prop catalog: {count}, first three cells: {first:?}, {second:?}, {third:?}");
        for expect in [true, false] {
            click(cx, "parts-prop-group-0");
            cx.update(|_, cx| {
                assert_eq!(
                    view.read(cx)
                        .shell
                        .flow
                        .behavior
                        .as_ref()
                        .unwrap()
                        .assets
                        .parts
                        .prop_collapsed[0],
                    expect
                )
            });
        }
        click(cx, "parts-prop-search");
        cx.simulate_keystrokes("s o l a r");
        cx.run_until_parked();
        let panel = cx.update(|_, cx| {
            let lib = &view.read(cx).shell.flow.behavior.as_ref().unwrap().assets.parts;
            assert_eq!(lib.query(cx), "solar");
            lib.props.iter().position(super::solar).expect("roof panel")
        });
        let panel_id: &'static str = format!("parts-prop-{panel}").leak();
        let tile = cx.debug_bounds(panel_id).unwrap();
        assert_eq!(
            tile.size, first.size,
            "A single result still occupies one grid cell"
        );
        click(cx, "parts-prop-group-4");
        cx.update(|_, cx| {
            assert!(
                view.read(cx)
                    .shell
                    .flow
                    .behavior
                    .as_ref()
                    .unwrap()
                    .assets
                    .parts
                    .prop_collapsed[4]
            );
        });
        click(cx, "parts-prop-group-4");
        for english in [true, false] {
            cx.update(|_, cx| {
                view.update(cx, |s, cx| {
                    s.change_language(cx);
                    assert_eq!(s.language.0, english);
                })
            });
            cx.run_until_parked();
            // The English sidebar has a wider minimum. In both locales each
            // tile must still occupy a third of this group's available width.
            let item = cx.debug_bounds(panel_id).unwrap();
            let group = cx.debug_bounds("parts-prop-group-4").unwrap();
            let cell = (f32::from(group.size.width) - 2. * 5.) / 3.;
            assert!((f32::from(item.size.width) - cell).abs() < 1.);
            assert_eq!(item.size.height, first.size.height);
            assert_eq!(item.origin.x, group.origin.x);
        }
        click(cx, panel_id);
        cx.update(|_, cx| {
            let lib = &view.read(cx).shell.flow.behavior.as_ref().unwrap().assets.parts;
            let unit = lib.selected.as_ref().expect("active brush");
            assert_eq!(unit["resourceId"], 0xFDBC_38F2u32);
            assert_eq!(unit["modelTgi"]["instance"], 0xFC84_C357u32);
            assert_eq!(unit["scale"], 0.91);
        });
        click(cx, "parts-end-placement");
        cx.update(|_, cx| {
            let lib = &view
                .read(cx)
                .shell
                .flow
                .behavior
                .as_ref()
                .unwrap()
                .assets
                .parts;
            assert!(lib.selected.is_none());
            assert_eq!(lib.query(cx), "solar");
        });
        click(cx, "parts-tab-2");
        assert!(cx.debug_bounds("draw-project-decal-1").is_some());
        assert!(cx.debug_bounds("draw-project-decal-2").is_some());
        // The native 0xC67FB185 group must not appear in this tab.
        assert!(cx.debug_bounds("decal-group-3330257285").is_none());
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert!(s.studio_gallery().unwrap().needs(&s.editor_directory()));
            assert!(s.shell.tools.studio_viewer.is_none());
        });
    }
    #[test]
    #[ignore = "requires OPENSCP_GAME_DATA"]
    fn studio_library_props_and_decal_from_source_package() {
        let (_, a, project) = super::super::super::tests::isolated();
        a.block_on(service::settings::settings_set_game_directory(
            &a.state,
            service::settings::GameDirectoryRequest {
                path: std::env::var("OPENSCP_GAME_DATA").unwrap(),
            },
        ))
        .unwrap();
        let (props, decals) = catalog(&a, None).unwrap();
        eprintln!("{} props {} decals", props.len(), decals.len());
        let p = prop(&props[0]);
        let mut chosen = None;
        for entry in decals.iter().take(24) {
            if let Ok(unit) = decal(&a, entry.clone(), Locale(false), None) {
                chosen = Some(unit);
                break;
            }
        }
        let decal = chosen.expect("missing source placement");
        let (base, _) = workflow::asset_draft(&a, &project).unwrap();
        let mut data = base.authored.clone();
        place(&mut data, p, [0., 0., 0.]);
        place(&mut data, decal.clone(), [1., 2., 0.]);
        let panel = prop(props.iter().find(|row| super::solar(row)).unwrap());
        for x in [34., 37.5, 41.] {
            place(&mut data, panel.clone(), [x, -27., 24.]);
        }
        let (saved, _) = workflow::check_behavior(&a, &project, &base, data, true).unwrap();
        let result: serde_json::Value = serde_json::from_slice(&saved.revision).unwrap();
        assert_eq!(result["units"][0]["kind"], "prop");
        assert_eq!(result["units"][1]["decalId"], decal["decalId"]);
        assert_eq!(result["units"][1]["decalSource"], decal["decalSource"]);
        for (i, x) in [34., 37.5, 41.].into_iter().enumerate() {
            let unit = &result["units"][i + 2];
            assert!(super::solar(unit));
            assert_eq!(unit["bin"], 2);
            assert_eq!(unit["slot"], 0);
            assert_eq!(unit["scale"], 0.91);
            assert_eq!(unit["transform"]["matrix"][9], x);
        }
    }
}

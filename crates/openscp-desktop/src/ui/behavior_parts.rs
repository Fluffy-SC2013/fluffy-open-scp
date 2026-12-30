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
    query: Option<Entity<InputState>>,
    props: Vec<Value>,
    prop_collapsed: [bool; 4],
    loaded_directory: Option<String>,
    loaded: bool,
    selected: Option<Value>,
    pub(super) dragging: Option<Value>,
    z: i32,
    mode: layout::Placement,
    auto: prop_layout::Layout,
    missed: bool,
}
impl Library {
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
        s.service(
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
    } else if n == 2 {
        s.project_list_decals(cx, selected);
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
    s.service(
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
fn effect_cards(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let lib = &b.assets.parts;
    let l = p.language;
    let q = lib.query(cx);
    let mut groups = std::collections::BTreeMap::<&str, Vec<((u32, u32, u32), &str)>>::new();
    for e in &lib.effects {
        if !format!("{} {} {:08x}", e.tag, e.note, e.instance)
            .to_lowercase()
            .contains(&q)
        {
            continue;
        }
        let key = (e.type_id, e.group_id, e.instance);
        let entries = groups.entry(&e.tag).or_default();
        if let Some(entry) = entries.iter_mut().find(|row| row.0 == key) {
            if !e.note.is_empty() {
                entry.1 = &e.note;
            }
        } else {
            entries.push((key, &e.note));
        }
    }
    let mut sorted = groups.into_iter().collect::<Vec<_>>();
    sorted.sort_by_key(|g| std::cmp::Reverse(g.1.len()));
    let mut d = stack().gap_1().child(lib.search_field(
        p,
        l.t("搜索标签、批注或效果 ID", "Search tags, notes or effect ID"),
    ));
    if sorted.is_empty() {
        d = d.child(muted(
            p,
            if lib.effects.is_empty() {
                l.t(
                    "暂无效果标签。在资源属性查看器中为效果添加标签。",
                    "No effect tags yet. Tag an effect in the property viewer.",
                )
            } else {
                l.t("无匹配的效果", "No matching effects")
            },
        ));
    }
    let mut index = 0;
    for (name, group) in sorted {
        d = d.child(heading(format!("{}  {}", name, group.len())));
        for ((t, g, i), note) in group {
            let selected = lib.selected.as_ref().is_some_and(|v| {
                v["effectId"]["instance"] == i
                    && v["effectId"]["typeId"] == t
                    && v["effectId"]["group"] == g
            });
            let payload = json!({"kind":"effect","effectId":{"typeId":t,"group":g,"instance":i},"externalId":null,"enabled":true,"fields":[]});
            d=d.child(drag_source(ctl(("parts-effect",index),format!("0x{i:08X}  {note}"),selected,cx,move|s,_,cx|{
                choose(s,cx,payload.clone());
            }),json!({"kind":"effect","effectId":{"typeId":t,"group":g,"instance":i},"externalId":null,"enabled":true,"fields":[]}),cx).debug_selector(move||format!("parts-effect-{index}")));
            index += 1usize;
        }
    }
    d
}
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
    json!({"kind":"light","lightType":kind,"color":[1,1,1],"outerRadius":if kind=="Point"{8}else{6},
           "innerRadius":null,"diffuse":null,"length":if kind=="Point"{None}else{Some(12)},
           "cullDistance":"Far","isVolumetric":kind=="Spot","volumetricStrength":if kind=="Spot"{1}else{0},"debugName":null,"fields":[]})
}
fn prop(row: &Value) -> Value {
    let bin = match row["resourceId"].as_u64() {
        Some(0x14984c6b | 0x41c2d443) => 9,
        Some(0x14984c6a | 0xc8b42548) => 10,
        Some(0x14984c69 | 0xc8b4254b) => 11,
        Some(0x14984c68 | 0xc8b4254a) => 12,
        Some(0x0ab4dfe1..=0x0ab4dfe3) => 0,
        _ => 1,
    };
    json!({"kind":"prop","resourceId":row["resourceId"],"modelTgi":row["model"],"modelPackageId":row["modelPackageId"],"modelPackagePath":row["modelPackagePath"],"bin":bin,"slot":null,"scale":null,"fields":[]})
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
        s.service(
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
                    let z = b.assets.parts.z as f32;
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
                .cursor_pointer()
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
        return card.child(designs::view(b, p, cx)).child(lib.gallery.view(
            p,
            cx,
            !b.assets.locked && b.assets.native.is_none(),
        ));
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
        card = card.child(lights);
    } else if lib.kind == 3 {
        card = card.child(performance::view(b, p, cx));
    } else if lib.kind == 4 {
        card = card.child(effect_cards(b, p, cx));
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
            .child(prop_layout::view(lib, p, cx))
            .child(prop_groups::view(b, p, cx));
    }
    if lib.selected.is_none() {
        if lib.kind == 0 {
            card = card.child(layout::auto_lights(b, p, cx));
        }
        return card.child(muted(
            p,
            l.t(
                "选择组件后在地块上点击放置。",
                "Choose a component and click the Lot to place it.",
            ),
        ));
    }
    card.child(
        row()
            .child(muted(p, format!("{}  {} m", l.t("高度", "Height"), lib.z)))
            .child(ctl("parts-down", "−", false, cx, |s, _, cx| {
                s.edit_behavior(cx, |b, _| b.assets.parts.z -= 1)
            }))
            .child(ctl("parts-up", "+", false, cx, |s, _, cx| {
                s.edit_behavior(cx, |b, _| b.assets.parts.z += 1)
            })),
    )
    .child(layout::tools(b, p, cx))
    .child(draw(b, p, cx))
}

#[cfg(test)]
mod tests {
    use super::{Locale, catalog, decal, place, prop, service, workflow};
    #[test]
    #[ignore = "requires OPENSCP_GAME_DATA"]
    fn studio_atlas_group_expand_view_rotate_navigate_and_close() {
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
        click(cx, "parts-tab-2");
        let scroll = |cx: &mut VisualTestContext, expanded: bool| {
            cx.update(|_, cx| {
                view.update(cx, |s, cx| {
                    let y = s.studio_gallery().unwrap().position(expanded);
                    s.shell
                        .tools
                        .decal_scroll
                        .set_offset(gpui::point(px(0.), px(-y)));
                    cx.notify();
                })
            });
            cx.run_until_parked();
        };
        let (group, i) = cx.update(|_, cx| view.read(cx).studio_gallery().unwrap().fixture_group());
        scroll(cx, false);
        let group_id: &'static str = Box::leak(format!("decal-group-{group}").into_boxed_str());
        let tile_id: &'static str = Box::leak(format!("studio-decal-{i}-0").into_boxed_str());
        click(cx, group_id);
        scroll(cx, true);
        eprintln!(
            "atlas {:08X} {i} {:?}, viewport {:?}",
            group,
            cx.debug_bounds(tile_id),
            cx.debug_bounds("studio-library-scroll")
        );
        click(cx, tile_id);
        cx.update(|_, cx| view.read(cx).check_studio_decal(0, false));
        cx.simulate_keystrokes("= r");
        cx.run_until_parked();
        cx.update(|_, cx| view.read(cx).check_studio_decal(0, true));
        click(cx, "pkg-zoom-reset");
        cx.update(|_, cx| view.read(cx).check_studio_decal(0, false));
        click(cx, "decal-next");
        cx.update(|_, cx| view.read(cx).check_studio_decal(1, false));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        // gpui 0.2.2 Frame::clear does not clear debug_bounds. Verify the
        // active sheet and hit the newly exposed tile instead of a stale rect.
        cx.update(|_, cx| assert!(view.read(cx).shell.tools.studio_viewer.is_none()));
        click(cx, tile_id);
        cx.update(|_, cx| view.read(cx).check_studio_decal(0, false));
        click(cx, "decal-close");
        cx.update(|_, cx| assert!(view.read(cx).shell.tools.studio_viewer.is_none()));
        scroll(cx, false);
        click(cx, group_id);
        cx.update(|_, cx| assert!(view.read(cx).studio_gallery().unwrap().is_collapsed(group)));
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
        let (saved, _) = workflow::check_behavior(&a, &project, &base, data, true).unwrap();
        let result: serde_json::Value = serde_json::from_slice(&saved.revision).unwrap();
        assert_eq!(result["units"][0]["kind"], "prop");
        assert_eq!(result["units"][1]["decalId"], decal["decalId"]);
        assert_eq!(result["units"][1]["decalSource"], decal["decalSource"]);
    }
}

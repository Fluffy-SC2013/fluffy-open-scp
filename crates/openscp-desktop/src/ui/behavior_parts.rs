//! AssetComponentLibrary.vue / workbenchDecals.createPlacedDecal.
//! Resolve package aliases inside the editor lease. Persist decal source
//! paths and the complete placement data, never the package handle itself.
use super::*;
use service::{decal_library, package_service};
#[path = "behavior_layout.rs"]
pub(super) mod layout;
#[path = "behavior_prop_layout.rs"]
mod prop_layout;
pub(super) use layout::surface_click;
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct Library {
    pub kind: usize,
    props: Vec<Value>,
    decals: Vec<Value>,
    loaded: bool,
    selected: Option<Value>,
    page: usize,
    z: i32,
    mode: layout::Placement,
    auto: prop_layout::Layout,
    missed: bool,
}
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
                if let Some(template) = b.assets.parts.selected.clone() {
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
    for (n, name) in [
        l.t("灯光", "Lights"),
        l.t("道具", "Props"),
        l.t("贴花", "Decals"),
    ]
    .into_iter()
    .enumerate()
    {
        tools = tools.child(ctl(
            ("parts-tab", n),
            name,
            lib.kind == n,
            cx,
            move |s, w, cx| {
                if n == 1 {
                    prop_layout::init(s, w, cx);
                }
                s.edit_behavior(cx, |b, _| {
                    let lib = &mut b.assets.parts;
                    lib.kind = n;
                    lib.page = 0;
                    lib.selected = None;
                })
            },
        ));
    }
    let mut card = panel(p).flex_none().child(tools);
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
                ctl(
                    ("parts-light", i),
                    title,
                    lib.selected
                        .as_ref()
                        .is_some_and(|s| s["lightType"] == kind),
                    cx,
                    move |s, _, cx| choose(s, cx, light(kind)),
                )
                .debug_selector(move || format!("parts-light-{i}")),
            );
        }
        card = card.child(lights);
    } else if !lib.loaded {
        card = card.child(ctl(
            "parts-load",
            l.t("读取游戏资源库", "Load game library"),
            false,
            cx,
            |s, _, cx| {
                let selected = s.editor_directory();
                s.service(
                    cx,
                    move |a| catalog(a, selected),
                    |s, (props, decals), cx| {
                        s.edit_behavior(cx, |b, _| {
                            let lib = &mut b.assets.parts;
                            lib.props = props;
                            lib.decals = decals;
                            lib.loaded = true;
                        })
                    },
                );
            },
        ));
    } else {
        let decals = lib.kind == 2;
        if !decals {
            card = card.child(prop_layout::view(lib, p, cx));
        }
        let rows = if decals { &lib.decals } else { &lib.props };
        let mut list = row().flex_wrap();
        for (i, entry) in rows.iter().enumerate().skip(lib.page * 8).take(8) {
            let id = if decals {
                &entry["id"]["instance"]
            } else {
                &entry["resourceId"]
            };
            let title = entry["name"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{:08X}", id.as_u64().unwrap_or(0)));
            let entry = entry.clone();
            let active = lib.selected.as_ref().is_some_and(|s| {
                if decals {
                    s["decalId"] == entry["id"]
                } else {
                    s["resourceId"] == entry["resourceId"]
                }
            });
            list = list.child(ctl(
                ("parts-item", i),
                title,
                active,
                cx,
                move |s, _, cx| {
                    if !decals {
                        return choose(s, cx, prop(&entry));
                    }
                    let pick = entry.clone();
                    let selected = s.editor_directory();
                    s.service(
                        cx,
                        move |a| decal(a, pick, l, selected),
                        |s, template, cx| choose(s, cx, template),
                    );
                },
            ));
        }
        let mut pages = row().child(muted(
            p,
            format!(
                "{} / {} · {}",
                lib.page + 1,
                rows.len().div_ceil(8).max(1),
                rows.len()
            ),
        ));
        if lib.page > 0 {
            pages = pages.child(ctl("parts-prev", "←", false, cx, |s, _, cx| {
                s.edit_behavior(cx, |b, _| b.assets.parts.page -= 1)
            }));
        }
        if (lib.page + 1) * 8 < rows.len() {
            pages = pages.child(ctl("parts-next", "→", false, cx, |s, _, cx| {
                s.edit_behavior(cx, |b, _| b.assets.parts.page += 1)
            }));
        }
        card = card.child(list).child(pages);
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

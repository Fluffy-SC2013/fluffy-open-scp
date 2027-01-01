//! ProjectDecalShelf.vue and projectDecals.ts. Placement is a snapshot.
//! Editing an in-use design allocates a new native instance.
use super::*;
use crate::ui::shell::studio_tools::raster::project::{Target, design_thumbnail};

pub(super) fn thumbs(data: &Value) -> Vec<Option<Arc<RenderImage>>> {
    array(&data["decalLibrary"])
        .iter()
        .map(|i| design_thumbnail(&i["source"]["artwork"], Locale(false)))
        .collect()
}
fn instance(item: &Value) -> Option<u32> {
    u32::try_from(item["id"]["instance"].as_u64()?).ok()
}
fn placed(data: &Value, id: u32) -> bool {
    array(&data["savedUnits"])
        .iter()
        .chain(array(&data["pendingScene"]["units"]))
        .any(|u| u["kind"] == "decal" && u["decalId"]["instance"] == id)
}
fn placement(item: &Value) -> Value {
    let schema = &item["source"]["artwork"];
    let sign = schema["profile"] == "decal-sign";
    let effect = &schema["decal"]["sign"];
    let material = if sign && effect["effect"] == "marquee" {
        json!([0.4, effect["speed"], 0.1])
    } else if sign {
        json!([0.4, 0, 0])
    } else {
        json!([0.5, 0, 0])
    };
    json!({"kind":"decal","_neon":sign,"decalId":item["id"],"decalSource":item["source"],"category":if sign{0}else{1},"scale":1,"depth":0.5,"materialData":material,"transform":{"matrix":[1,0,0,0,1,0,0,0,1]},"fields":[]})
}
fn update(
    data: &Value,
    edit: Option<u32>,
    mut schema: Value,
    l: Locale,
) -> Result<Vec<Value>, String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let err = l.t("请先绘制有效贴花。", "Draw a valid decal first.");
    let dim = |k: &str| {
        schema["image"][k]
            .as_u64()
            .filter(|n| (1..=1024).contains(n))
            .ok_or(err)
    };
    let (w, h) = (dim("width")?, dim("height")?);
    if !matches!(
        schema["profile"].as_str(),
        Some("decal-sign" | "decal-graffiti")
    ) {
        return Err(err.into());
    }
    let bytes = STANDARD
        .decode(schema["image"]["data"].as_str().ok_or(err)?)
        .map_err(|_| err)?;
    let visible: [bool; 4] =
        std::array::from_fn(|i| schema["decal"]["layers"][i]["visible"] != false);
    if bytes.len() != (w * h * 4) as usize
        || !bytes
            .iter()
            .enumerate()
            .any(|(i, v)| *v > 0 && visible[i % 4])
    {
        return Err(err.into());
    }
    schema["source"] = Value::Null;
    schema["decal"]["atlas"] = Value::Null;
    schema["decal"]["entryId"] = json!("");
    schema["decal"]["replaceInstance"] = json!("");
    schema["decal"]["aspectRatio"] = json!(w as f64 / h as f64);
    schema["decal"]
        .as_object_mut()
        .ok_or(err)?
        .remove("entryTgi");
    let mut rows = array(&data["decalLibrary"]).to_vec();
    let old = edit.filter(|&id| !placed(data, id));
    let id = old.unwrap_or_else(|| {
        loop {
            let id = uuid::Uuid::new_v4().as_u128() as u32;
            if id != 0 && !placed(data, id) && !rows.iter().any(|v| instance(v) == Some(id)) {
                break id;
            }
        }
    });
    let item = json!({"id":{"typeId":0,"group":0,"instance":id},"source":{"packagePath":"project:decal","atlas":{"typeId":0xb1b104u32,"group":0xc67fb185u32,"instance":id},"artwork":schema}});
    if let Some(old) = old {
        let entry = rows
            .iter_mut()
            .find(|v| instance(v) == Some(old))
            .ok_or(err)?;
        *entry = item;
    } else {
        rows.insert(0, item)
    }
    Ok(rows)
}
fn persist(s: &mut Studio, rows: Vec<Value>, cx: &mut Context<Studio>) {
    let Some(b) = &s.shell.flow.behavior else {
        return;
    };
    let project = b.project.clone();
    let base = b.base.clone();
    let mut data = base.authored.clone();
    data["decalLibrary"] = Value::Array(rows);
    let l = s.language;
    s.service(
        cx,
        move |a| {
            let (saved, _) = workflow::check_behavior(a, &project, &base, data, true)
                .map_err(|e| support::invalid(message(e, l)))?;
            let images = thumbs(&saved.authored);
            Ok((saved, images))
        },
        |s, (saved, images), cx| {
            if let Some(b) = s
                .shell
                .flow
                .behavior
                .as_mut()
                .filter(|b| b.base.path == saved.path)
            {
                b.assets.parts.designs = images;
                b.assets.parts.selected = None;
                for draft in std::iter::once(&mut b.draft)
                    .chain(&mut b.undo)
                    .chain(&mut b.redo)
                {
                    draft.data["decalLibrary"] = saved.authored["decalLibrary"].clone();
                }
                b.base = saved;
                b.invalidate();
            }
            s.close_project_drawing(cx);
        },
    )
}
impl Studio {
    pub(in crate::ui::shell) fn persist_project_decal(
        &mut self,
        target: Target,
        schema: Value,
        cx: &mut Context<Self>,
    ) {
        let Target::Decal { instance, .. } = target else {
            return;
        };
        let Some(b) = &self.shell.flow.behavior else {
            return;
        };
        match update(&b.draft.data, instance, schema, self.language) {
            Ok(rows) => persist(self, rows, cx),
            Err(e) => {
                self.failed = Some(e);
                cx.notify()
            }
        }
    }
}
fn remove(s: &mut Studio, i: usize, w: &mut Window, cx: &mut Context<Studio>) {
    let Some(b) = s.shell.flow.behavior.as_ref() else {
        return;
    };
    let project = b.project.clone();
    let items = b.draft.data["decalLibrary"].clone();
    let l = s.language;
    let answer = w.prompt(
        PromptLevel::Warning,
        l.t(
            "从项目贴花库中删除？已放置的贴花将保留。",
            "Remove from the project library? Placed decals are preserved.",
        ),
        None,
        &[l.t("取消", "Cancel"), l.t("删除", "Remove")],
        cx,
    );
    cx.spawn(async move |this, cx| {
        if let Ok(1) = answer.await {
            let _ = this.update(cx, |s, cx| {
                if let Some(b) = &s.shell.flow.behavior
                    && b.project == project
                    && b.draft.data["decalLibrary"] == items
                    && i < array(&items).len()
                {
                    let mut rows = array(&items).to_vec();
                    rows.remove(i);
                    persist(s, rows, cx);
                }
            });
        }
    })
    .detach()
}
pub(super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut cards = row().flex_wrap().gap_1().items_start();
    for (profile, icon, title, caption) in [
        (
            2,
            "Pencil",
            l.t("绘制涂鸦", "Draw graffiti"),
            l.t("墙绘 · 标语 · 像素画", "Murals · Text · Pixel art"),
        ),
        (
            1,
            "Sparkles",
            l.t("绘制招牌", "Create sign"),
            l.t("常亮 · 跑马灯", "Steady · Marquee"),
        ),
    ] {
        cards = cards.child(
            stack()
                .id(("draw-project-decal", profile))
                .debug_selector(move || format!("draw-project-decal-{profile}"))
                .w(relative(0.48))
                .h(px(105.))
                .px_1()
                .items_center()
                .justify_center()
                .gap_1()
                .cursor_pointer().map(crate::ui::pressable)
                .border_1()
                .border_color(rgb(p.line))
                .rounded(crate::ui::control_radius())
                .hover(move |d| d.border_color(rgb(p.primary)))
                .child(asset_icon(icon, 20.))
                .child(heading(title))
                .child(muted(p, caption).text_size(px(10.)))
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.start_project_drawing(
                        profile,
                        None,
                        Target::Decal {
                            instance: None,
                            copy: false,
                        },
                        w,
                        cx,
                    )
                })),
        );
    }
    for (i, item) in array(&b.draft.data["decalLibrary"]).iter().enumerate() {
        let mut card = stack()
            .w(relative(0.48))
            .p_1()
            .gap_1()
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(p.line));
        let mut buttons = row().gap_1().flex_wrap();
        if let Some(Some(icon)) = b.assets.parts.designs.get(i)
            && let Some(id) = instance(item)
        {
            let schema = item["source"]["artwork"].clone();
            let profile = if schema["profile"] == "decal-sign" {
                1
            } else {
                2
            };
            let copy = placed(&b.draft.data, id);
            let unit = placement(item);
            let drag = unit.clone();
            let appearance = if profile == 2 {
                l.t("无自发光", "Unlit paint")
            } else if schema["decal"]["sign"]["effect"] == "marquee" {
                l.t("跑马灯", "Marquee")
            } else {
                l.t("常亮", "Steady")
            };
            card = card.child(super::drag_source(
                stack()
                    .id(("place-design", i))
                    .debug_selector(move || format!("place-design-{i}"))
                    .cursor_pointer().map(crate::ui::pressable)
                    .hover(move |d| d.bg(rgb(p.active)))
                    .child(
                        img(icon.clone())
                            .object_fit(ObjectFit::Contain)
                            .h(px(66.))
                            .w_full(),
                    )
                    .child(heading(schema["name"].as_str().unwrap_or("").to_owned()).truncate())
                    .child(muted(p, appearance))
                    .on_click(cx.listener(move |s, _, _, cx| choose(s, cx, unit.clone()))),
                drag,
                cx,
            ));
            buttons = buttons.child(
                ctl(
                    ("edit-design", i),
                    if copy {
                        l.t("复制", "Copy")
                    } else {
                        l.t("编辑", "Edit")
                    },
                    false,
                    cx,
                    move |s, w, cx| {
                        s.start_project_drawing(
                            profile,
                            Some(schema.clone()),
                            Target::Decal {
                                instance: Some(id),
                                copy,
                            },
                            w,
                            cx,
                        )
                    },
                )
                .debug_selector(move || format!("edit-design-{i}")),
            );
        } else {
            card = card.child(muted(p, l.t("贴花无效", "Invalid decal")))
        }
        cards = cards.child(
            card.child(
                buttons.child(
                    ctl(
                        ("remove-design", i),
                        l.t("删除", "Remove"),
                        false,
                        cx,
                        move |s, w, cx| remove(s, i, w, cx),
                    )
                    .debug_selector(move || format!("remove-design-{i}")),
                ),
            ),
        );
    }
    let cards = cards
        .relative()
        .when(b.assets.locked || b.assets.native.is_some(), |d| {
            d.opacity(0.5).child(div().absolute().inset_0().occlude())
        });
    stack()
        .flex_none()
        .gap_2()
        .child(heading(l.t("项目贴花", "Project decals")))
        .child(cards)
        .when(b.assets.locked || b.assets.native.is_some(), |d| {
            d.relative()
                .opacity(0.6)
                .child(div().absolute().inset_0().occlude())
        })
}

#[cfg(test)]
mod tests {
    use super::{Locale, instance, json, placement, thumbs, update, workflow};
    #[test]
    fn studio_decal_library_fractional_ratio_edit_delete_and_conflict() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let (root, app, project) = super::super::super::super::tests::isolated();
        let path = root.join("asset.lot.json");
        let (mut base, _) = workflow::asset_draft(&app, &project).unwrap();
        for profile in ["decal-graffiti", "decal-sign"] {
            // 10 / 11 can round to its adjacent f64 after JSON decoding.
            // Keep the returned source live throughout, just as persist() does.
            let mut schema = json!({"format":"openscp.raster","schema_version":1,
                "profile":profile,"name":"Original","image":{"width":10,"height":11,
                "encoding":"rgba8-base64","data":STANDARD.encode([255; 10 * 11 * 4])},
                "sampling":{"metersPerPixel":0.75,"generateMips":true},
                "lot":{"colors":[[1,2,3,0],[1,2,3,0],[1,2,3,0],[1,2,3,0]]},
                "decal":{"colors":["#ffffff","#ff0000","#00ff00","#0000ff"]}});
            if profile == "decal-sign" {
                schema["decal"]["sign"] =
                    json!({"axis":"horizontal","effect":"marquee","speed":1.2});
            }
            let mut id = None;
            for name in ["Original", "Edited"] {
                let mut data = base.authored.clone();
                schema["name"] = json!(name);
                let rows = update(&data, id, schema.clone(), Locale(false)).unwrap();
                let new_id = instance(&rows[0]).unwrap();
                assert_eq!(id.unwrap_or(new_id), new_id);
                id = Some(new_id);
                data["decalLibrary"] = json!(rows);
                base = workflow::check_behavior(&app, &project, &base, data, true)
                    .unwrap()
                    .0;
                assert!(thumbs(&base.authored)[0].is_some());
                assert_eq!(
                    base.authored["decalLibrary"][0]["source"]["artwork"]["name"],
                    name
                );
                assert_eq!(
                    base.authored,
                    workflow::load_behavior(&app, &project).unwrap().0.authored
                );
            }
            let mut data = base.authored.clone();
            data["decalLibrary"] = json!([]);
            base = workflow::check_behavior(&app, &project, &base, data, true)
                .unwrap()
                .0;
            assert_eq!(base.authored["decalLibrary"], json!([]));
        }
        let mut external = (*base.revision).clone();
        external.push(b' ');
        std::fs::write(&path, &external).unwrap();
        assert_eq!(
            workflow::check_behavior(&app, &project, &base, base.authored.clone(), true)
                .err()
                .unwrap(),
            "flow.stale"
        );
        assert_eq!(std::fs::read(path).unwrap(), external);
    }
    #[test]
    fn studio_decal_library_roundtrip_preserves_placed_designs() {
        let (_, app, project) = super::super::super::super::tests::isolated();
        let (base, _) = workflow::asset_draft(&app, &project).unwrap();
        let mut data = base.authored.clone();
        let l = Locale(false);
        let mut schema = json!({"format":"openscp.raster","schema_version":1,"name":"Test","profile":"decal-sign","image":{"width":1,"height":1,"encoding":"rgba8-base64","data":"/wAAAA=="},"sampling":{"metersPerPixel":1.0,"generateMips":true},"lot":{"colors":[[1,2,3,0],[1,2,3,0],[1,2,3,0],[1,2,3,0]]},"decal":{"colors":["#ffffff","#ff0000","#00ff00","#0000ff"],"sign":{"effect":"marquee","speed":1.2,"axis":"horizontal"}}});
        let row = update(&data, None, schema.clone(), l).unwrap();
        let id = instance(&row[0]).unwrap();
        let unit = placement(&row[0]);
        assert_eq!(unit["materialData"], json!([0.4, 1.2, 0.1]));
        data["decalLibrary"] = json!(row);
        assert!(thumbs(&data)[0].is_some());
        schema["name"] = json!("Edit");
        let edited = update(&data, Some(id), schema.clone(), l).unwrap();
        assert_eq!(instance(&edited[0]), Some(id));
        super::super::place(&mut data, unit, [2., 2., 2.]);
        let copy = update(&data, Some(id), schema.clone(), l).unwrap();
        assert_eq!(copy.len(), 2);
        assert_ne!(instance(&copy[0]), Some(id));
        assert_eq!(copy[1]["source"]["artwork"]["name"], "Test");
        data["decalLibrary"] = json!(copy);
        workflow::check_behavior(&app, &project, &base, data, true).unwrap();
        let (saved, _) = workflow::load_behavior(&app, &project).unwrap();
        assert_eq!(saved.authored["decalLibrary"], json!(copy));
        let mut data = saved.authored.clone();
        data["decalLibrary"] = json!([]);
        let (saved, _) = workflow::check_behavior(&app, &project, &saved, data, true).unwrap();
        assert_eq!(saved.authored["savedUnits"][0]["decalId"]["instance"], id);
        schema["image"]["data"] = json!("AAAAAA==");
        assert!(update(&saved.authored, None, schema, l).is_err());
    }
}

// DecalBuildingPreview.vue edits a private projection only. Neither the test
// hit nor its temporary instance number may enter the workbench undo history.
impl Studio {
    pub(in crate::ui::shell) fn decal_trial_available(&self) -> bool {
        self.shell.flow.behavior.as_ref().is_some_and(|b| {
            b.draft.data["assetPath"].is_string() || b.draft.data["nativeLotm"].is_string()
        })
    }
    pub(in crate::ui::shell) fn decal_trial_source(
        &self,
        art: Option<Value>,
        hit: Option<[glam::Vec3; 2]>,
        height: f32,
    ) -> Option<StageSource> {
        let b = self.shell.flow.behavior.as_ref()?;
        let data = &b.draft.data;
        let mut snapshot = json!({"gameDirectory":self.editor_directory()});
        for key in [
            "assetPath",
            "nativeLotm",
            "modelTransform",
            "lotSize",
            "source",
            "materialSlots",
            "modelRemoved",
            "paths",
            "pathPointUnits",
        ] {
            snapshot[key] = data[key].clone();
        }
        if !snapshot["assetPath"].is_string() {
            snapshot["assetPath"] = data["nativeLotm"].clone()
        }
        let mut bytes = inspector::projection(b, &mut snapshot);
        snapshot["previewHideModel"] = json!(false);
        if let (Some(hit), Some(art)) = (hit, art) {
            let mut scene = serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| json!({"$schema":"openscp.lot-asset/1"}));
            let mut rows = array(&scene["units"]).to_vec();
            let mut item = json!({"id":{"typeId":0,"group":0,"instance":1},"source":{"packagePath":"project:decal","artwork":art,"atlas":{"typeId":0xb1b104u32,"group":0xc67fb185u32,"instance":1}}});
            item["source"]["artwork"]["source"] = Value::Null;
            let mut unit = placement(&item);
            unit["scale"] = json!(height / 2.);
            let pos = layout::snap(&mut unit, hit, 0.);
            let matrix = unit["transform"]["matrix"].as_array_mut()?;
            matrix.extend(pos.map(|x| json!(x)));
            let n = rows
                .iter()
                .filter(|r| r["kind"] == "decal")
                .filter_map(|r| r["index"].as_u64())
                .max()
                .map_or(0, |n| n.saturating_add(1));
            unit["visible"] = json!(true);
            unit["index"] = json!(n);
            unit["id"] = json!(format!("decal:{n}"));
            rows.push(unit);
            scene["units"] = Value::Array(rows);
            bytes = Arc::new(serde_json::to_vec(&scene).ok()?);
        }
        Some(StageSource::Building(
            b.base.path.parent()?.to_path_buf(),
            bytes,
            snapshot,
            false,
        ))
    }
}

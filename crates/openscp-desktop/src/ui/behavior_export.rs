//! ModAssetWorkbench.vue: use the in-memory edited schema for the tab and file.
use super::*;
use gpui_component::{
    Sizable,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
};
use packages::studio_scene::AssetExport;

pub(super) fn snapshot(b: &Behaviors, l: Locale) -> Result<Value, String> {
    if b.assets.native.is_some() {
        return b
            .assets
            .stage
            .schema()
            .map(|v| (*v).clone())
            .ok_or_else(|| {
                l.t("游戏资产尚未加载。", "The game asset is still loading.")
                    .to_owned()
            });
    }
    b.base.scene_snapshot(&b.project, &b.draft.data)
}

pub(super) fn schema(panel: Div, b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let value = match snapshot(b, l) {
        Ok(value) => value,
        Err(error) => return panel.child(muted(p, error).text_color(rgb(p.danger))),
    };
    let text = serde_json::to_string_pretty(&value).unwrap_or_default();
    let copy = text.clone();
    panel
        .child(
            row().justify_between().child(heading("Schema")).child(
                ctl(
                    "asset-schema-copy",
                    l.t("复制", "Copy"),
                    false,
                    cx,
                    move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone())),
                )
                .debug_selector(|| "asset-schema-copy".into()),
            ),
        )
        .child(div().text_size(px(11.)).child(text))
}

#[derive(Clone, Copy)]
enum Kind {
    Schema,
    Render,
    White,
    Textured,
}
fn export(s: &mut Studio, kind: Kind, cx: &mut Context<Studio>) {
    let Some(app) = s.shell.services.clone() else {
        return;
    };
    let l = s.language;
    let Some(b) = s.shell.flow.behavior.as_mut() else {
        return;
    };
    if let Err(error) = b.flush(cx, l) {
        s.failed = Some(error);
        cx.notify();
        return;
    }
    let (job, suffix) = match kind {
        Kind::Schema => match snapshot(b, l) {
            Ok(v) => (AssetExport::Json(v), ".lot.json"),
            Err(error) => {
                s.failed = Some(error);
                cx.notify();
                return;
            }
        },
        Kind::Render => {
            let Some(job) = b.assets.stage.capture() else {
                s.failed = Some(
                    l.t(
                        "暂无可导出的画面。",
                        "There is no rendered frame to export yet.",
                    )
                    .into(),
                );
                cx.notify();
                return;
            };
            (job, "-render.png")
        }
        Kind::White | Kind::Textured => {
            let Some((path, key)) = b.assets.native.clone() else {
                return;
            };
            let textured = matches!(kind, Kind::Textured);
            (
                AssetExport::Native(path, key, textured),
                if textured {
                    "-textured.glb"
                } else {
                    "-white.glb"
                },
            )
        }
    };
    let root = b
        .base
        .path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."));
    let name = b.draft.data["menu"]["label"]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or(&b.project);
    let name = name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
    let prompt = crate::ui::path_dialog::save(cx, root, Some(&format!("{name}{suffix}")));
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(path))) = prompt.await else {
            return;
        };
        let _ = this.update(cx, |s, cx| {
            s.service(
                cx,
                move |_| job.save(app, &path).map_err(support::invalid),
                |s, _, _| s.saved = true,
            )
        });
    })
    .detach()
}
pub(in super::super) fn menu(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let native = b.assets.native.is_some();
    let refined = b.assets.render.refined;
    let l = p.language;
    let owner = cx.weak_entity();
    let trigger = Button::new("asset-export-menu").map(crate::ui::pressable)
        .small()
        .icon(asset_icon("Download", 14.))
        .dropdown_menu(move |mut menu, _, _| {
            for (show, kind, icon, label) in [
                (
                    true,
                    Kind::Schema,
                    "Braces",
                    l.t("导出 Schema JSON…", "Export Schema JSON…"),
                ),
                (
                    true,
                    Kind::Render,
                    "Camera",
                    l.t("导出渲染图", "Export render image"),
                ),
                (
                    native,
                    Kind::White,
                    "Box",
                    l.t("导出白模 (GLB)", "Export white model (GLB)"),
                ),
                (
                    native && refined,
                    Kind::Textured,
                    "Image",
                    l.t("导出带贴图模型 (GLB)", "Export textured model (GLB)"),
                ),
            ] {
                if !show {
                    continue;
                }
                let weak = owner.clone();
                menu = menu.item(
                    PopupMenuItem::new(label)
                        .icon(asset_icon(icon, 13.))
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |s, cx| export(s, kind, cx));
                        }),
                );
            }
            menu
        });
    div()
        .flex_none()
        .debug_selector(|| "asset-export".into())
        .child(trigger)
}

fn action(
    id: &'static str,
    name: &'static str,
    tip: &'static str,
    enabled: bool,
    active: bool,
    p: Palette,
    cx: &Context<Studio>,
    run: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id)
        .debug_selector(move || id.into())
        .size(px(28.))
        .flex_none()
        .justify_center()
        .border_1()
        .border_color(rgb(if active { p.primary } else { p.line }))
        .rounded(px(4.))
        .bg(rgb(if active { p.active } else { p.surface }))
        .text_color(rgb(if active { p.primary } else { p.ink }))
        .child(asset_icon(name, 14.))
        .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tip).rounded(crate::ui::control_radius()).build(w, cx))
        .map(|d| {
            if enabled {
                d.cursor_pointer().map(crate::ui::pressable)
                    .hover(|d| d.bg(rgb(p.hover)))
                    .on_click(cx.listener(move |s, _, w, cx| run(s, w, cx)))
            } else {
                d.opacity(0.45)
            }
        })
}
pub(in super::super) fn controls(
    b: &Behaviors,
    p: Palette,
    cx: &Context<Studio>,
    busy: bool,
) -> Div {
    let l = p.language;
    let lock = b.assets.locked;
    let model = b.assets.model_selected;
    let editable = b.assets.native.is_none();
    let loaded = b.draft.data["assetPath"].is_string() || b.draft.data["nativeLotm"].is_string();
    let dependent = !array(&b.draft.data["lodModels"]).is_empty()
        || !array(&b.draft.data["nearbyDraft"]).is_empty();
    let save = b.changed(cx) && !busy;
    row()
        .gap_1()
        .flex_none()
        .child(action(
            "behavior-undo",
            "Undo2",
            l.t("撤销", "Undo"),
            !b.undo.is_empty() || b.pending(cx),
            false,
            p,
            cx,
            |s, _, cx| s.edit_behavior(cx, |b, _| b.history(false)),
        ))
        .child(action(
            "behavior-redo",
            "Redo2",
            l.t("重做", "Redo"),
            !b.redo.is_empty(),
            false,
            p,
            cx,
            |s, _, cx| s.edit_behavior(cx, |b, _| b.history(true)),
        ))
        .child(
            ctl(
                "behavior-save",
                l.t("保存", "Save"),
                true,
                cx,
                move |s, _, cx| {
                    if save {
                        s.save_flow(cx)
                    }
                },
            )
            .child(asset_icon("Save", 13.))
            .flex_row_reverse()
            .gap_1()
            .when(!save, |d| d.opacity(0.5))
            .debug_selector(|| "behavior-save".into()),
        )
        .child(menu(b, p, cx))
        .child(action(
            "asset-edit-lock",
            if lock { "Lock" } else { "LockOpen" },
            if lock {
                l.t("解锁编辑", "Unlock editing")
            } else {
                l.t("锁定编辑", "Lock editing")
            },
            editable,
            !lock,
            p,
            cx,
            |s, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    b.assets.locked = !b.assets.locked;
                    b.assets.tools.mode = 0;
                    b.assets.parts.dragging = None;
                    if !b.assets.locked {
                        b.assets.render.refined = false;
                    }
                });
            },
        ))
        .when(loaded && editable && !lock, |d| {
            d.child(action(
                "asset-select-model",
                "Box",
                l.t("模型", "Model"),
                true,
                model,
                p,
                cx,
                |s, _, cx| {
                    s.edit_behavior(cx, |b, _| {
                        b.assets.model_selected = !b.assets.model_selected;
                        b.assets.inspector.selected = None;
                        b.assets.inspector.tab = 0;
                    });
                },
            ))
        })
        .child(action(
            "asset-remove",
            "Trash2",
            if model {
                l.t("移除模型", "Remove model")
            } else {
                l.t("移除资产", "Remove asset")
            },
            !b.assets.child && !dependent && !busy && !lock && (loaded || !editable),
            false,
            p,
            cx,
            remove,
        ))
}
pub(super) fn detach(data: &mut Value, model: bool) {
    let Some(m) = data.as_object_mut() else {
        return;
    };
    for name in [
        "assetPath",
        "nativeLotm",
        "nativeBlender",
        "materialSlots",
        "modelTransform",
        "nearbyDraft",
        "lodModels",
        "modelRemoved",
    ] {
        m.remove(name);
    }
    m.insert("source".into(), json!("none"));
    if model {
        m.insert("modelRemoved".into(), json!(true));
        m.insert("modelTransform".into(), Value::Null);
    } else {
        m.remove("pendingScene");
    }
}
// Imports are stored by digest. Do not delete an external authoring file,
// a nested path, or an unrelated file referenced by a hand-written document.
fn import_files(data: &Value) -> std::collections::BTreeSet<String> {
    ["assetPath", "nativeLotm"]
        .into_iter()
        .filter_map(|k| data[k].as_str())
        .filter(|path| {
            let Some(file) = path.strip_prefix("assets/models/") else {
                return false;
            };
            let Some((stem, ext)) = file.rsplit_once('.') else {
                return false;
            };
            matches!(ext, "lotm" | "glb")
                && matches!(stem.len(), 24 | 64)
                && stem.bytes().all(|v| v.is_ascii_hexdigit())
        })
        .map(str::to_owned)
        .collect()
}
fn remove(s: &mut Studio, w: &mut Window, cx: &mut Context<Studio>) {
    let Some(b) = s.shell.flow.behavior.as_ref() else {
        return;
    };
    if b.assets.native.is_some() {
        return s.edit_behavior(cx, |b, _| b.assets.native = None);
    }
    let l = s.language;
    let model = b.assets.model_selected;
    let project = b.project.clone();
    let paths = import_files(&b.draft.data);
    let detail = paths.iter().cloned().collect::<Vec<_>>().join("\n");
    let answer=w.prompt(PromptLevel::Warning,
        if model{l.t("保存场景并移除模型文件？地块和组件将保留。","Save the scene and remove the model files? The lot and components will remain.")}
        else{l.t("移除资产并删除项目中的模型文件？未保存的资产更改将丢失。","Remove the asset and delete the project model files? Unsaved asset edits will be lost.")},
        Some(&detail),&[l.t("取消","Cancel"),l.t("移除","Remove")],cx);
    cx.spawn(async move |this, cx| {
        if let Ok(1) = answer.await {
            let _ = this.update(cx, |s, cx| {
                let mut run = false;
                s.edit_behavior(cx, |b, _| {
                    if b.project != project
                        || b.assets.child
                        || b.assets.locked
                        || !array(&b.draft.data["lodModels"]).is_empty()
                        || !array(&b.draft.data["nearbyDraft"]).is_empty()
                    {
                        return;
                    }
                    if paths != import_files(&b.draft.data) {
                        return;
                    }
                    b.assets.to_remove = paths.into_iter().collect();
                    let base = b.base.authored.clone();
                    b.mutate(|d| {
                        if !model {
                            d.data = base;
                        }
                        detach(&mut d.data, model);
                    });
                    b.assets.model_selected = false;
                    b.assets.inspector.selected = None;
                    b.assets.section = Section::Scene;
                    b.assets.tools.mode = 0;
                    run = true;
                });
                if run {
                    s.review_behavior(true, cx);
                }
            });
        }
    })
    .detach()
}

#[cfg(test)]
mod tests {
    #[test]
    fn studio_model_removal_preserves_other_scene_sections() {
        let original = serde_json::json!({"source":"lotm","assetPath":"assets/models/test.lotm","lotSize":[10,20],"lightUnits":[{"kind":"light"}],"menu":{"label":"A"},"materialSlots":{"params":"p"},"modelTransform":[1,0,0,0,1,0,0,0,1,1,2,3]});
        assert!(super::import_files(&original).is_empty());
        let name = "a".repeat(64);
        let path = format!("assets/models/{name}.lotm");
        for bad in [
            format!("D:/models/{name}.lotm"),
            format!("assets/models/../{name}.glb"),
            format!("assets/models/{name}.blend"),
        ] {
            assert!(super::import_files(&serde_json::json!({"assetPath":bad})).is_empty());
        }
        assert_eq!(
            super::import_files(&serde_json::json!({"assetPath":path,"nativeLotm":path})).len(),
            1
        );
        for model in [false, true] {
            let mut v = original.clone();
            super::detach(&mut v, model);
            assert_eq!(v["source"], "none");
            assert_eq!(v["modelRemoved"] == true, model);
            for key in ["lotSize", "lightUnits", "menu"] {
                assert_eq!(v[key], original[key]);
            }
            for key in ["assetPath", "materialSlots", "modelTransform"] {
                assert!(v[key].is_null());
            }
        }
    }
}

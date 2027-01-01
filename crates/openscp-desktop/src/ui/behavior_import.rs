//! Only bind project-relative files returned by the shared asset importer.
//! Menu art is content addressed to keep undo and discard non-destructive.
use super::*;
use std::path::Path;

#[derive(Clone, Copy)]
pub(super) enum Binding {
    Model(usize),
    Annex,
    Slot(&'static str),
    Art(&'static str),
}
pub(super) struct Import {
    relative: String,
    size: Option<[f32; 2]>,
    image: Option<Arc<gpui::Image>>,
    blend: bool,
    warning: Option<String>,
    scene: Option<Value>,
    annex: Option<Value>,
}
impl Binding {
    fn value(self, data: &Value) -> &str {
        let v = match self {
            Self::Annex => &Value::Null,
            Self::Model(0) => data.get("assetPath").unwrap_or(&data["nativeLotm"]),
            Self::Model(n) => &data["lodModels"][n - 1],
            Self::Slot(k) => &data["materialSlots"][k],
            Self::Art(k) => &data["menu"][k],
        };
        v.as_str().unwrap_or_default()
    }
    fn accepts(self, path: &Path, dependent: bool) -> bool {
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match self {
            Self::Model(0) => {
                matches!(ext.as_str(), "lotm" | "blend") || (!dependent && ext == "glb")
            }
            Self::Model(_) | Self::Annex => matches!(ext.as_str(), "lotm" | "blend"),
            Self::Art("marqueePng") => matches!(ext.as_str(), "png" | "jpg" | "jpeg"),
            Self::Slot("params") => ext == "json",
            _ => ext == "png",
        }
    }
    pub(super) fn apply(self, data: &mut Value, import: Option<&Import>) {
        let path = import.map(|v| v.relative.as_str()).unwrap_or_default();
        match self {
            Self::Annex => {
                if let Some(row) = import.and_then(|i| i.annex.as_ref()) {
                    if data["nearbyDraft"].is_null() {
                        data["nearbyDraft"] = json!([]);
                    }
                    if let Some(rows) = data["nearbyDraft"].as_array_mut() {
                        rows.push(row.clone());
                    }
                }
            }
            Self::Art(k) => menu::binding(data)[k] = json!(path),
            Self::Slot(k) => {
                if import.is_some() {
                    data["materialSlots"][k] = json!(path)
                } else if let Some(slots) = data["materialSlots"].as_object_mut() {
                    slots.remove(k);
                }
            }
            Self::Model(0) => {
                let vacant = self.value(data).is_empty();
                if let Some(m) = data.as_object_mut() {
                    for k in [
                        "assetPath",
                        "nativeLotm",
                        "nativeBlender",
                        "modelRemoved",
                        "pendingScene",
                    ] {
                        m.remove(k);
                    }
                }
                if let Some(import) = import {
                    data["source"] = json!(if path.ends_with(".lotm") {
                        "lotm"
                    } else {
                        "glb"
                    });
                    data["assetPath"] = json!(path);
                    if import.blend {
                        data["nativeLotm"] = json!(path);
                        data["nativeBlender"] = json!(true);
                    }
                    if let Some(scene) = &import.scene {
                        data["pendingScene"] = scene.clone();
                    }
                    if let Some(size) = import.size.filter(|_| vacant) {
                        data["lotSize"] = json!(size);
                    }
                } else {
                    data["source"] = json!("none");
                    data["modelRemoved"] = json!(true);
                }
            }
            Self::Model(n) => {
                if data["lodModels"].is_null() {
                    data["lodModels"] = json!([]);
                }
                if let Some(list) = data["lodModels"].as_array_mut() {
                    if import.is_none() {
                        if list.len() == n {
                            list.pop();
                        }
                    } else if list.len() + 1 == n {
                        list.push(json!(path))
                    } else if let Some(item) = list.get_mut(n - 1) {
                        *item = json!(path)
                    }
                }
            }
        }
    }
}
pub(super) fn line(
    b: &Behaviors,
    binding: Binding,
    label: String,
    enabled: bool,
    remove: bool,
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let l = p.language;
    let path = binding.value(&b.draft.data);
    let mut line = row()
        .min_h(px(32.))
        .flex_none()
        .child(div().flex_none().w(px(148.)).child(label));
    if let Some(pic) = b.assets.images.get(path) {
        line = line.child(
            img(pic.clone())
                .w(px(88.))
                .h(px(48.))
                .object_fit(ObjectFit::Contain),
        );
    }
    let id = match binding {
        Binding::Annex => "annex".to_owned(),
        Binding::Model(i) => format!("lod-{i}"),
        Binding::Art(k) | Binding::Slot(k) => k.to_owned(),
    };
    line = if path.is_empty() {
        line.child(
            muted(p, l.t("未绑定", "Unbound"))
                .truncate()
                .flex_1()
                .min_w_0(),
        )
    } else {
        line.child(
            path_text(
                p,
                SharedString::from(format!("asset-binding-path-{id}")),
                path,
            )
            .text_color(rgb(p.muted)),
        )
    };
    if enabled {
        line = line.child(ctl(
            SharedString::from(format!("asset-import-{id}")),
            if path.is_empty() {
                l.t("导入", "Import")
            } else {
                l.t("替换", "Replace")
            },
            false,
            cx,
            move |s, _, cx| s.asset_pick(binding, cx),
        ));
        if remove && !path.is_empty() {
            line = line.child(ctl(
                SharedString::from(format!("asset-clear-{id}")),
                l.t("解绑", "Unbind"),
                false,
                cx,
                move |s, _, cx| {
                    s.edit_behavior(cx, |b, _| b.mutate(|d| binding.apply(&mut d.data, None)))
                },
            ));
        }
    }
    let slot = match binding {
        Binding::Art("marqueePng") => ImageSlot::PngJpeg,
        Binding::Slot("params") | Binding::Model(_) | Binding::Annex => return line,
        Binding::Slot(_) | Binding::Art(_) => ImageSlot::Png,
    };
    line.when(enabled, |d| d.image_drop(slot, cx, move |s, files, _, cx| {
        s.asset_files(binding, Some(files), cx)
    }))
}

pub(super) fn imported(
    a: &Services,
    project: &str,
    binding: Binding,
    path: PathBuf,
    l: Locale,
) -> Result<Import, CommandError> {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("LOTM")
        .to_owned();
    let blend = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("blend"));
    let (action, payload) = match binding {
        Binding::Art(key) => (
            "import-menu-image",
            json!({"kind":if key=="iconPng"{"icon"}else{"marquee"},"path":path,"contentAddressed":true}),
        ),
        _ => ("import-asset", json!({"path":path})),
    };
    let response = a.block_on(code_flow(
        &a.state,
        FlowRequest {
            project: project.into(),
            action: action.into(),
            payload,
        },
    ))?;
    let relative = response["asset"]
        .as_str()
        .ok_or_else(|| support::invalid(l.t("导入失败。", "Import failed.")))?
        .to_owned();
    let image = if matches!(binding, Binding::Art(_)) {
        Some(
            workflow::artwork(a, project, &relative)
                .ok()
                .and_then(variant::image)
                .ok_or_else(|| {
                    support::invalid(l.t("无法读取图片。", "Could not decode the image."))
                })?,
        )
    } else {
        None
    };
    let size = if matches!(binding, Binding::Model(_) | Binding::Annex) {
        Some(workflow::model_footprint(a, project, &relative).map_err(support::invalid)?)
    } else {
        None
    };
    let scene = response["scene"]
        .get("document")
        .filter(|v| v.is_object())
        .cloned();
    let warning = response["sceneError"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| {
            scene.as_ref().and_then(|scene| {
                (!array(&scene["errors"]).is_empty()).then(|| scene["errors"].to_string())
            })
        });
    let annex = matches!(binding, Binding::Annex).then(|| json!({"name":name,"model":relative}));
    Ok(Import {
        scene,
        annex,
        relative,
        size,
        image,
        blend,
        warning,
    })
}

fn annex_batch(
    a: &Services,
    project: &str,
    mut existing: Vec<Value>,
    paths: Vec<PathBuf>,
    radius: Value,
    l: Locale,
) -> Result<Vec<Value>, CommandError> {
    if existing.len() + paths.len() > 16 {
        return Err(support::invalid(l.t(
            "附楼数量超过剩余槽位。",
            "Too many annexes for the remaining slots.",
        )));
    }
    if !paths.iter().all(|path| Binding::Annex.accepts(path, true)) {
        return Err(support::invalid(l.t(
            "附楼需要 LOTM 或 Blender 文件。",
            "Annexes require LOTM or Blender files.",
        )));
    }
    for path in paths {
        let pick = imported(a, project, Binding::Annex, path, l)?;
        if let Some(message) = pick.warning {
            return Err(support::invalid(message));
        }
        let model = pick.annex.ok_or_else(|| support::invalid("ANNEX_MODEL"))?;
        let size = pick
            .size
            .ok_or_else(|| support::invalid("ANNEX_DIMENSIONS"))?;
        let mut row = annex::prepare(a, project, &existing, model, size, pick.scene, l)?;
        if radius.is_number() {
            row["radius"] = radius.clone();
        }
        existing.push(row);
    }
    Ok(existing)
}
impl Studio {
    pub(super) fn asset_pick(&mut self, binding: Binding, cx: &mut Context<Self>) {
        self.asset_files(binding, None, cx)
    }
    fn asset_files(&mut self, binding: Binding, dropped: Option<Vec<PathBuf>>, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let Some(project) = self.asset_project().map(str::to_owned) else {
            return;
        };
        let l = self.language;
        let title = match binding {
            Binding::Annex => l.t("导入附楼模型", "Import annex model"),
            Binding::Model(0) => l.t("导入建筑模型", "Import building model"),
            Binding::Model(_) => l.t("导入次级模型", "Import secondary LOD"),
            Binding::Slot("params") => l.t("选择材质参数 JSON", "Choose material parameters JSON"),
            Binding::Art("marqueePng") => {
                l.t("选择 PNG 或 JPEG 背景图", "Choose a PNG or JPEG marquee")
            }
            _ => l.t("选择 PNG 文件", "Choose a PNG"),
        };
        let dialog = crate::ui::path_dialog::pick_or_drop(
            cx,
            dropped,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: matches!(binding, Binding::Annex),
                prompt: Some(title.into()),
            },
            &[],
        );
        cx.spawn(async move|this,cx|{
            if let Ok(Ok(Some(mut paths)))=dialog.await && let Some(path)=paths.pop(){
                let _=this.update(cx,|s,cx|{
                    if s.asset_project()!=Some(project.as_str()) || s.shell.working{return}
                    let Some(b)=s.shell.flow.behavior.as_mut() else{return};
                    let dependent=b.assets.child || !array(&b.draft.data["nearbyDraft"]).is_empty() || !array(&b.draft.data["lodModels"]).is_empty();
                    if !binding.accepts(&path,dependent){
                        s.failed=Some(l.t("文件类型不匹配。次级模型和带附楼的主模型需要 LOTM 或 Blender 文件。","Incompatible file type. Secondary LODs and buildings with annexes require LOTM or Blender files.").into());
                        cx.notify();
                        return;
                    }
                    if let Err(e)=b.flush(cx,l){s.failed=Some(e);cx.notify();return;}
                    let existing=array(&b.draft.data["nearbyDraft"]).to_vec();
                    if matches!(binding,Binding::Annex){
                        paths.push(path);
                        let first=existing.len();
                        let radius=existing.get(b.assets.planner.selected).or_else(||existing.first()).map(|r|r["radius"].clone()).unwrap_or_default();
                        return s.service(cx,move|a|annex_batch(a,&project,existing,paths,radius,l),move|s,rows,cx|{
                            s.edit_behavior(cx,|b,_|{
                                b.assets.planner.selected=first;
                                b.mutate(|d|d.data["nearbyDraft"]=Value::Array(rows))
                            })
                        });
                    }
                    s.service(cx,move|a|{
                        let mut pick=imported(a,&project,binding,path,l)?;
                        if dependent {pick.scene=None;}
                        Ok((pick,source::read(a,&project)))
                    },move|s,(mut value,entries),cx|{
                        let Some(b)=s.shell.flow.behavior.as_mut() else{return};
                        b.assets.tree.replace(entries);
                        if matches!(binding,Binding::Model(0)){b.assets.native=None;b.assets.tgi=None;}
                        if let Some(pic)=value.image.take(){
                            b.assets.images.insert(value.relative.clone(),pic);
                        }
                        if let Binding::Model(n) = binding && n>0 && !b.assets.child && !b.assets.editing_primary {
                            let mut next=b.draft.data.clone();
                            binding.apply(&mut next,Some(&value));
                            s.commit_lod(next["lodModels"].clone(),n,cx);
                        } else {
                            b.mutate(|d|binding.apply(&mut d.data,Some(&value)));
                        }
                        if value.warning.is_some() {s.failed=value.warning;}
                    });
                });
            }
        }).detach()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Binding, Duration, INFO, Key, Locale, Panel, PathBuf, add, imported, json, service,
        workflow,
    };
    use crate::document::{self, Content, Loaded, Open};
    use std::fs;

    #[test]
    #[ignore = "requires Blender, local atlas and OPENSCP_TEST_BLEND with asset_with_full_elements.blend"]
    fn studio_native_blend_elements_save_and_reopen() {
        let resources = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri");
        let (folder, a, project) =
            super::super::super::tests::isolated_with_resources(Some(resources));
        let source = PathBuf::from(std::env::var_os("OPENSCP_TEST_BLEND").unwrap());
        let binding = Binding::Model(0);
        let open = || imported(&a, &project, binding, source.clone(), Locale(false)).unwrap();
        let model = open();
        assert!(model.warning.is_none(), "{:?}", model.warning);
        assert!(model.blend && model.relative.ends_with(".lotm"));
        assert!(folder.join(&model.relative).is_file());
        let (base, _) = workflow::asset_draft(&a, &project).unwrap();
        let mut data = base.authored.clone();
        binding.apply(&mut data, Some(&model));
        let lot = data["pendingScene"]["lot"].clone();
        assert_eq!(lot["meta"]["format"], "openscp.lot-ground");
        let (saved, _) = workflow::check_behavior(&a, &project, &base, data, true).unwrap();
        super::super::save_ground(&saved, &lot).unwrap();
        let (next, _) = workflow::load_behavior(&a, &project).unwrap();
        assert_eq!(next.authored["nativeBlender"], true);
        assert_eq!(next.authored["nativeLotm"], model.relative);
        let scene: serde_json::Value = serde_json::from_slice(&next.revision).unwrap();
        assert_eq!(scene["editor"]["workbench"]["lotStyle"]["authored"], true);
        assert!(folder.join("assets/lot/authored/mask.rgba").is_file());
        let (drawing, dims, pixels) =
            openscp_project::lot::Ground::open(&folder, [32., 32.]).unwrap();
        assert_eq!(drawing.meta["size"], json!([83.0, 74.0]));
        assert_eq!(drawing.meta["colors"][0][3], 2);
        assert_eq!(drawing.meta["colors"][1][3], 8);
        assert_eq!(dims, [1328, 1184]);
        assert_eq!(pixels.len(), 1328 * 1184 * 4);
        assert!(pixels.iter().any(|v| *v != 0));
        let units = scene["units"].as_array().unwrap();
        for (kind, count) in [("light", 31), ("prop", 8), ("effect", 1)] {
            assert_eq!(
                units.iter().filter(|v| v["kind"] == kind).count(),
                count,
                "{kind}"
            );
        }
        assert_eq!(next.authored["lightUnits"].as_array().unwrap().len(), 31);
        let cached = open();
        assert_eq!(cached.relative, model.relative);
        assert_eq!(
            cached.scene.as_ref().unwrap()["units"]
                .as_array()
                .unwrap()
                .len(),
            40
        );
    }

    #[test]
    fn studio_new_asset_and_concurrent_creator_protection() {
        let (folder, a, project) = super::super::super::tests::isolated();
        let (base, _) = workflow::asset_draft(&a, &project).unwrap();
        assert!(base.revision.is_empty());
        let mut changes = base.authored.clone();
        let l = Locale(true);
        Key::Size(0).patch(&mut changes, "48", l).unwrap();
        Key::Menu("label").patch(&mut changes, "Park", l).unwrap();
        assert!(
            Key::Menu("constructionCost")
                .patch(&mut changes, "-1", l)
                .is_err()
        );
        changes["menu"]["enabled"] = json!(true);
        changes["menu"]["entries"] =
            json!([{"id":"menu-1","dimension":"city","categoryInstance":"899BEA70"}]);
        let (_, report) =
            workflow::check_behavior(&a, &project, &base, changes.clone(), false).unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let file = folder.join("asset.lot.json");
        assert!(!file.exists());
        let (saved, _) =
            workflow::check_behavior(&a, &project, &base, changes.clone(), true).unwrap();
        assert_eq!(saved.authored, changes);
        assert_eq!(
            workflow::check_behavior(&a, &project, &base, changes, true)
                .err()
                .unwrap(),
            "flow.stale"
        );
        assert_eq!(fs::read(&file).unwrap(), *saved.revision);
        let Loaded::Doc(doc) = document::open(&file, Open::Auto).unwrap() else {
            panic!()
        };
        let Content::Scene { json, .. } = doc.content else {
            panic!()
        };
        assert_eq!(json["lot"]["size"], json!([48., 32.]));
        let (mut ground, _, pixels) =
            openscp_project::lot::Ground::open(&folder, [8., 8.]).unwrap();
        assert!(ground.can_apply);
        ground.applied = true;
        ground.save(&pixels).unwrap();
        assert_eq!(
            workflow::check_behavior(&a, &project, &saved, saved.authored.clone(), true)
                .err()
                .unwrap(),
            "flow.stale"
        );
        let (reopened, _) = workflow::asset_draft(&a, &project).unwrap();
        assert_eq!(reopened.authored, saved.authored);
        assert!(Panel::load(&a, &project, &reopened).ground);
    }

    #[test]
    #[ignore = "requires OPENSCP_STUDIO_MODEL and OPENSCP_GAME_DATA"]
    fn studio_native_lotm_asset_to_actions_and_package_readback() {
        let file = PathBuf::from(std::env::var_os("OPENSCP_STUDIO_MODEL").unwrap());
        let (folder, a, project) = super::super::super::tests::isolated();
        a.block_on(service::settings::settings_set_game_directory(
            &a.state,
            service::settings::GameDirectoryRequest {
                path: std::env::var("OPENSCP_GAME_DATA").unwrap(),
            },
        ))
        .unwrap();
        let l = Locale(false);
        let (base, _) = workflow::asset_draft(&a, &project).unwrap();
        let mut changes = base.authored.clone();
        let model = imported(&a, &project, Binding::Model(0), file, l).unwrap();
        Binding::Model(0).apply(&mut changes, Some(&model));
        Key::Offset(0).patch(&mut changes, "0.125", l).unwrap();
        assert_eq!(changes["modelTransform"][9], 0.125);
        let png = folder.join("icon.png");
        image::RgbaImage::from_pixel(64, 64, image::Rgba([0, 128, 180, 255]))
            .save(&png)
            .unwrap();
        for key in ["iconPng", "marqueePng"] {
            let art = imported(&a, &project, Binding::Art(key), png.clone(), l).unwrap();
            assert!(art.image.is_some());
            Binding::Art(key).apply(&mut changes, Some(&art));
        }
        changes["menu"]["enabled"] = json!(true);
        changes["menu"]["label"] = json!("Studio Park");
        changes["menu"]["entries"] =
            json!([{"id":"menu-1","dimension":"city","categoryInstance":"899BEA70"}]);
        add(&mut changes, INFO, l).unwrap();
        add(&mut changes, "park", l).unwrap();
        // Use the normal path-planning commands. The park host consumes
        // the pedestrian path and validates all path tables at behavior-bind.
        let path = super::super::paths::create(&mut changes, "pedestrian");
        let edge = changes["lotSize"][1].as_f64().unwrap() as f32 * 0.5;
        for point in [[0., edge, 0.], [0., edge * 0.5, 0.], [0., 0., 0.]] {
            super::super::paths::append(&mut changes, path, point);
        }
        let (_, report) =
            workflow::check_behavior(&a, &project, &base, changes.clone(), true).unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let (mut ground, _, mut pixels) =
            openscp_project::lot::Ground::open(&folder, [32., 32.]).unwrap();
        ground.applied = true;
        ground.meta["slots"][0] = json!(true);
        pixels.chunks_exact_mut(4).for_each(|pixel| pixel[0] = 255);
        ground.save(&pixels).unwrap();
        let (saved, _) = workflow::load_behavior(&a, &project).unwrap();
        let panel = Panel::load(&a, &project, &saved);
        assert_eq!(panel.images.len(), 2);
        assert!(panel.ground);
        let Loaded::Doc(doc) = document::open(&folder.join("asset.lot.json"), Open::Auto).unwrap()
        else {
            panic!()
        };
        let Content::Scene {
            building: Some(model),
            ..
        } = doc.content
        else {
            panic!("missing LOTM preview")
        };
        assert!(!model.vertices.is_empty());
        assert!(
            model
                .parts
                .iter()
                .any(|p| p.facade.as_ref().is_some_and(|f| f.maps.interior.is_some())),
            "missing interior"
        );
        eprintln!(
            "{} vertices, {} material sections, {} facade parts",
            model.vertices.len(),
            model.parts.len(),
            model.colored
        );
        let root = folder.to_string_lossy().to_string();
        let result = a.enqueue(root.clone(), Some("Studio Park".into())).unwrap();
        assert_eq!(result["logic"]["menu"], true);
        let start = std::time::Instant::now();
        loop {
            use service::build_queue::BuildJobStatus;
            let entries = a.queue().list(&root);
            let job = entries
                .iter()
                .find(|j| j.id == result["jobId"].as_str().unwrap())
                .unwrap();
            match job.status {
                BuildJobStatus::Finished => {
                    let summary = job.result.as_ref().unwrap();
                    let path = PathBuf::from(summary["path"].as_str().unwrap());
                    let package = dbpf::Package::open(&path).unwrap();
                    assert!(!summary["menuInstance"].is_null());
                    assert!(!package.entries().is_empty());
                    use service::workspace::{CodePathRequest, code_package_observable_units};
                    let relative_path = path
                        .canonicalize()
                        .unwrap()
                        .strip_prefix(&folder)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    let request = || CodePathRequest {
                        project: project.clone(),
                        relative_path: relative_path.clone(),
                    };
                    let hosts = a
                        .block_on(code_package_observable_units(&a.state, request(), None))
                        .unwrap();
                    assert!(!hosts.is_empty(), "No observable host in {relative_path}");
                    for host in hosts {
                        let members = a
                            .block_on(code_package_observable_units(
                                &a.state,
                                request(),
                                Some(host),
                            ))
                            .unwrap();
                        assert_eq!(members.first(), Some(&host));
                        let unique: std::collections::HashSet<_> =
                            members.iter().copied().collect();
                        assert_eq!(unique.len(), members.len());
                        for &member in &members {
                            assert!(
                                package
                                    .entries()
                                    .iter()
                                    .any(|entry| entry.id.instance == member)
                            );
                        }
                        eprintln!("capture host 0x{host:08X} members {members:08X?}");
                    }
                    eprintln!(
                        "{} {} {}",
                        path.display(),
                        package.entries().len(),
                        summary["sha256"]
                    );
                    break;
                }
                BuildJobStatus::Failed => panic!("{:?}", job.error),
                _ => {
                    assert!(start.elapsed().as_secs() < 600, "{:?}", job.status);
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
}

#[cfg(test)]
mod child_tests {
    use super::{Binding, Locale, PathBuf, annex, imported, json, workflow};
    use serde_json::Value;
    #[test]
    #[ignore = "requires OPENSCP_STUDIO_MODEL"]
    fn studio_native_annex_batch_and_model_thumbnail() {
        let (folder, a, project) = super::super::super::tests::isolated();
        let file = PathBuf::from(std::env::var_os("OPENSCP_STUDIO_MODEL").unwrap());
        let rows = super::annex_batch(
            &a,
            &project,
            vec![],
            vec![file.clone(), file.clone()],
            json!(420),
            Locale(false),
        )
        .unwrap();
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0]["name"], rows[1]["name"]);
        assert_eq!(rows[1]["radius"], 420);
        assert_eq!(rows[1]["slot"], 1);
        let dir = folder
            .join("annexes")
            .join(rows[1]["project"].as_str().unwrap());
        let image = annex::thumb::render(&dir, rows[1]["model"].as_str().unwrap()).unwrap();
        assert!(image.triangles > 0 && image.size.z > 0.);
        assert!(
            super::annex_batch(
                &a,
                &project,
                rows,
                vec![file; 15],
                Value::Null,
                Locale(false)
            )
            .is_err()
        );
    }
    #[test]
    #[ignore = "requires OPENSCP_STUDIO_MODEL"]
    fn studio_native_annex_lods_scene_lights_and_ground() {
        let (folder, a, project) = super::super::super::tests::isolated();
        let l = Locale(false);
        let file = PathBuf::from(std::env::var_os("OPENSCP_STUDIO_MODEL").unwrap());
        let model = imported(&a, &project, Binding::Annex, file, l).unwrap();
        let scene = json!({"format":"openscp.blend-scene/1","units":[{"kind":"light","index":82,
            "transform":{"matrix":[1,0,0,0,1,0,0,0,1,0,0,8]},"lightType":"Point",
            "color":[0.7,0.8,0.9],"outerRadius":10.0,"volumetricStrength":0.8,"fields":[]}],"lot":null,"errors":[]});
        let row = annex::prepare(
            &a,
            &project,
            &[],
            model.annex.unwrap(),
            model.size.unwrap(),
            Some(scene),
            l,
        )
        .unwrap();
        let id = row["project"].as_str().unwrap();
        let child = format!("{project}/annexes/{id}");
        let (saved, _) = workflow::load_behavior(&a, &child).unwrap();
        let root = folder.join("annexes").join(id);
        assert!(root.join("assets/lot/authored/mask.rgba").is_file());
        let result: Value = serde_json::from_slice(&saved.revision).unwrap();
        assert_eq!(result["units"][0]["id"], "light:0");
        assert_eq!(result["units"][0]["volumetricStrength"], 0.8);
        assert_eq!(result["editor"]["workbench"]["lotStyle"]["authored"], true);
        assert!(
            result["editor"]["workbench"]["writes"]
                .as_array()
                .unwrap()
                .contains(&json!("lights"))
        );
        let levels = saved.authored["lodModels"].as_array().unwrap();
        let mut path = model.relative;
        for lod in levels {
            let previous = workflow::project_model(&root, &path).unwrap();
            path = lod.as_str().unwrap().to_owned();
            let next = workflow::project_model(&root, &path).unwrap();
            let count = |m: &workflow::WorkbenchModel| {
                m.meshes
                    .iter()
                    .map(|(mesh, _)| mesh.indices.len() / 3)
                    .sum::<usize>()
            };
            eprintln!("LOD: {} -> {} triangles", count(&previous), count(&next));
            assert!(count(&next) < count(&previous));
            assert_eq!(next.materials, previous.materials);
        }
        let (base, _) = workflow::asset_draft(&a, &project).unwrap();
        let mut data = base.authored.clone();
        data["nearbyDraft"] = json!([row]);
        annex::patch(&mut data, 0, "name", "Wing", l).unwrap();
        assert!(annex::patch(&mut data, 0, "limit", "0", l).is_err());
        let (parent, _) = workflow::check_behavior(&a, &project, &base, data, true).unwrap();
        assert_eq!(parent.authored["nearbyDraft"][0]["name"], "Wing");
        assert_ne!(parent.path, saved.path);
    }
}

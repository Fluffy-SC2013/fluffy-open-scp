//! Building logic edits belong to the scene, never to the package graph.
//! A saved draft can still have compiler diagnostics. Actions remains the
//! only build entry and retains its complete validation and recording path.
use super::*;
use gpui_component::{Disableable, switch::Switch};
use serde_json::Value;
use workflow::{BehaviorReport, BehaviorSource};
#[path = "behavior_assets.rs"]
mod assets;
pub(in crate::ui::shell) use assets::inspector::properties as effect_panel;
pub(in crate::ui::shell) use assets::parts::performance;
#[path = "behavior_graph.rs"]
mod graph;
#[cfg(test)]
#[path = "behavior_wiring.rs"]
mod wiring;
use graph::*;
#[path = "behavior_fields.rs"]
mod fields;
#[cfg(test)]
#[path = "behavior_tests.rs"]
mod tests;
#[path = "behavior_view.rs"]
mod view;

#[derive(Clone)]
struct Draft {
    data: Value,
    selected: String,
    suspended: Option<Value>,
    removed: Vec<Value>,
}
impl Draft {
    fn new(data: Value) -> Self {
        let mut d = Self {
            data,
            selected: String::new(),
            suspended: None,
            removed: vec![],
        };
        d.select_first();
        d
    }
    fn select_first(&mut self) {
        self.selected = nodes(&self.data)
            .iter()
            .find(|n| n["kind"] == INFO || self.data["megaTower"].is_null())
            .map(id)
            .unwrap_or_default()
            .into()
    }
    fn mode(&mut self, on: bool) {
        if on == !self.data["megaTower"].is_null() {
            return;
        }
        if on {
            self.data["megaTower"] = self
                .suspended
                .take()
                .unwrap_or_else(|| json!({"floors":[{"kind":"commercial"}]}));
        } else if let Some(m) = self.data.as_object_mut() {
            self.suspended = m.remove("megaTower");
        }
        self.select_first()
    }
    fn toggle(&mut self, k: &str, on: bool) {
        if self.data["megaTower"].is_null() || recipes(&self.data).contains(&k) == on {
            return;
        }
        if !on {
            self.removed.extend(
                array(&self.data["megaTower"]["floors"])
                    .iter()
                    .filter(|f| f["kind"] == k)
                    .cloned(),
            );
        }
        switch_recipe(&mut self.data, k, on);
        if on
            && let Some(list) = self.data["megaTower"]["floors"].as_array_mut()
            && let Some(floor) = list.last_mut()
            && floor["kind"] == k
            && let Some(i) = self.removed.iter().rposition(|f| f["kind"] == k)
        {
            *floor = self.removed.remove(i)
        }
    }
}
pub(in crate::ui::shell) struct Behaviors {
    effect_scroll: gpui::ScrollHandle,
    project: String,
    base: BehaviorSource,
    draft: Draft,
    undo: Vec<Draft>,
    redo: Vec<Draft>,
    edit: Option<fields::Edit>,
    assets: assets::Panel,
    report: Option<BehaviorReport>,
    conflicts: Vec<String>,
}
impl Behaviors {
    pub(in crate::ui::shell) fn leaf_sheet_open(&self) -> bool {
        self.assets.sheet.is_some()
    }
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub(in crate::ui::shell) fn authored(&self) -> &Value {
        &self.base.authored
    }
    fn pending(&self, cx: &App) -> bool {
        self.edit.as_ref().is_some_and(|e| e.changed(cx))
            || self.assets.pending(cx)
            || self
                .assets
                .sheet
                .as_ref()
                .is_some_and(|v| v.dirty(&self.draft.data, cx))
    }
    pub(super) fn changed(&self, cx: &App) -> bool {
        self.pending(cx) || self.draft.data != self.base.authored
    }
    fn mutate(&mut self, op: impl FnOnce(&mut Draft)) {
        let before = self.draft.clone();
        op(&mut self.draft);
        if before.data != self.draft.data {
            if self.undo.len() == 40 {
                self.undo.remove(0);
            }
            self.undo.push(before);
            self.redo.clear();
            self.invalidate()
        }
    }
    fn invalidate(&mut self) {
        self.assets.invalidate_projection();
        self.report = None;
        self.conflicts.clear()
    }
    fn flush(&mut self, cx: &App, l: Locale) -> Result<(), String> {
        if self.assets.sheet.is_some() {
            return Err(l
                .t(
                    "请先应用或取消行为编辑。",
                    "Apply or cancel your behavior edits first.",
                )
                .into());
        }
        if let Some(edit) = self.edit.as_ref()
            && edit.changed(cx)
        {
            let params = edit.apply(
                &self.draft.data["logic"]["params"][&self.draft.selected],
                cx,
                l,
            )?;
            self.mutate(|d| d.data["logic"]["params"][&d.selected] = params)
        }
        self.edit = None;
        if let Some(data) = self.assets.patch(&self.draft.data, cx, l)? {
            self.mutate(|d| d.data = data)
        }
        Ok(())
    }
    fn history(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(previous) = from.pop() {
            if previous.data["savedUnits"] != self.draft.data["savedUnits"]
                || previous.data["pendingScene"]["units"] != self.draft.data["pendingScene"]["units"]
            {
                self.assets.reset_unit_indices();
            }
            self.assets
                .reset_changed_indices(&self.draft.data, &previous.data);
            to.push(std::mem::replace(&mut self.draft, previous));
            self.assets.sync_drawing(&self.draft.data);
            self.invalidate()
        }
    }
}
fn message(e: String, l: Locale) -> String {
    match e.as_str() {
        "behavior.missing" => l
            .t(
                "请先在项目中保存建筑场景 asset.lot.json。",
                "Save the building scene asset.lot.json in this project first.",
            )
            .into(),
        "behavior.invalid" => l
            .t(
                "场景中的工作台数据格式无效，未写入更改。",
                "The scene contains malformed workbench data. Nothing was written.",
            )
            .into(),
        "behavior.large" => l
            .t("建筑场景超过 512 MB。", "Building scene exceeds 512 MB.")
            .into(),
        _ => explain(e, l),
    }
}
impl Studio {
    fn behavior_busy(&self, cx: &App) -> bool {
        self.shell.working || self.busy || self.changed() || self.shell.text_changed(cx)
    }
    fn block_behavior(&mut self, cx: &mut Context<Self>) -> bool {
        if self.behavior_busy(cx) {
            if !self.shell.working && !self.busy {
                self.failed = Some(
                    self.language
                        .t(
                            "请先保存或放弃文本与场景编辑。",
                            "Save or discard text and scene edits first.",
                        )
                        .into(),
                );
                cx.notify()
            }
            return true;
        }
        false
    }
    pub(in crate::ui::shell) fn open_behavior(&mut self, cx: &mut Context<Self>) {
        self.open_asset_target(None, assets::Section::Scene, cx);
    }
    fn asset_project(&self) -> Option<&str> {
        self.shell
            .flow
            .behavior
            .as_ref()
            .map(|b| b.project.as_str())
    }
    fn open_asset_target(
        &mut self,
        child: Option<String>,
        tab: assets::Section,
        cx: &mut Context<Self>,
    ) {
        if self.block_behavior(cx) || self.flow_guard(cx) {
            return;
        }
        let Some(state) = self.shell.flow.doc.as_ref() else {
            return;
        };
        if state.metadata["mod_type"] != "assets" {
            return;
        }
        let parent = state.graph.project.clone();
        let project = if let Some(key) = &child {
            if key.len() != 32 || !key.bytes().all(|c| c.is_ascii_hexdigit()) {
                return;
            }
            format!("{parent}/annexes/{key}")
        } else {
            parent.clone()
        };
        let l = self.language;
        let annex = child.is_some();
        self.read_service(
            cx,
            move |a| {
                let (base, report) = workflow::asset_draft(a, &project)
                    .map_err(|e| support::invalid(message(e, l)))?;
                let bins = bins(&base.authored, annex);
                let assets = assets::Panel::load(a, &project, &base);
                Ok((project, base, report, bins, assets))
            },
            move |s, (project, base, report, conflicts, mut assets), cx| {
                if s.shell.flow.project() != Some(parent.as_str()) || s.shell.flow.changed(cx) {
                    return;
                }
                assets.section = tab;
                assets.child = child.is_some();
                s.shell.flow.behavior = Some(Behaviors {
                    effect_scroll: Default::default(),
                    project,
                    draft: Draft::new(base.authored.clone()),
                    base,
                    undo: vec![],
                    redo: vec![],
                    edit: None,
                    assets,
                    report: Some(report),
                    conflicts,
                });
                assets::issues::focus_after_load(s, cx);
            },
        )
    }
    fn edit_behavior(&mut self, cx: &mut Context<Self>, op: impl FnOnce(&mut Behaviors, Locale)) {
        if self.shell.working {
            return;
        }
        let Some(b) = self.shell.flow.behavior.as_mut() else {
            return;
        };
        self.failed = None;
        self.saved = false;
        if let Err(e) = b.flush(cx, self.language) {
            self.failed = Some(e)
        } else {
            let previous = b.assets.section;
            op(b, self.language);
            if previous != assets::Section::Paths && b.assets.section == assets::Section::Paths {
                b.assets.enter_paths();
            }
            b.assets.sync_drawing(&b.draft.data);
        }
        cx.notify()
    }
    pub(in crate::ui::shell) fn set_recipe_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        self.edit_behavior(cx, |b, _| b.mutate(|d| d.mode(on)))
    }
    pub(in crate::ui::shell) fn toggle_recipe(
        &mut self,
        k: &str,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        self.edit_behavior(cx, |b, _| b.mutate(|d| d.toggle(k, on)))
    }
    pub(in crate::ui::shell) fn add_behavior(&mut self, k: &str, cx: &mut Context<Self>) {
        self.edit_behavior(cx, |b, l| {
            b.mutate(|d| {
                if !d.data["megaTower"].is_null() && k != INFO {
                    return;
                }
                if let Some(id) = add(&mut d.data, k, l) {
                    d.selected = id
                }
            })
        })
    }
    fn close_behavior(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        if self.shell.flow.changed(cx) {
            return self.review_after(true, true, cx);
        }
        self.return_overview(cx)
    }
    fn return_overview(&mut self, cx: &mut Context<Self>) {
        if self
            .shell
            .flow
            .behavior
            .as_ref()
            .is_some_and(|b| b.assets.child)
        {
            return self.open_asset_target(None, assets::Section::Annex, cx);
        }
        if let Some(b) = self.shell.flow.behavior.as_mut() {
            b.assets.show_overview();
        }
        cx.notify()
    }
    pub(super) fn save_behavior(&mut self, cx: &mut Context<Self>) {
        self.review_behavior(true, cx)
    }
    fn review_behavior(&mut self, save: bool, cx: &mut Context<Self>) {
        self.review_after(save, false, cx)
    }
    fn review_after(&mut self, save: bool, returning: bool, cx: &mut Context<Self>) {
        self.review_asset(save, returning, None, cx)
    }
    // ModAssetWorkbench.commitLod: publish the proposed paths and selected
    // level only after the scene revision was written successfully.
    fn commit_lod(&mut self, levels: Value, inspect: usize, cx: &mut Context<Self>) {
        self.review_asset(true, false, Some((levels, inspect)), cx)
    }
    fn review_asset(
        &mut self,
        save: bool,
        returning: bool,
        lod: Option<(Value, usize)>,
        cx: &mut Context<Self>,
    ) {
        if self.block_behavior(cx) {
            return;
        }
        let Some(project) = self.asset_project().map(str::to_owned) else {
            return;
        };
        let Some(b) = self.shell.flow.behavior.as_mut() else {
            return;
        };
        let l = self.language;
        if let Err(e) = b.flush(cx, l) {
            self.failed = Some(e);
            cx.notify();
            return;
        }
        if save && b.assets.panel.as_ref().is_some_and(|c| c.loading()) {
            self.failed = Some(l.t(
                "自定义面板正在加载。请稍后保存，或切回继承建筑配方。",
                "Wait for the custom panel to load before saving, or switch back to the inherited recipe.",
            ).into());
            cx.notify();
            return;
        }
        // PackageProjectForm.save writes package.json first with its original
        // revision. A rejected write leaves the entire draft untouched.
        if save {
            let request = match b.assets.manifest.request(&project, l, cx) {
                Ok(request) => request,
                Err(message) => {
                    self.failed = Some(message);
                    cx.notify();
                    return;
                }
            };
            if let Some(request) = request {
                return self.service(
                    cx,
                    move |a| a.block_on(code_write_text(&a.state, request)),
                    move |s, doc, cx| {
                        if s.asset_project() != Some(project.as_str()) {
                            return;
                        }
                        let Some(b) = s.shell.flow.behavior.as_mut() else {
                            return;
                        };
                        let metadata = b.assets.manifest.saved(doc, cx);
                        let more = lod.is_some() || b.changed(cx);
                        if !b.assets.child
                            && let Some(state) = s.shell.flow.doc.as_mut()
                        {
                            state.metadata = metadata;
                        }
                        if more {
                            s.review_asset(true, returning, lod, cx)
                        } else {
                            s.saved = true;
                            if returning {
                                s.return_overview(cx);
                            }
                        }
                    },
                );
            }
        }
        let panel_request = if save {
            b.assets
                .panel
                .as_ref()
                .and_then(assets::panels::Config::request)
        } else {
            None
        };
        let source = b.base.clone();
        let removals = if save && b.draft.data["source"] == "none" {
            std::mem::take(&mut b.assets.to_remove)
        } else {
            vec![]
        };
        let removed = !removals.is_empty();
        let mut data = b.draft.data.clone();
        let annex = b.assets.child;
        normalize_workers(&mut data);
        if let Some((levels, _)) = lod.as_ref() {
            data["lodModels"] = levels.clone()
        }
        self.service(
            cx,
            move |a| {
                #[cfg(feature = "shell-smoke")]
                let start = std::time::Instant::now();
                let concerns = bins(&data, annex);
                let ground = data["pendingScene"]
                    .get("lot")
                    .filter(|v| v.is_object())
                    .cloned();
                let tree_changed = source.revision.is_empty()
                    || removed
                    || ground.is_some()
                    || panel_request.is_some();
                let (mut next, mut report) =
                    workflow::check_behavior(a, &project, &source, data, save)
                        .map_err(|e| support::invalid(message(e, l)))?;
                for relative_path in removals {
                    if let Err(error) = a.block_on(service::workspace::code_delete_file(
                        &a.state,
                        service::workspace::CodeDeleteFileRequest {
                            project: project.clone(),
                            relative_path,
                        },
                    )) {
                        report.warnings.push(format!(
                            "{}  {}",
                            l.t(
                                "场景已保存，移除模型文件失败。",
                                "The scene was saved but model removal failed."
                            ),
                            error_text(error)
                        ));
                    }
                }
                if save && let Some(lot) = ground {
                    match assets::save_ground(&next, &lot)
                        .and_then(|()| workflow::load_behavior(a, &project))
                    {
                        Ok((saved, _)) => next = saved,
                        Err(e) => report.warnings.push(format!(
                            "{}  {e}",
                            l.t("地面初始化失败。", "Could not initialize ground.")
                        )),
                    }
                }
                // check_behavior returns the authored projection parsed from
                // the exact bytes already verified against disk.
                let panel = panel_request
                    .map(|request| assets::panels::Config::commit(a, &project, request));
                let metadata = if save {
                    Some((
                        assets::manifest::read(a, &project).ok(),
                        tree_changed
                            .then(|| assets::source::read(a, &project))
                            .flatten(),
                    ))
                } else {
                    None
                };
                #[cfg(feature = "shell-smoke")]
                eprintln!("Studio validate/write/readback {:?}", start.elapsed());
                Ok((project, next, report, concerns, panel, metadata))
            },
            move |s, (project, next, report, conflicts, panel, metadata), cx| {
                if s.asset_project() != Some(project.as_str()) {
                    return;
                }
                let Some(b) = s.shell.flow.behavior.as_mut() else {
                    return;
                };
                if save {
                    // A zero-density arrangement can remove every saved prop
                    // without adding a pending row. Replay the deletion too.
                    let scene_batch = !b.draft.data["pendingScene"].is_null()
                        || !b.draft.data["removedSceneRows"].is_null()
                        || b.draft.data["replaceSavedProps"] == true;
                    if let Some(ed) = s.editor.as_mut()
                        && let crate::document::Content::Scene {
                            source: Some(file),
                            json,
                            ..
                        } = &mut ed.doc.content
                    {
                        let geometry = !b.draft.data["pendingScene"].is_null()
                            || [
                                "paths",
                                "pathPointUnits",
                                "lightUnits",
                                "savedUnits",
                                "materialSlots",
                                "lotSize",
                                "assetPath",
                                "modelRemoved",
                                "modelTransform",
                            ]
                            .iter()
                            .any(|&k| b.base.authored[k] != next.authored[k]);
                        // The saved projection contains new lights in lightUnits.
                        // Replay the draft once, with additions in pendingScene.
                        let mut revision = next.clone();
                        if scene_batch {
                            revision.authored = b.draft.data.clone();
                        }
                        if file.rebase_behavior(json, &b.base, &revision) && geometry {
                            // The old viewport's instance buffers and unit offsets
                            // reference the previous geometry. Never re-save them.
                            s.viewport = None;
                            s.coordinate = None;
                            s.editor = None;
                            s.prepared = None;
                        }
                    }
                    if scene_batch {
                        b.assets.ground = serde_json::from_slice::<Value>(&next.revision)
                            .is_ok_and(|scene| {
                                scene["editor"]["workbench"]["lotStyle"]["authored"] == true
                            });
                        b.draft.data = next.authored.clone();
                        b.undo.clear();
                        b.redo.clear();
                    }
                    if let Some((_, index)) = lod {
                        b.mutate(|draft| {
                            draft.data["lodModels"] = next.authored["lodModels"].clone()
                        });
                        b.assets.show_level(index);
                    }
                    if b.draft.data != next.authored {
                        b.draft.data = next.authored.clone();
                    }
                    if let Some((doc, entries)) = metadata {
                        b.assets.tree.replace(entries);
                        b.assets.tree.saved_scene(next.revision.len());
                        if let Some(doc) = doc {
                            let value = b.assets.manifest.saved(doc, cx);
                            if !b.assets.child
                                && let Some(state) = s.shell.flow.doc.as_mut()
                            {
                                state.metadata = value;
                            }
                        }
                    }
                    if removed {
                        b.undo.clear();
                        b.redo.clear();
                    }
                    b.assets.refresh_units(&next);
                    b.base = next;
                    s.saved = true;
                    if let (Some(panel), Some(c)) = (panel, b.assets.panel.as_mut()) {
                        match panel {
                            Ok(saved) => c.accept(saved),
                            Err(error) => {
                                s.saved = false;
                                s.failed = Some(format!(
                                    "{}  {}",
                                    s.language.t(
                                        "场景已保存，建筑面板保存失败。",
                                        "Scene saved. The building panel could not be saved."
                                    ),
                                    crate::ui::feedback::message(&error_text(error), s.language)
                                ));
                            }
                        }
                    }
                }
                b.report = Some(report);
                b.conflicts = conflicts;
                if returning && s.saved {
                    s.return_overview(cx)
                }
            },
        )
    }
}

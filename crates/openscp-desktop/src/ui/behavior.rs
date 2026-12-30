//! Building logic edits belong to the scene, never to the package graph.
//! A saved draft can still have compiler diagnostics. Actions remains the
//! only build entry and retains its complete validation and recording path.
use super::*;
use gpui_component::{Disableable, switch::Switch};
use serde_json::Value;
use workflow::{BehaviorReport, BehaviorSource};
#[path = "behavior_assets.rs"]
mod assets;
#[path = "behavior_graph.rs"]
mod graph;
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
    project: String,
    base: BehaviorSource,
    draft: Draft,
    board: wiring::Board,
    undo: Vec<Draft>,
    redo: Vec<Draft>,
    edit: Option<fields::Edit>,
    assets: assets::Panel,
    report: Option<BehaviorReport>,
    conflicts: Vec<String>,
}
impl Behaviors {
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub(in crate::ui::shell) fn authored(&self) -> &Value {
        &self.base.authored
    }
    fn pending(&self, cx: &App) -> bool {
        self.edit.as_ref().is_some_and(|e| e.changed(cx)) || self.assets.pending(cx)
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
        self.report = None;
        self.conflicts.clear()
    }
    fn flush(&mut self, cx: &App, l: Locale) -> Result<(), String> {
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
            to.push(std::mem::replace(&mut self.draft, previous));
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
        self.open_asset_target(None, assets::Section::Model, cx);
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
        self.service(
            cx,
            move |a| {
                let (base, report) = workflow::asset_draft(a, &project)
                    .map_err(|e| support::invalid(message(e, l)))?;
                let bins = bins(&base.authored);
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
                    project,
                    draft: Draft::new(base.authored.clone()),
                    board: wiring::Board::new(cx),
                    base,
                    undo: vec![],
                    redo: vec![],
                    edit: None,
                    assets,
                    report: Some(report),
                    conflicts,
                });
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
            op(b, self.language)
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
    fn close_behavior(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        if self.shell.flow.changed(cx) {
            return self.discard_flow(w, cx);
        }
        if self
            .shell
            .flow
            .behavior
            .as_ref()
            .is_some_and(|b| b.assets.child)
        {
            return self.open_asset_target(None, assets::Section::Annex, cx);
        }
        self.shell.flow.behavior = None;
        self.load_flow(cx)
    }
    pub(super) fn save_behavior(&mut self, cx: &mut Context<Self>) {
        self.review_behavior(true, cx)
    }
    fn review_behavior(&mut self, save: bool, cx: &mut Context<Self>) {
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
        let panel_request = if save {
            b.assets
                .panel
                .as_ref()
                .and_then(assets::panels::Config::request)
        } else {
            None
        };
        let source = b.base.clone();
        let data = b.draft.data.clone();
        self.service(
            cx,
            move |a| {
                let concerns = bins(&data);
                let ground = data["pendingScene"]
                    .get("lot")
                    .filter(|v| v.is_object())
                    .cloned();
                let (mut next, mut report) =
                    workflow::check_behavior(a, &project, &source, data, save)
                        .map_err(|e| support::invalid(message(e, l)))?;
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
                let panel = panel_request
                    .map(|request| assets::panels::Config::commit(a, &project, request));
                Ok((project, next, report, concerns, panel))
            },
            move |s, (project, next, report, conflicts, panel), _| {
                if s.asset_project() != Some(project.as_str()) {
                    return;
                }
                let Some(b) = s.shell.flow.behavior.as_mut() else {
                    return;
                };
                if save {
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
                        if !b.draft.data["pendingScene"].is_null() {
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
                    if !b.draft.data["pendingScene"].is_null() {
                        b.assets.ground = serde_json::from_slice::<Value>(&next.revision)
                            .is_ok_and(|scene| {
                                scene["editor"]["workbench"]["lotStyle"]["authored"] == true
                            });
                        b.draft.data = next.authored.clone();
                        b.undo.clear();
                        b.redo.clear();
                    }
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
                                    error_text(error)
                                ));
                            }
                        }
                    }
                }
                b.report = Some(report);
                b.conflicts = conflicts
            },
        )
    }
}

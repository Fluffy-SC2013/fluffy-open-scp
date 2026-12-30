use super::*;
use forms::Form;
use serde_json::json;
use service::workflow::{self, Graph, Snapshot};
#[path = "flow_art.rs"]
mod art;
#[path = "behavior.rs"]
mod behavior;
#[path = "flow_board.rs"]
mod board;

#[derive(Default)]
pub(super) struct Flow {
    pub behavior: Option<behavior::Behaviors>,
    pub special: Option<special::Desk>,
    pub cities: Option<map_cities::Layout>,
    pub variant: Option<variant::Variant>,
    pub fields: resources::Fields,
    pub filters: Option<filters::Filters>,
    pub doc: Option<Snapshot>,
    pub form: Form,
    pub selected: usize,
    modified: bool,
    modified_drag: bool,
    origin: Vec2,
    zoom: f32,
    drag: Option<(Option<usize>, Vec2)>,
    source: Option<String>,
    board: board::Board,
    images: art::Artwork,
    pub(super) show_images: bool,
    history: Vec<Graph>,
    redo: Vec<Graph>,
}
fn name(kind: &str, l: Locale) -> String {
    let pair = match kind {
        "texture-input" => ("贴图输入", "Texture input"),
        "building-asset" => ("建筑资产", "Building asset"),
        "static-resource" => ("静态资源", "Static resource"),
        "output" => ("打包输出", "Package output"),
        "map-source" => ("地图来源", "Map source"),
        "map-recipe" => ("地图配方", "Map recipe"),
        "city-slots" => ("城市布局", "City layout"),
        "map-metadata" => ("地图信息", "Map metadata"),
        "coordinate-alignment" => ("坐标对齐", "Coordinate alignment"),
        "height-edit" => ("高度编辑", "Height editing"),
        "noise-height" => ("噪声地形", "Noise terrain"),
        "roads" => ("道路", "Roads"),
        "resources" => ("地图资源", "Map resources"),
        _ => return kind.to_string(),
    };
    l.t(pair.0, pair.1).into()
}
fn explain(error: String, l: Locale) -> String {
    match error.as_str(){
        "flow.invalidSlot"=>l.t("建筑材质槽只能连接贴图输入。","Building material slots require a texture input.").into(),
        "flow.invalidLink"=>l.t("此连接的方向或节点类型不正确。","Incompatible node types or connection direction.").into(),
        "flow.cycle"=>l.t("此连接会形成循环依赖。","This connection would create a dependency cycle.").into(),
        "flow.identity"=>l.t("节点标识或架构版本已改变。","Node identifiers or schema versions changed.").into(),
        "flow.stale"=>l.t("项目在外部已修改，请重新加载。当前修改尚未写入。","The project changed externally. Reload to continue. Your edits have not been written.").into(),
        "flow.invalidConfig"=>l.t("节点配置无效。","Invalid node configuration.").into(),
        "flow.schemaMissing"=>l.t("节点配置文件缺失。","Missing node configuration file.").into(),
        "flow.contentMismatch"=>l.t("文件回读与保存内容不一致。","The saved file did not match its contents on readback.").into(),
        "flow.tooLarge"=>l.t("项目清单超过 4 MB。","Project manifest exceeds 4 MB.").into(),
        _=>error,
    }
}
impl Flow {
    pub fn clear(&mut self, cx: &mut Context<Studio>) {
        self.fields.release(cx);
        if let Some(cities) = &mut self.cities {
            cities.release(cx)
        }
        if let Some(f) = &mut self.filters {
            f.release(cx)
        }
        *self = Self::default();
    }
    pub fn changed(&self, cx: &App) -> bool {
        self.behavior.as_ref().is_some_and(|v| v.changed(cx))
            || self.cities.as_ref().is_some_and(|v| v.changed(cx))
            || self.variant.as_ref().is_some_and(|v| v.changed(cx))
            || self.special.as_ref().is_some_and(|d| d.changed(cx))
            || self.filters.as_ref().is_some_and(|d| d.changed(cx))
            || self.fields.modified
            || self.modified
            || self.form.changed(cx)
            || self.images.cropping()
    }
    pub fn project(&self) -> Option<&str> {
        self.doc.as_ref().map(|s| s.graph.project.as_str())
    }
    fn reset_form(&mut self) {
        let config = self
            .doc
            .as_ref()
            .and_then(|s| {
                s.graph
                    .nodes
                    .get(self.selected)
                    .and_then(|n| s.graph.schema(&n.id))
            })
            .map(|s| s.config.clone())
            .unwrap_or_default();
        self.form = Form::new(config)
    }
    fn install(&mut self, snapshot: Snapshot) {
        let same = self.project() == Some(snapshot.graph.project.as_str());
        self.cancel_link();
        let zoom = if same { self.zoom } else { 0.8 };
        let origin = if same { self.origin } else { Vec2::ZERO };
        let selected = if same && self.selected < snapshot.graph.nodes.len() {
            self.selected
        } else {
            0
        };
        let board = if same {
            std::mem::take(&mut self.board)
        } else {
            Default::default()
        };
        *self = Self {
            board,
            doc: Some(snapshot),
            selected,
            zoom,
            origin,
            ..Default::default()
        };
        self.reset_form()
    }
    fn remember(&mut self) {
        if let Some(s) = &self.doc {
            if self.history.len() >= 40 {
                self.history.remove(0);
            }
            self.history.push(s.graph.clone());
            self.redo.clear();
        }
    }
    fn flush(&mut self, cx: &App, l: Locale) -> Result<(), String> {
        if self.images.cropping() {
            return Err(l
                .t(
                    "请先确认或取消图片裁剪。",
                    "Finish or cancel the crop first.",
                )
                .into());
        }
        self.form.flush(cx, l)?;
        if !self.form.changed(cx) {
            return Ok(());
        }
        let Some(s) = &self.doc else { return Ok(()) };
        let id = s.graph.nodes[self.selected].id.clone();
        let mut graph = s.graph.clone();
        graph
            .update_config(&id, self.form.value.clone())
            .map_err(|e| explain(e, l))?;
        self.remember();
        self.doc.as_mut().unwrap().graph = graph;
        self.modified = true;
        self.reset_form();
        Ok(())
    }
    fn history(&mut self, redo: bool) {
        let Some(state) = &mut self.doc else { return };
        let (from, to) = if redo {
            (&mut self.redo, &mut self.history)
        } else {
            (&mut self.history, &mut self.redo)
        };
        if let Some(mut graph) = from.pop() {
            std::mem::swap(&mut state.graph, &mut graph);
            to.push(graph);
            self.modified = true;
            self.cancel_link();
            self.reset_form()
        }
    }
}
impl Studio {
    pub(super) fn graph_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let f = &mut self.shell.flow;
        if self.shell.working
            || f.behavior.is_some()
            || f.cities.is_some()
            || f.show_images
            || !f.doc.as_ref().is_some_and(|d| !d.graph.nodes.is_empty())
        {
            return;
        }
        let command = e.keystroke.modifiers.control || e.keystroke.modifiers.platform;
        let key = e.keystroke.key.as_str();
        match (command, key) {
            (false, "escape") if f.source.is_some() => f.cancel_link(),
            (false, "f") if e.keystroke.modifiers.shift => f.frame_selected(),
            (false, "f") => f.fit(),
            (true, "z" | "y") => {
                let redo = key == "y" || e.keystroke.modifiers.shift;
                self.edit_flow(cx, |f| f.history(redo))
            }
            _ => return,
        }
        cx.notify();
        cx.stop_propagation()
    }
    pub(super) fn flow_guard(&mut self, cx: &mut Context<Self>) -> bool {
        if self.shell.flow.changed(cx) {
            self.navigate(Page::Workflow, cx);
            self.failed = Some(
                self.language
                    .t(
                        "请先保存工作流或放弃修改。",
                        "Save or discard the current workflow edits first.",
                    )
                    .into(),
            );
            cx.notify();
            true
        } else {
            false
        }
    }
    pub(super) fn load_flow(&mut self, cx: &mut Context<Self>) {
        if self.shell.flow.changed(cx) {
            return;
        }
        let Some(project) = self
            .shell
            .project
            .selected
            .as_ref()
            .map(|s| s.rel_path.clone())
        else {
            return;
        };
        if variant::applicable(&self.shell.project) {
            return self.load_variant(project, cx);
        }
        if self.shell.project.kind_name == "map" {
            return self.open_map_config(cx);
        }
        if self.shell.project.kind_name == "map_resources" {
            return self.load_fields(project, cx);
        }
        if self.shell.project.kind_name == "picture_filter" {
            return self.load_filters(project, 1, cx);
        }
        if let Some(kind) = special::Kind::for_type(&self.shell.project.kind_name) {
            return self.load_special(project, kind, cx);
        }
        self.load_graph(project, cx)
    }
    pub(super) fn load_graph(&mut self, project: String, cx: &mut Context<Self>) {
        if self.shell.flow.project() != Some(project.as_str()) {
            self.shell.flow.clear(cx)
        }
        self.service(
            cx,
            move |a| workflow::load(a, &project).map_err(support::invalid),
            |s, doc, _| s.shell.flow.install(doc),
        )
    }
    pub(super) fn discard_flow(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        if !self.shell.flow.changed(cx) {
            return self.load_flow(cx);
        }
        let answer = w.prompt(
            PromptLevel::Warning,
            l.t(
                "放弃工作流修改并重新加载？",
                "Discard workflow changes and reload?",
            ),
            None,
            &[l.t("取消", "Cancel"), l.t("放弃修改", "Discard")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, |s, cx| {
                    s.shell.flow.clear(cx);
                    s.load_flow(cx)
                });
            }
        })
        .detach()
    }
    pub(super) fn initialize_flow(&mut self, mode: &str, cx: &mut Context<Self>) {
        let Some(doc) = &self.shell.flow.doc else {
            return;
        };
        if !doc.graph.nodes.is_empty() {
            return;
        }
        let project = doc.graph.project.clone();
        let manifest = &doc.metadata;
        let payload = json!({"author":manifest["author"],"description":manifest["description"],"mod_type":manifest["mod_type"],"workflow":mode});
        self.service(
            cx,
            move |app| {
                app.block_on(code_flow(
                    &app.state,
                    FlowRequest {
                        project: project.clone(),
                        action: "initialize".into(),
                        payload,
                    },
                ))?;
                workflow::load(app, &project).map_err(support::invalid)
            },
            |s, snapshot, _| s.shell.flow.install(snapshot),
        )
    }
    pub(super) fn save_flow(&mut self, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        if self.shell.flow.behavior.is_some() {
            return self.save_behavior(cx);
        }
        if self.shell.flow.cities.is_some() {
            return self.save_cities(cx);
        }
        if self.shell.flow.variant.is_some() {
            return self.save_variant(cx);
        }
        if self.shell.project.kind_name == "map_resources" {
            return self.save_fields(cx);
        }
        if self.shell.flow.filters.is_some() {
            return self.save_filters(cx);
        }
        if self.shell.flow.special.is_some() {
            return self.save_special(cx);
        }
        if let Err(error) = self.shell.flow.flush(cx, self.language) {
            self.failed = Some(error);
            cx.notify();
            return;
        }
        let Some(doc) = &self.shell.flow.doc else {
            return;
        };
        let graph = doc.graph.clone();
        let l = self.language;
        self.service(
            cx,
            move |app| workflow::save(app, graph).map_err(|e| support::invalid(explain(e, l))),
            |s, next, _| {
                s.shell.flow.install(next);
                s.saved = true
            },
        )
    }
    fn edit_flow(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Flow)) {
        if self.shell.working {
            return;
        }
        self.failed = None;
        self.saved = false;
        if let Err(e) = self.shell.flow.flush(cx, self.language) {
            self.failed = Some(e)
        } else {
            f(&mut self.shell.flow)
        }
        cx.notify()
    }
    pub(super) fn choose_flow_node(&mut self, i: usize, cx: &mut Context<Self>) {
        self.edit_flow(cx, |flow| {
            if let Some(s) = &flow.doc
                && i < s.graph.nodes.len()
            {
                flow.selected = i;
                flow.reset_form()
            }
        })
    }
    pub(super) fn flow_link(
        &mut self,
        from: &str,
        to: &str,
        slot: Option<u8>,
        connect: bool,
        cx: &mut Context<Self>,
    ) {
        let mut error = None;
        self.edit_flow(cx, |flow| {
            let Some(s) = &flow.doc else { return };
            let mut graph = s.graph.clone();
            match graph.connect(from, to, slot, connect) {
                Err(e) => error = Some(e),
                Ok(()) => {
                    if graph.dependencies == s.graph.dependencies
                        && graph.schema(to).map(|s| &s.config)
                            == s.graph.schema(to).map(|s| &s.config)
                    {
                        flow.cancel_link();
                        return;
                    }
                    flow.remember();
                    flow.doc.as_mut().unwrap().graph = graph;
                    flow.modified = true;
                    flow.reset_form();
                    flow.cancel_link();
                }
            }
        });
        if let Some(e) = error {
            self.failed = Some(explain(e, self.language));
            cx.notify()
        }
    }
    fn import_node_asset(&mut self, cx: &mut Context<Self>) {
        let l = self.language;
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(l.t("导入资源", "Import asset").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = dialog.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |s, cx| {
                    if let Err(e) = s.shell.flow.flush(cx, l) {
                        s.failed = Some(e);
                        cx.notify();
                        return;
                    }
                    let Some(project) = s.shell.flow.project().map(str::to_owned) else {
                        return;
                    };
                    s.service(
                        cx,
                        move |a| {
                            a.block_on(code_flow(
                                &a.state,
                                FlowRequest {
                                    project,
                                    action: "import-asset".into(),
                                    payload: json!({"path":path.display().to_string()}),
                                },
                            ))
                        },
                        |s, result, _| {
                            let f = &mut s.shell.flow.form;
                            if let Some(asset) = result["asset"].as_str() {
                                f.replace("/asset", json!(asset))
                            }
                        },
                    )
                });
            }
        })
        .detach()
    }
    pub(super) fn flow_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let flow = &self.shell.flow;
        let Some(project) = &self.shell.project.selected else {
            return panel(p).child(ctl(
                "projects",
                Page::Projects.title(l),
                true,
                cx,
                |s, w, cx| s.go(Page::Projects, w, cx),
            ));
        };
        let mut top = row()
            .flex_none()
            .flex_wrap()
            .child(heading(project.name.clone()).truncate().max_w(px(220.)))
            .child(ctl("files", Page::Files.title(l), false, cx, |s, w, cx| {
                s.go(Page::Files, w, cx)
            }))
            .child(ctl("actions", "Actions", false, cx, |s, w, cx| {
                s.go(Page::Actions, w, cx)
            }));
        if flow.behavior.is_some() {
            return self.behavior_view(top, p, cx);
        }
        if flow.cities.is_some() {
            return self.cities_view(p, cx, top);
        }
        if flow.variant.is_some() {
            return self.variant_view(p, cx, top);
        }
        if self.shell.project.kind_name == "map_resources" {
            return self.fields_view(p, cx, top);
        }
        if flow.filters.is_some() {
            return self.filter_view(p, cx, top);
        }
        if flow.special.is_some() {
            return self.special_view(p, cx, top);
        }
        let Some(state) = &flow.doc else {
            return panel(p).child(top);
        };
        let g = &state.graph;
        let kind = state.metadata["mod_type"].as_str().unwrap_or_default();
        if kind == "assets" {
            top = top.child(ctl(
                "asset-behavior",
                l.t("建筑与资产工作台", "Building & assets"),
                false,
                cx,
                |s, _, cx| s.open_behavior(cx),
            ).debug_selector(|| "asset-behavior".into()))
        }
        if g.nodes.is_empty() {
            let mut card = panel(p).child(heading(l.t("初始化工作流", "Initialize workflow")));
            for (mode, title) in [
                ("original", l.t("使用原版地图", "Original map")),
                ("whole-region", l.t("整个区域", "Whole region")),
                ("half-coast", l.t("半海湾", "Half Coast")),
                ("assets", l.t("资源工作流", "Asset workflow")),
            ] {
                if (kind == "map" && mode != "assets")
                    || (mode == "assets" && matches!(kind, "assets" | "code" | "gameplay"))
                {
                    card = card.child(ctl(
                        SharedString::from(format!("initialize-{mode}")),
                        title,
                        false,
                        cx,
                        move |s, _, cx| s.initialize_flow(mode, cx),
                    ))
                }
            }
            return stack().gap_3().child(top).child(card);
        }
        top = top
            .child(ctl(
                "reset-flow",
                l.t("重新加载", "Reload"),
                false,
                cx,
                |s, w, cx| s.discard_flow(w, cx),
            ))
            .when(
                !flow.show_images && (!flow.history.is_empty() || flow.form.changed(cx)),
                |d| {
                    d.child(ctl("undo", l.t("撤销", "Undo"), false, cx, |s, _, cx| {
                        s.edit_flow(cx, |f| f.history(false))
                    }))
                },
            )
            .when(!flow.show_images && !flow.redo.is_empty(), |d| {
                d.child(ctl("redo", l.t("重做", "Redo"), false, cx, |s, _, cx| {
                    s.edit_flow(cx, |f| f.history(true))
                }))
            })
            .when(
                kind == "map" && g.nodes.iter().any(|n| n.kind == "map-recipe"),
                |d| {
                    d.child(ctl(
                        "map-cities",
                        l.t("城市布局", "City layout"),
                        false,
                        cx,
                        |s, _, cx| s.open_cities(cx),
                    ))
                    .child(ctl(
                        "art",
                        l.t("地图图片", "Map images"),
                        flow.show_images,
                        cx,
                        |s, _, cx| s.show_artwork(cx),
                    ))
                },
            )
            .when(flow.changed(cx), |d| {
                d.child(ctl(
                    "save",
                    l.t("保存工作流", "Save workflow"),
                    true,
                    cx,
                    |s, _, cx| s.save_flow(cx),
                ))
            });
        if flow.show_images {
            return stack()
                .flex_1()
                .gap_2()
                .child(top)
                .child(self.artwork_view(p, cx));
        }
        let mut side = panel(p).p_3().gap_2().w(px(300.)).flex_none().min_h_0();
        let target = &g.nodes[flow.selected];
        let id = target.id.clone();
        side = side
            .child(heading(name(&target.kind, l)))
            .child(muted(p, target.id.clone()));
        if let Some(form) = g.schema(&id) {
            if form.config.get("asset").is_some() {
                side = side.child(ctl(
                    "asset",
                    l.t("导入资源", "Import asset"),
                    false,
                    cx,
                    |s, _, cx| s.import_node_asset(cx),
                ))
            }
            side = side
                .child(self.flow_inputs(p, cx, &id))
                .child(
                    flow.form
                        .show(p, cx, |s| &mut s.shell.flow.form, self.shell.working),
                )
        } else {
            side = side.child(muted(
                p,
                l.t("未找到节点配置", "Missing node configuration"),
            ))
        }
        let mut bottom = stack()
            .id("diagnostics")
            .flex_none()
            .max_h(px(112.))
            .overflow_y_scroll()
            .gap_1();
        if flow.changed(cx) {
            bottom = bottom.child(muted(
                p,
                l.t(
                    "有未保存的修改，下方为上次保存的诊断。",
                    "Unsaved edits. Diagnostics refer to the saved revision.",
                ),
            ))
        }
        for (i, d) in state.diagnostics.iter().enumerate() {
            let n = g.nodes.iter().position(|v| Some(&v.id) == d.node.as_ref());
            bottom = bottom.child(
                item(("issue", i), false, cx, move |s, _, cx| {
                    if let Some(i) = n {
                        s.choose_flow_node(i, cx);
                        if s.failed.is_none() {
                            s.shell.flow.frame_selected()
                        }
                    }
                })
                .child(div().text_color(rgb(p.danger)).child(d.code.clone()))
                .child(div().truncate().child(d.detail.clone())),
            )
        }
        if state.ready {
            bottom = bottom.child(muted(
                p,
                l.t("已保存的工作流通过检查", "Saved workflow passed validation"),
            ))
        }
        stack()
            .gap_2()
            .flex_1()
            .child(top)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_1()
                    .min_h_0()
                    .child(self.flow_board(p, cx))
                    .child(side),
            )
            .child(bottom)
    }
}

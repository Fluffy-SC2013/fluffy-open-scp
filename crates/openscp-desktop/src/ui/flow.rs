use super::*;
use serde_json::json;
use service::workflow::{self, Snapshot};
#[path = "flow_art.rs"]
mod art;
#[path = "behavior.rs"]
pub(super) mod behavior;

#[derive(Default)]
pub(super) struct Flow {
    pub behavior: Option<behavior::Behaviors>,
    pub special: Option<special::Desk>,
    pub cities: Option<map_cities::Layout>,
    pub variant: Option<variant::Variant>,
    pub fields: resources::Fields,
    pub filters: Option<filters::Filters>,
    pub doc: Option<Snapshot>,
    images: art::Artwork,
    pub(super) show_images: bool,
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
            || self.images.cropping()
    }
    pub fn project(&self) -> Option<&str> {
        self.doc.as_ref().map(|s| s.graph.project.as_str())
    }
    fn install(&mut self, snapshot: Snapshot) {
        *self = Self {
            doc: Some(snapshot),
            ..Default::default()
        }
    }
}
impl Studio {
    pub(super) fn flow_guard(&mut self, cx: &mut Context<Self>) -> bool {
        if self.shell.flow.changed(cx) {
            self.navigate(Page::Develop, cx);
            self.toast(
                toast::Notice::Warning(
                    "请先保存或放弃当前编辑。",
                    "Save or discard the current edits first.",
                ),
                cx,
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
        self.load_asset_snapshot(project, cx)
    }
    pub(super) fn load_asset_snapshot(&mut self, project: String, cx: &mut Context<Self>) {
        if self.shell.flow.project() != Some(project.as_str()) {
            self.shell.flow.clear(cx)
        }
        self.read_service(
            cx,
            move |a| workflow::load(a, &project).map_err(support::invalid),
            |s, doc, cx| {
                s.shell.flow.install(doc);
                if s.shell.project.kind_name == "assets" {
                    s.open_behavior(cx);
                }
            },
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
            l.t("放弃当前修改并重新加载？", "Discard changes and reload?"),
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
    }
    pub(super) fn flow_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let flow = &self.shell.flow;
        let Some(_) = &self.shell.project.selected else {
            return panel(p).child(ctl(
                "projects",
                Page::Projects.title(l),
                true,
                cx,
                |s, w, cx| s.go(Page::Projects, w, cx),
            ));
        };
        let top = row().flex_none().flex_wrap();
        if flow.behavior.is_some() {
            return self.behavior_view(top, p, cx);
        }
        if flow.cities.is_some() {
            return self.cities_view(p, cx, top);
        }
        if self.shell.project.kind_name == "map" {
            return self.pending_terrain_view(p, cx);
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
        let waiting = self.shell.working || self.loading;
        stack()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_3()
            .when(waiting, |d| {
                d.child(muted(p, l.t("正在加载编辑器…", "Loading editor…")))
            })
            .when(!waiting, |d| {
                d.child(muted(
                    p,
                    self.failed.as_deref().map(|e|crate::ui::feedback::message(e,l)).unwrap_or_else(|| {
                        l.t("无法加载编辑器", "Could not load the editor")
                            .to_string()
                    }),
                ))
                .child(ctl(
                    "retry-editor",
                    l.t("重试", "Retry"),
                    false,
                    cx,
                    |s, _, cx| s.load_flow(cx),
                ))
            })
    }
}

use super::*;
#[cfg(all(feature = "shell-smoke", debug_assertions))]
#[path = "smoke.rs"]
mod smoke;
use gpui_component::{
    Icon, IconName, Theme, ThemeMode,
    input::{Input, InputState},
};
use openscp_app::{
    self as service, Application as Services, activity::CommandError, annotations::*,
    build_queue::*, mod_project::*, package_browser::*, package_service as package, settings::*,
    workspace::*,
};
use std::{sync::Arc, time::Duration};
#[path = "analysis.rs"]
mod analysis;
#[path = "camera.rs"]
mod camera;
#[path = "dashboard.rs"]
mod dashboard;
#[path = "filters.rs"]
mod filters;
#[path = "flow.rs"]
mod flow;
#[path = "forms.rs"]
mod forms;
#[path = "library.rs"]
mod library;
#[path = "map_cities.rs"]
mod map_cities;
#[path = "navigation.rs"]
mod navigation;
#[path = "numeric_labels.rs"]
mod numeric_labels;
#[path = "packages.rs"]
mod packages;
#[path = "resources.rs"]
mod resources;
#[path = "special.rs"]
mod special;
#[path = "studio_tools.rs"]
mod studio_tools;
#[path = "support.rs"]
mod support;
#[path = "variant.rs"]
mod variant;
#[path = "workbench.rs"]
mod workbench;
use library::{Buffer, Desk};
use packages::Browser;
use workbench::Project;

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub(super) language: Locale,
    dark: bool,
    pub(super) bg: u32,
    pub(super) surface: u32,
    pub(super) side: u32,
    pub(super) hover: u32,
    pub(super) active: u32,
    pub(super) ink: u32,
    pub(super) muted: u32,
    pub(super) line: u32,
    pub(super) brand: u32,
    pub(super) primary: u32,
    pub(super) danger: u32,
}
impl Global for Palette {}
impl Palette {
    // src/styles/tokens.css, including the desktop surface and control colors
    fn new(language: Locale, dark: bool) -> Self {
        if dark {
            Self {
                language,
                dark,
                bg: 0x0c152a,
                surface: 0x131e36,
                side: 0x101a30,
                hover: 0x1d2b40,
                active: 0x102e59,
                ink: 0xedf3f7,
                muted: 0x9caabc,
                line: 0x223349,
                brand: 0x6cabff,
                primary: 0x0878fe,
                danger: 0xff968d,
            }
        } else {
            Self {
                language,
                dark,
                bg: 0xedf2f8,
                surface: 0xffffff,
                side: 0xfbfcfe,
                hover: 0xe6edf5,
                active: 0xe6f1ff,
                ink: 0x0e1728,
                muted: 0x384d66,
                line: 0xcbd5df,
                brand: 0x0878fe,
                primary: 0x065ed7,
                danger: 0xb42318,
            }
        }
    }
}
fn needs_model_pipelines(path: &std::path::Path) -> bool {
    path.file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("asset.lot.json"))
        || path.extension().is_some_and(|ext| {
            ext.eq_ignore_ascii_case("rw4") || ext.eq_ignore_ascii_case("package")
        })
}

#[cfg(test)]
mod launch_tests {
    use super::needs_model_pipelines;
    #[test]
    fn direct_launch_compiles_only_relevant_pipelines() {
        use std::path::Path;
        for path in [
            "package.json",
            "height.PNG",
            "D:/maps/whole region",
            "raster.dds",
        ] {
            assert!(!needs_model_pipelines(Path::new(path)));
        }
        for path in [
            "D:/maps/Asset.Lot.JSON",
            "model.RW4",
            "SimCity_Graphics.package",
        ] {
            assert!(needs_model_pipelines(Path::new(path)));
        }
    }
}
fn preferences() -> Option<PathBuf> {
    Some(service::Paths::system().ok()?.local.join("native-ui.json"))
}
pub fn init(cx: &mut App) {
    let saved = preferences()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|v| serde_json::from_slice::<serde_json::Value>(&v).ok())
        .unwrap_or_default();
    let en = std::env::var("OPENSCP_LANG")
        .ok()
        .map(|s| s == "en-US")
        .unwrap_or(saved["language"] == "en-US");
    gpui_component::set_locale(if en { "en" } else { "zh-CN" });
    let dark = saved["theme"] != "light";
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    cx.set_global(Palette::new(Locale(en), dark));
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Page {
    Overview,
    Overrides,
    Maps,
    Raster,
    Runtime,
    Rendering,
    Engine,
    Search,
    Docs,
    Notes,
    Packages,
    Projects,
    Workflow,
    Files,
    Actions,
    Editor,
    Camera,
    Knowledge,
    Distribution,
    Feedback,
    Activity,
    Settings,
}
impl Page {
    fn title(self, l: Locale) -> &'static str {
        match self {
            Self::Search => l.t("搜索", "Search"),
            Self::Maps => l.t("地图面板", "Map panel"),
            Self::Raster => l.t("Raster 绘制", "Raster painting"),
            Self::Overrides => l.t("复写检测", "Override detection"),
            Self::Runtime => "devtool",
            Self::Rendering => l.t("渲染管线简介", "Rendering pipeline"),
            Self::Engine => l.t("GlassBox 引擎简介", "GlassBox engine"),
            Self::Camera => l.t("城市相机", "City camera"),
            Self::Knowledge => l.t("常见文件类型", "Common file types"),
            Self::Feedback => l.t("反馈与建议", "Feedback"),
            Self::Distribution => l.t("模组库", "Mod library"),
            Self::Overview => l.t("概览", "Overview"),
            Self::Docs => l.t("文档工作区", "Document workspace"),
            Self::Notes => l.t("笔记工作区", "Notes workspace"),
            Self::Projects => l.t("开发工作台", "Development studio"),
            Self::Workflow => l.t("项目工作流", "Project workflow"),
            Self::Files => l.t("项目文件", "Project files"),
            Self::Actions => "Actions",
            Self::Editor => l.t("场景与地图", "Scene & map"),
            Self::Packages => l.t("源文件解析", "Package explorer"),
            Self::Activity => l.t("活动记录", "Activity"),
            Self::Settings => l.t("设置", "Settings"),
        }
    }
}
pub(super) struct Shell {
    page: Page,
    dashboard: dashboard::Dashboard,
    navigation: navigation::Navigation,
    analysis: analysis::Analysis,
    tools: studio_tools::Tools,
    tabs: Vec<Page>,
    tab_scroll: ScrollHandle,
    compact: bool,
    pub(super) services: Option<Arc<Services>>,
    pub(super) working: bool,
    support: support::Support,
    camera: camera::CameraDesk,
    desk: Desk,
    buffer: Option<Buffer>,
    flow: flow::Flow,
    project: Project,
    browser: Browser,
    group_input: Entity<InputState>,
    name: Entity<InputState>,
    target: Entity<InputState>,
    author: Entity<InputState>,
    description: Entity<InputState>,
}
fn field(
    w: &mut Window,
    cx: &mut Context<Studio>,
    value: impl Into<SharedString>,
) -> Entity<InputState> {
    cx.new(|cx| InputState::new(w, cx).default_value(value))
}
fn val(field: &Entity<InputState>, cx: &App) -> String {
    field.read(cx).value().to_string()
}
impl Shell {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        Self {
            page: Page::Overview,
            dashboard: Default::default(),
            navigation: navigation::Navigation::new(w, cx),
            analysis: analysis::Analysis::new(w, cx),
            tools: studio_tools::Tools::new(w, cx),
            tab_scroll: ScrollHandle::new(),
            tabs: vec![Page::Overview],
            compact: false,
            services: None,
            working: false,
            support: support::Support::new(w, cx),
            camera: camera::CameraDesk::default(),
            desk: Desk::default(),
            flow: Default::default(),
            project: Project::default(),
            browser: Browser::new(w, cx),
            buffer: None,
            group_input: field(w, cx, ""),
            name: field(w, cx, ""),
            target: field(w, cx, ""),
            author: field(w, cx, ""),
            description: field(w, cx, ""),
        }
    }
    pub(super) fn text_changed(&self, cx: &App) -> bool {
        self.buffer.as_ref().is_some_and(|b| b.changed(cx))
    }
}
fn stack() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}
fn panel(p: Palette) -> Div {
    stack()
        .bg(rgb(p.surface))
        .border_1()
        .border_color(rgb(p.line))
        .rounded(px(6.))
        .p_4()
        .gap_3()
}
fn heading(label: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(14.))
        .child(label.into())
}
fn muted(p: Palette, label: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(p.muted))
        .child(label.into())
}
fn ctl(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    cx: &Context<Studio>,
    act: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    let p = *cx.global::<Palette>();
    row()
        .id(id)
        .h(px(28.))
        .px_2()
        .justify_center()
        .flex_none()
        .cursor_pointer()
        .rounded(px(4.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(if primary { 0xffffff } else { p.ink }))
        .bg(rgb(if primary { p.primary } else { p.surface }))
        .border_1()
        .border_color(rgb(if primary { p.primary } else { p.line }))
        .hover(move |d| d.bg(rgb(if primary { p.brand } else { p.hover })))
        .child(label.into())
        .on_click(cx.listener(move |s, _, w, cx| act(s, w, cx)))
}
fn item(
    id: impl Into<ElementId>,
    active: bool,
    cx: &Context<Studio>,
    act: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    let p = *cx.global::<Palette>();
    row()
        .id(id)
        .w_full()
        .h(px(32.))
        .flex_none()
        .px_2()
        .rounded(px(4.))
        .cursor_pointer()
        .overflow_hidden()
        .when(active, |d| {
            d.bg(rgb(p.active))
                .text_color(rgb(p.brand))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .hover(move |d| d.bg(rgb(if active { p.active } else { p.hover })))
        .on_click(cx.listener(move |s, _, w, cx| act(s, w, cx)))
}
fn scroll(id: &'static str) -> Stateful<Div> {
    stack().id(id).flex_1().overflow_y_scroll().gap_1()
}
fn error_text(e: CommandError) -> String {
    format!("{} · {}", e.code, e.message)
}
impl Studio {
    fn preferences(&self, cx: &App) {
        if self.smoke {
            return;
        }
        let Some(file) = preferences() else { return };
        let p = cx.global::<Palette>();
        let json = serde_json::json!({"theme":if p.dark {"dark"}else{"light"},"language":self.language.t("zh-CN","en-US")});
        cx.background_executor()
            .spawn(async move {
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if let Err(e) = std::fs::write(file, json.to_string()) {
                    eprintln!("{e}")
                }
            })
            .detach();
    }
    pub(super) fn change_language(&mut self, cx: &mut Context<Self>) {
        self.language.0 = !self.language.0;
        cx.global_mut::<Palette>().language = self.language;
        gpui_component::set_locale(self.language.t("zh-CN", "en"));
        self.preferences(cx);
        cx.notify()
    }
    fn theme(&self, dark: bool, w: &mut Window, cx: &mut Context<Self>) {
        Theme::change(
            if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(w),
            cx,
        );
        cx.set_global(Palette::new(self.language, dark));
        self.preferences(cx);
        cx.notify()
    }
    pub(crate) fn open_initial(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        // A direct terrain/image launch only needs the single-sample canvas.
        // Do not block its first present on building and facade shader creation.
        self.prepare_graphics(needs_model_pipelines(&path), cx);
        self.navigate(Page::Editor, cx);
        self.load(path, Open::Auto, cx);
    }
    pub(crate) fn start(&mut self, cx: &mut Context<Self>) {
        self.start_services(None, || Services::system().map(Arc::new), cx);
    }
    pub(super) fn start_services(
        &mut self,
        scene: Option<PathBuf>,
        connect: impl FnOnce() -> Result<Arc<Services>, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.shell.working {
            return;
        }
        self.shell.working = true;
        self.failed = None;
        let task = cx.background_executor().spawn(async move { connect() });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| {
                s.shell.working = false;
                match r {
                    Ok(app) => {
                        s.shell.services = Some(app);
                        if let Some(path) = scene {
                            s.load(path, Open::Auto, cx);
                        } else {
                            s.refresh(cx)
                        }
                    }
                    Err(e) => s.failed = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    // A single in-flight operation serializes mutations and prevents an old
    // response replacing a newer draft. Rendering and scrolling stay on GPUI.
    fn service<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        op: impl FnOnce(&Services) -> Result<T, CommandError> + Send + 'static,
        apply: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        if self.shell.working {
            return;
        }
        let Some(app) = self.shell.services.clone() else {
            return self.start(cx);
        };
        self.shell.working = true;
        self.failed = None;
        self.saved = false;
        let task = cx.background_executor().spawn(async move { op(&app) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.shell.working = false;
                match result {
                    Ok(value) => apply(s, value, cx),
                    Err(e) => s.failed = Some(error_text(e)),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        if matches!(
            page,
            Page::Packages | Page::Maps | Page::Raster | Page::Editor
        ) {
            self.prepare_graphics(matches!(page, Page::Editor | Page::Packages), cx);
        }
        if page != Page::Editor {
            if self.drag.take().is_some()
                && let Some(ed) = self.editor.as_mut()
            {
                ed.finish()
            }
            if let Some(view) = &mut self.viewport {
                view.hide()
            }
        }
        if !self.shell.tabs.contains(&page) {
            self.shell.tabs.push(page)
        }
        self.shell.page = page;
        match page {
            Page::Knowledge => self.shell.support.topic = 0,
            Page::Rendering => self.shell.support.topic = 1,
            Page::Engine => self.shell.support.topic = 2,
            _ => {}
        }
        if let Some(index) = self.shell.tabs.iter().position(|p| *p == page) {
            self.shell.tab_scroll.scroll_to_item(index)
        }
        cx.notify()
    }
    fn go(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working || self.busy {
            return;
        }
        self.focus.focus(w);
        self.failed = None;
        self.saved = false;
        self.navigate(page, cx);
        self.refresh(cx)
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.shell.page == Page::Editor {
            return;
        }
        if self.shell.services.is_none() {
            return self.start(cx);
        }
        match self.shell.page {
            Page::Feedback => self.feedback_status(cx),
            Page::Distribution => self.inventory(cx),
            Page::Overview => self.load_dashboard(cx),
            Page::Maps | Page::Raster => self.list_sources(cx),
            Page::Overrides => self.load_roots(cx),
            Page::Camera | Page::Knowledge | Page::Rendering | Page::Engine | Page::Search => {}
            Page::Workflow => self.load_flow(cx),
            Page::Files => self.fetch_files(cx),
            Page::Actions => self.fetch_jobs(cx),
            Page::Packages => self.scan_packages(cx),
            _ => self.read_desk(cx),
        }
    }
    fn content(&self, p: Palette, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let page = self.shell.page;
        if page == Page::Editor {
            return self.editor_view(cx);
        }
        let l = self.language;
        let body = match page {
            Page::Feedback => self.feedback_view(p, cx),
            Page::Distribution => self.distribution_view(p, cx),
            Page::Knowledge | Page::Rendering | Page::Engine => self.knowledge_view(p, w, cx),
            Page::Search => self.search_view(p, cx),
            Page::Overrides => self.override_view(p, cx),
            Page::Runtime => self.logs_view(p, cx),
            Page::Maps | Page::Raster => self.source_view(p, cx),
            Page::Camera => self.camera_view(p, cx),
            Page::Overview => self.overview(p, w, cx),
            Page::Settings => self.settings_view(p, cx),
            Page::Docs | Page::Notes | Page::Files => self.library_view(p, w, cx),
            Page::Projects => self.projects_view(p, cx),
            Page::Workflow => {
                self.flow_view(p, cx)
                    .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                        if (e.keystroke.modifiers.control || e.keystroke.modifiers.platform)
                            && e.keystroke.key == "s"
                            && s.shell.flow.changed(cx)
                        {
                            s.save_flow(cx);
                            cx.stop_propagation()
                        }
                    }))
            }
            Page::Actions => self.actions_view(p, cx),
            Page::Packages => self.packages_view(p, cx),
            Page::Activity => self.activity_view(p, cx),
            Page::Editor => unreachable!(),
        };
        stack()
            .flex_1()
            .gap_3()
            .p_3()
            .child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(18.))
                            .child(page.title(l)),
                    )
                    .when(page == Page::Overview, |d| {
                        d.child(
                            row()
                                .child(
                                    ctl(
                                        "open-docs",
                                        l.t("打开文档", "Open documents"),
                                        false,
                                        cx,
                                        |s, w, cx| s.go(Page::Docs, w, cx),
                                    )
                                    .child(Icon::new(IconName::BookOpen).size(px(15.)))
                                    .flex_row_reverse(),
                                )
                                .child(
                                    ctl(
                                        "open-dbpf",
                                        l.t("打开 package", "Open package"),
                                        true,
                                        cx,
                                        |s, _, cx| s.pick_package(cx),
                                    )
                                    .child(Icon::new(IconName::Inbox).size(px(15.)))
                                    .flex_row_reverse(),
                                ),
                        )
                    })
                    .when(
                        !matches!(
                            page,
                            Page::Overview
                                | Page::Camera
                                | Page::Workflow
                                | Page::Knowledge
                                | Page::Rendering
                                | Page::Engine
                                | Page::Search
                        ),
                        |d| {
                            d.child(ctl(
                                "refresh",
                                l.t("刷新", "Refresh"),
                                false,
                                cx,
                                |s, _, cx| s.refresh(cx),
                            ))
                        },
                    )
                    .pb_2()
                    .border_b_1()
                    .border_color(rgb(p.line)),
            )
            .child(body)
            .when(self.failed.is_some(), |d| {
                d.child(
                    div()
                        .id("error")
                        .max_h(px(120.))
                        .overflow_y_scroll()
                        .text_color(rgb(p.danger))
                        .child(format!(
                            "{} · {}",
                            l.t("操作失败", "Operation failed"),
                            self.failed.as_deref().unwrap_or_default()
                        )),
                )
            })
            .when(self.saved, |d| d.child(muted(p, l.t("已保存", "Saved"))))
    }
}
impl Render for Studio {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.mount_buffer(w, cx);
        self.mount_camera(w, cx);
        self.mount_variant(w, cx);
        let p = *cx.global::<Palette>();
        let l = self.language;
        let tabs = self.tabs_view(p, cx);
        let top = row()
            .h(px(34.))
            .pr_2()
            .flex_none()
            .bg(rgb(p.surface))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(tabs)
            .when(self.shell.working || self.busy, |d| {
                d.child(muted(p, l.t("正在处理…", "Working…")))
            })
            .child(self.tab_actions(p, cx));
        stack()
            .size_full()
            .track_focus(&self.focus)
            .font_family("Segoe UI")
            .text_size(px(13.))
            .bg(rgb(p.bg))
            .text_color(rgb(p.ink))
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                let command = e.keystroke.modifiers.control || e.keystroke.modifiers.platform;
                if command && e.keystroke.key == "tab" {
                    cx.stop_propagation();
                    s.cycle_tabs(e.keystroke.modifiers.shift, w, cx)
                } else if command && e.keystroke.key == "w" {
                    cx.stop_propagation();
                    s.close_tab(s.shell.page, w, cx);
                } else if command && e.keystroke.key == "k" {
                    cx.stop_propagation();
                    s.show_search(w, cx)
                } else if s.shell.page == Page::Search && e.keystroke.key == "escape" {
                    s.go(s.shell.navigation.back, w, cx)
                } else if s.shell.page == Page::Editor
                    && (s.focus.is_focused(w) || s.coordinate.is_some())
                {
                    s.editor_key(e, w, cx)
                } else if s.shell.page == Page::Workflow && s.focus.is_focused(w) {
                    s.graph_key(e, cx)
                }
            }))
            .child(self.title_bar(p, w, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(
                        !(self.shell.page == Page::Editor
                            && self.focus_view
                            && self.editor.is_some()),
                        |d| d.child(self.sidebar(p, cx)),
                    )
                    .child(
                        stack()
                            .flex_1()
                            .h_full()
                            .child(top)
                            .child(self.content(p, w, cx)),
                    ),
            )
    }
}

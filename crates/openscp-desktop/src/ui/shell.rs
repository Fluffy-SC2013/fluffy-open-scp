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
#[path = "camera.rs"]
mod camera;
#[path = "library.rs"]
mod library;
#[path = "packages.rs"]
mod packages;
#[path = "support.rs"]
mod support;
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
    line: u32,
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
                active: 0x18365d,
                ink: 0xedf3f7,
                muted: 0x9caabc,
                line: 0x223349,
                brand: 0x6cabff,
                primary: 0x065ed7,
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
    let dark = saved["theme"] == "dark";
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
    Docs,
    Notes,
    Packages,
    Projects,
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
            Self::Camera => l.t("城市相机", "City camera"),
            Self::Knowledge => l.t("知识库", "Knowledge"),
            Self::Feedback => l.t("反馈", "Feedback"),
            Self::Distribution => l.t("模组库", "Mod library"),
            Self::Overview => l.t("概览", "Overview"),
            Self::Docs => l.t("文档", "Documents"),
            Self::Notes => l.t("资源笔记", "Resource notes"),
            Self::Projects => l.t("模组工作室", "Mod studio"),
            Self::Files => l.t("项目文件", "Project files"),
            Self::Actions => "Actions",
            Self::Editor => l.t("场景与地图", "Scene & map"),
            Self::Packages => l.t("资源包", "Packages"),
            Self::Activity => l.t("活动记录", "Activity"),
            Self::Settings => l.t("设置", "Settings"),
        }
    }
}
pub(super) struct Shell {
    page: Page,
    tabs: Vec<Page>,
    tab_scroll: ScrollHandle,
    compact: bool,
    services: Option<Arc<Services>>,
    pub(super) working: bool,
    support: support::Support,
    camera: camera::CameraDesk,
    desk: Desk,
    buffer: Option<Buffer>,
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
            tab_scroll: ScrollHandle::new(),
            tabs: vec![Page::Overview],
            compact: false,
            services: None,
            working: false,
            support: support::Support::new(w, cx),
            camera: camera::CameraDesk::default(),
            desk: Desk::default(),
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
        self.navigate(Page::Editor, cx);
        self.load(path, Open::Auto, cx);
    }
    pub(crate) fn start(&mut self, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        self.shell.working = true;
        self.failed = None;
        let task = cx
            .background_executor()
            .spawn(async move { Services::system().map(Arc::new) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| {
                s.shell.working = false;
                match r {
                    Ok(app) => {
                        s.shell.services = Some(app);
                        s.refresh(cx)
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
            Page::Camera | Page::Knowledge => {}
            Page::Files => self.fetch_files(cx),
            Page::Actions => self.fetch_jobs(cx),
            Page::Packages => self.scan_packages(cx),
            _ => self.read_desk(cx),
        }
    }
    fn sidebar(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let mut nav = stack()
            .w(px(if self.shell.compact { 52. } else { 244. }))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.side))
            .p_2()
            .gap_1();
        let mut brand = row().h(px(42.)).px_1();
        brand = brand.child(ctl(
            "sidebar",
            if self.shell.compact { "›" } else { "‹" },
            false,
            cx,
            |s, _, cx| {
                s.shell.compact = !s.shell.compact;
                cx.notify()
            },
        ));
        if !self.shell.compact {
            brand = brand.child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .child("OpenSCP"),
            )
        }
        nav = nav.child(brand);
        let mut links = scroll("navigation");
        for (group, pages) in [
            (
                l.t("工作区", "Workspace"),
                vec![
                    (Page::Overview, IconName::LayoutDashboard),
                    (Page::Docs, IconName::File),
                    (Page::Notes, IconName::GalleryVerticalEnd),
                    (Page::Packages, IconName::Inbox),
                    (Page::Distribution, IconName::Folder),
                ],
            ),
            (
                l.t("开发", "Development"),
                vec![
                    (Page::Projects, IconName::Building2),
                    (Page::Files, IconName::FolderOpen),
                    (Page::Actions, IconName::SquareTerminal),
                    (Page::Editor, IconName::Map),
                    (Page::Camera, IconName::Frame),
                ],
            ),
            (
                l.t("系统", "System"),
                vec![
                    (Page::Knowledge, IconName::BookOpen),
                    (Page::Feedback, IconName::GitHub),
                    (Page::Activity, IconName::ChartPie),
                    (Page::Settings, IconName::Settings),
                ],
            ),
        ] {
            if !self.shell.compact {
                links = links.child(
                    muted(p, group)
                        .pt_3()
                        .pb_1()
                        .pl_2()
                        .font_weight(FontWeight::MEDIUM),
                )
            }
            for (page, icon) in pages {
                if matches!(page, Page::Files | Page::Actions)
                    && self.shell.project.selected.is_none()
                {
                    continue;
                }
                links = links.child(
                    item(
                        ("nav", page as usize),
                        self.shell.page == page,
                        cx,
                        move |s, w, cx| s.go(page, w, cx),
                    )
                    .child(Icon::new(icon).size(px(16.)))
                    .when(!self.shell.compact, |d| d.child(page.title(l))),
                )
            }
        }
        nav.child(links).child(
            muted(
                p,
                if self.shell.compact {
                    ""
                } else {
                    env!("CARGO_PKG_VERSION")
                },
            )
            .pl_2()
            .pb_2(),
        )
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
            Page::Knowledge => self.knowledge_view(p, w, cx),
            Page::Camera => self.camera_view(p, cx),
            Page::Overview => self.overview(p, cx),
            Page::Settings => self.settings_view(p, cx),
            Page::Docs | Page::Notes | Page::Files => self.library_view(p, w, cx),
            Page::Projects => self.projects_view(p, cx),
            Page::Actions => self.actions_view(p, cx),
            Page::Packages => self.packages_view(p, cx),
            Page::Activity => self.activity_view(p, cx),
            Page::Editor => unreachable!(),
        };
        stack()
            .flex_1()
            .gap_3()
            .p_4()
            .child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(18.))
                            .child(page.title(l)),
                    )
                    .when(!matches!(page, Page::Camera | Page::Knowledge), |d| {
                        d.child(ctl(
                            "refresh",
                            l.t("刷新", "Refresh"),
                            false,
                            cx,
                            |s, _, cx| s.refresh(cx),
                        ))
                    }),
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
        let p = *cx.global::<Palette>();
        let l = self.language;
        let mut tabs = row()
            .id("tabs")
            .overflow_x_scroll()
            .track_scroll(&self.shell.tab_scroll)
            .flex_1()
            .min_w_0();
        for &page in &self.shell.tabs {
            let selected = self.shell.page == page;
            tabs = tabs.child(
                row()
                    .id(("tab", page as usize))
                    .px_3()
                    .h(px(32.))
                    .cursor_pointer()
                    .flex_none()
                    .text_size(px(12.))
                    .border_b_2()
                    .border_color(rgb(if selected { p.brand } else { p.surface }))
                    .text_color(rgb(if selected { p.brand } else { p.muted }))
                    .hover(move |d| d.bg(rgb(p.hover)))
                    .child(page.title(l))
                    .when(selected && page != Page::Overview, |tab| {
                        tab.child(
                            div()
                                .id(("close-tab", page as usize))
                                .child(Icon::new(IconName::Close).size(px(12.)))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    cx.stop_propagation();
                                    if s.shell.working || s.busy {
                                        return;
                                    }
                                    s.shell.tabs.retain(|v| *v != page);
                                    let next =
                                        s.shell.tabs.last().copied().unwrap_or(Page::Overview);
                                    s.go(next, w, cx)
                                })),
                        )
                    })
                    .on_click(cx.listener(move |s, _, w, cx| s.go(page, w, cx))),
            )
        }
        let top = row()
            .h(px(40.))
            .px_3()
            .flex_none()
            .bg(rgb(p.surface))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(tabs)
            .when(self.shell.working || self.busy, |d| {
                d.child(muted(p, l.t("正在处理…", "Working…")))
            })
            .child(ctl(
                "lang",
                l.t("English", "简体中文"),
                false,
                cx,
                |s, _, cx| s.change_language(cx),
            ));
        div()
            .size_full()
            .flex()
            .font_family("Segoe UI")
            .text_size(px(13.))
            .bg(rgb(p.bg))
            .text_color(rgb(p.ink))
            .child(self.sidebar(p, cx))
            .child(
                stack()
                    .flex_1()
                    .h_full()
                    .child(top)
                    .child(self.content(p, w, cx)),
            )
    }
}

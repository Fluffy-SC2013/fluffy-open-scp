use super::*;
#[cfg(all(feature = "shell-smoke", debug_assertions))]
#[path = "smoke.rs"]
mod smoke;
#[path = "transport_preview.rs"]
mod transport_preview;
#[path = "toast.rs"]
pub(super) mod toast;
#[path = "tour.rs"]
mod tour;
#[cfg(all(feature = "shell-smoke", debug_assertions, windows))]
#[path = "window_smoke.rs"]
mod window_smoke;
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
#[path = "image_drop.rs"]
mod image_drop;
use image_drop::{ImageDrop, ImageSlot};
#[path = "camera.rs"]
mod camera;
#[path = "devtool.rs"]
mod devtool;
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
pub(in crate::ui) mod map_cities;
#[path = "motion.rs"]
pub(in crate::ui) mod motion;
#[path = "navigation.rs"]
mod navigation;
#[path = "notices.rs"]
mod notices;
#[path = "numeric_labels.rs"]
mod numeric_labels;
#[path = "packages.rs"]
mod packages;
#[path = "resources.rs"]
mod resources;
#[path = "slider.rs"]
pub(crate) mod slider;
#[path = "special.rs"]
mod special;
#[path = "startup.rs"]
mod startup;
use startup::startup_loading;
#[path = "studio_tools.rs"]
mod studio_tools;
pub(crate) use studio_tools::MapScene;
pub(super) use studio_tools::text_mask;
#[path = "support.rs"]
mod support;
#[path = "variant.rs"]
mod variant;
#[path = "window_controls.rs"]
mod window_controls;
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
    pub(super) primary_hover: u32,
    pub(super) ring: u32,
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
                primary_hover: 0x2b8bfe,
                ring: 0x4d9efe, // --ring: 72% --brand, 28% white in sRGB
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
                primary_hover: 0x054fb5,
                ring: 0x065ed7, // --ring: var(--primary)
                danger: 0xb42318,
            }
        }
    }

    // A solid outer edge keeps focus visible on primary and borderless buttons
    // without changing their size or taking focus away from editors.
    pub(super) fn focused_control(self, style: StyleRefinement) -> StyleRefinement {
        style.border_color(rgb(self.ring)).shadow(vec![BoxShadow {
            color: rgb(self.ring).into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.),
        }])
    }
}
pub(super) fn needs_model_pipelines(path: &std::path::Path) -> bool {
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
fn apply_controls(p: Palette, cx: &mut App) {
    // Match src/styles/tokens.css on both initial launch and theme changes.
    // gpui-component paints inputs, menus, popovers and switches from Theme.
    let theme = Theme::global_mut(cx);
    theme.font_family = "Segoe UI".into();
    theme.font_size = px(13.);
    theme.radius = crate::ui::control_radius();
    theme.radius_lg = theme.radius;
    theme.tile_radius = px(3.);
    theme.mono_font_family = "Consolas".into();
    theme.highlight_theme = library::syntax_theme(p.dark);
    apply_control_colors(p, &mut theme.colors);
    cx.set_global(p);
}
fn apply_control_colors(p: Palette, t: &mut gpui_component::ThemeColor) {
    t.background = rgb(if p.dark { p.bg } else { p.surface }).into();
    t.foreground = rgb(p.ink).into();
    t.border = rgb(p.line).into();
    t.input = t.border;
    t.muted = rgb(p.hover).into();
    t.muted_foreground = rgb(p.muted).into();
    t.accent = rgb(p.active).into();
    t.accent_foreground = t.foreground;
    t.primary = rgb(p.primary).into();
    t.primary_foreground = rgb(0xffffff).into();
    t.primary_hover = rgb(p.primary_hover).into();
    t.primary_active = t.primary_hover;
    // gpui-component uses ring for focused inputs, open selects and buttons.
    t.ring = rgb(p.ring).into();
    t.secondary = rgb(p.surface).into();
    t.secondary_hover = t.muted;
    t.secondary_active = t.accent;
    t.secondary_foreground = t.foreground;
    t.popover = t.secondary;
    t.popover_foreground = t.foreground;
    t.list = t.secondary;
    t.list_head = t.secondary;
    t.list_even = t.background;
    t.list_hover = t.muted;
    t.list_active = t.accent;
    t.list_active_border = t.ring;
    t.table_active_border = t.ring;
    t.drag_border = t.ring;
    t.selection = rgba(0x0878fe55).into();
}

#[::core::prelude::v1::test]
fn control_focus_and_active_borders_follow_tokens_across_themes() {
    let mut colors = gpui_component::ThemeColor::default();
    for (dark, ring) in [(true, 0x4d9efe), (false, 0x065ed7), (true, 0x4d9efe)] {
        let p = Palette::new(Locale(false), dark);
        apply_control_colors(p, &mut colors);
        let expected = Hsla::from(rgb(ring));
        assert_eq!(colors.ring, expected);
        assert_eq!(colors.list_active_border, expected);
        assert_eq!(colors.table_active_border, expected);
        assert_eq!(colors.input, Hsla::from(rgb(p.line)));
        assert_ne!(colors.ring, colors.foreground);
        assert_ne!(colors.ring, colors.primary_foreground);

        let mut style = Style::default();
        style.refine(&p.focused_control(StyleRefinement::default()));
        assert_eq!(style.border_color, Some(expected));
        assert_eq!(style.box_shadow[0].color, expected);
        assert!(style.box_shadow[0].spread_radius > px(0.));
    }
}

pub fn init(cx: &mut App) {
    // Never allow GPUI's platform-specific native prompt fallback.
    cx.set_prompt_builder(toast::confirm);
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
    apply_controls(Palette::new(Locale(en), dark), cx);
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Page {
    Overview,
    Maps,
    Raster,
    Runtime,
    Rendering,
    Engine,
    Docs,
    Notes,
    Packages,
    Projects,
    Develop,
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
            Self::Maps => l.t("地图面板", "Map panel"),
            Self::Raster => l.t("Raster 绘制", "Raster painting"),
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
            Self::Develop => l.t("项目详情", "Project details"),
            Self::Files => l.t("项目文件", "Project files"),
            Self::Actions => "Actions",
            Self::Editor => l.t("编辑器", "Editor"),
            Self::Packages => l.t("源文件解析", "Package explorer"),
            Self::Activity => l.t("活动记录", "Activity"),
            Self::Settings => l.t("设置", "Settings"),
        }
    }
}
impl Shell {
    pub(super) fn map_picker_open(&self) -> bool {
        self.project.map_scene.picker
    }
}
pub(super) struct Shell {
    page: Page,
    startup: startup::Wordmark,
    dashboard: dashboard::Dashboard,
    pub(super) notices: notices::Notices,
    pub(super) navigation: navigation::Navigation,
    analysis: analysis::Analysis,
    devtool: devtool::DevTool,
    tools: studio_tools::Tools,
    tabs: Vec<Page>,
    tab_scroll: ScrollHandle,
    document_strip: ScrollHandle,
    compact: bool,
    pub(super) services: Option<Arc<Services>>,
    pub(super) working: bool,
    // Supersede page reads without cancelling explicit writes. Old reads
    // cannot clear a newer operation's busy state or install stale forms.
    read_generation: u64,
    pub(super) reading: bool,
    // Some reads (e.g. opening a package in a tab) must survive navigation,
    // but never need to hold the application open on exit.
    pub(super) read_only_job: bool,
    pending_refresh: bool,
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
fn field<T: 'static>(
    w: &mut Window,
    cx: &mut Context<T>,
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
            startup: Default::default(),
            dashboard: Default::default(),
            notices: Default::default(),
            navigation: navigation::Navigation::new(w, cx),
            analysis: analysis::Analysis::new(w, cx),
            devtool: devtool::DevTool::new(w,cx),
            tools: studio_tools::Tools::new(w, cx),
            tab_scroll: ScrollHandle::new(),
            document_strip: ScrollHandle::new(),
            tabs: vec![Page::Overview],
            compact: false,
            services: None,
            working: false,
            read_generation: 0,
            reading: false,
            read_only_job: false,
            pending_refresh: false,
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
        self.buffer.as_ref().is_some_and(|b| b.changed(cx)) || self.desk.documents_changed(cx)
    }
}
pub(super) fn stack() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}
// Match the overview histogram, keeping a straight edge even on thin bars.
fn chart_bar_radius(height: f32) -> Pixels {
    px((height * 0.25).min(3.))
}
fn chart_bar(height: f32, ratio: f32) -> (Div, Div) {
    let radius = chart_bar_radius(height);
    let track = div().flex_1().h(px(height)).rounded(radius);
    let fill = div().w(relative(ratio)).h_full().rounded_r(radius);
    (track, fill)
}
pub(super) fn panel(p: Palette) -> Div {
    stack()
        .bg(rgb(p.surface))
        .border_1()
        .border_color(rgb(p.line))
        .rounded(crate::ui::control_radius())
        .p_4()
        .gap_3()
}
pub(super) fn heading(label: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(14.))
        .child(label.into())
}
pub(super) fn muted(p: Palette, label: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(p.muted))
        .child(label.into())
}
/// A single-line path in a flex row. Hover to inspect the full value.
pub(super) fn path_text(p: Palette, id: impl Into<ElementId>, value: &str) -> Stateful<Div> {
    path_text_with(p, id, value, value.to_owned())
}
pub(super) fn path_text_with(
    p: Palette,
    id: impl Into<ElementId>,
    value: &str,
    content: impl IntoElement,
) -> Stateful<Div> {
    let full = value.to_owned();
    div()
        .text_size(px(12.))
        .child(content)
        .id(id)
        .flex_1()
        .min_w_0()
        .truncate()
        .text_color(rgb(p.ink))
        .tooltip(move |w, cx| {
            gpui_component::tooltip::Tooltip::new(full.clone()).rounded(crate::ui::control_radius()).build(w, cx)
        })
}
pub(super) fn ctl<T: 'static>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    cx: &Context<T>,
    act: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> Stateful<Div> {
    let p = *cx.global::<Palette>();
    let hover = rgb(if primary { p.primary_hover } else { p.hover });
    ctl_with_hover(id, label, primary, hover.into(), cx, act)
}
fn ctl_with_hover<T: 'static>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    hover: Hsla,
    cx: &Context<T>,
    act: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> Stateful<Div> {
    let p = *cx.global::<Palette>();
    row()
        .id(id)
        .map(|mut d| {
            d.style().align_self = Some(gpui::AlignItems::FlexStart);
            d
        })
        .h(px(28.))
        .px_2()
        .justify_center()
        .flex_none()
        .cursor_pointer().map(crate::ui::pressable)
        .rounded(px(4.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(if primary { 0xffffff } else { p.ink }))
        .bg(rgb(if primary { p.primary } else { p.surface }))
        .border_1()
        .border_color(rgb(if primary { p.primary } else { p.line }))
        .focus(|d| p.focused_control(d))
        .active(|d| d.border_color(rgb(p.ring)))
        .hover(move |d| d.bg(hover))
        .child(label.into())
        .on_click(cx.listener(move |s, _, w, cx| act(s, w, cx)))
}
fn tab(
    id: &'static str,
    label: &'static str,
    selected: bool,
    enabled: bool,
    p: Palette,
    cx: &Context<Studio>,
    act: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id)
        .debug_selector(move || id.into())
        .flex_none()
        .justify_center()
        .h(px(36.))
        .px(px(16.))
        .border_b_2()
        .border_color(if selected {
            rgb(p.primary).into()
        } else {
            gpui::transparent_black()
        })
        .text_color(rgb(if selected { p.brand } else { p.muted }))
        .child(label)
        .when(!enabled, |b| b.opacity(0.4))
        .when(enabled, |b| {
            b.cursor_pointer().map(crate::ui::pressable)
                .hover(move |h| h.text_color(rgb(p.ink)))
                .on_click(cx.listener(move |s, _, w, cx| {
                    act(s, w, cx);
                    cx.notify()
                }))
        })
}
pub(super) fn item(
    id: impl Into<ElementId>,
    active: bool,
    cx: &Context<Studio>,
    act: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    let p = *cx.global::<Palette>();
    list_item(id, active, p, cx, act)
}
fn list_item(
    id: impl Into<ElementId>,
    active: bool,
    p: Palette,
    cx: &Context<Studio>,
    act: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id)
        .w_full()
        .h(px(32.))
        .flex_none()
        .px_2()
        .rounded(px(4.))
        .cursor_pointer().map(crate::ui::pressable)
        .overflow_hidden()
        .when(active, |d| {
            d.bg(rgb(p.active))
                .text_color(rgb(p.brand))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .hover(move |d| {
            d.bg(rgb(if active { p.active } else { p.hover }))
                .text_color(rgb(p.ink))
        })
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
        apply_controls(Palette::new(self.language, dark), cx);
        self.preferences(cx);
        cx.notify()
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
        let task = cx.background_executor().spawn(async move {
            connect().map(|app| {
                let inbox = notices::Notices::load(&app.handle().path().local);
                (app, inbox)
            })
        });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| {
                s.shell.working = false;
                match r {
                    Ok((app, inbox)) => {
                        s.shell.notices.attach(inbox);
                        s.shell.services = Some(app);
                        if let Some(path) = scene.filter(|_| !s.shell.pending_refresh) {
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
        self.run_service(cx, false, op, apply)
    }
    fn read_service<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        op: impl FnOnce(&Services) -> Result<T, CommandError> + Send + 'static,
        apply: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        self.run_service(cx, true, op, apply)
    }
    fn run_service<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        read_only: bool,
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
        self.shell.read_only_job = read_only;
        self.failed = None;
        self.saved = false;
        let generation = self.shell.read_generation;
        let task = cx.background_executor().spawn(async move { op(&app) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                if s.shell.read_generation != generation {
                    return;
                }
                s.shell.working = false;
                s.shell.reading = false;
                s.shell.read_only_job = false;
                match result {
                    Ok(value) => apply(s, value, cx),
                    Err(e) => s.failed = Some(error_text(e)),
                }
                s.resume_refresh(cx);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn opening_project_terrain(&self) -> bool {
        self.shell.page == Page::Develop
            && self.shell.project.kind_name == "map"
            && self.shell.flow.cities.is_some()
    }
    // Direct navigation (including project changes) need not pass through
    // show_tab/go. Invalidate pending reads before another service starts.
    fn leave_map_workspace(&mut self) {
        if self.shell.page == Page::Editor {
            self.cancel_map_load();
        }
        if self.shell.page == Page::Develop
            && self.shell.project.kind_name == "map"
            && self.shell.reading
        {
            self.shell.read_generation += 1;
            self.shell.working = false;
            self.shell.reading = false;
            self.shell.pending_refresh = false;
        }
    }
    pub(super) fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.shell.page != page {
            self.close_package_guide();
            self.close_map_guide();
            self.leave_map_workspace();
            if !matches!(page, Page::Develop | Page::Editor) {
                self.shell.project.map_scene.leave();
            }
        }
        if self.shell.page == Page::Runtime && page != Page::Runtime {
            self.release_devtool();
        }
        if page != Page::Feedback {
            self.cancel_feedback_login();
        }
        if self.project_terrain && !matches!(page, Page::Editor | Page::Develop) {
            self.focus_view = false;
        }
        self.shell.project.map_scene.picker = false;
        self.shell.navigation.searching = false;
        self.shell.notices.open = false;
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
        // A project tool replaces the current editor in the same project tab.
        // A file supplied on the command line has no owning project.
        if page == Page::Editor && self.shell.page == Page::Develop && self.repo_active() {
            self.shell.tabs.retain(|tab| *tab != Page::Editor);
            self.shell.project.canvas = true;
        }
        // The original project/detail.vue owns one route and changes only the selected subtab.
        if self.is_project_detail(page)
            && let Some(i) = self
                .shell
                .tabs
                .iter()
                .position(|tab| self.is_project_detail(*tab))
        {
            self.shell.tabs[i] = page;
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
        // The project tab retains its Editor route after a cancelled GPU
        // request. Reopen through the project, never the standalone file view.
        let page = if page == Page::Editor
            && self.project_terrain
            && self.editor.is_none()
            && !self.loading
            && self.shell.project.kind_name == "map"
        {
            Page::Develop
        } else {
            page
        };
        if self.shell.reading {
            self.shell.read_generation += 1;
            self.shell.working = false;
            self.shell.reading = false;
        }
        self.focus.focus(w);
        self.failed = None;
        self.saved = false;
        self.navigate(page, cx);
        self.refresh(cx)
    }
    fn resume_refresh(&mut self, cx: &mut Context<Self>) {
        if self.closing && self.failed.is_none() {
            return;
        }
        if self.shell.pending_refresh && !self.shell.working {
            let failure = self.failed.take();
            self.refresh(cx);
            if failure.is_some() {
                self.failed = failure;
            }
        }
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.shell.pending_refresh = self.shell.working;
        if self.shell.working || self.shell.page == Page::Editor {
            return;
        }
        if self.shell.services.is_none() {
            return self.start(cx);
        }
        match self.shell.page {
            Page::Runtime => self.activate_devtool(cx),
            Page::Feedback => self.feedback_status(cx),
            Page::Distribution => self.inventory(cx),
            Page::Overview => self.load_dashboard(cx),
            Page::Maps | Page::Raster => self.list_sources(cx),
            Page::Camera | Page::Knowledge | Page::Rendering | Page::Engine => {}
            Page::Develop => self.load_flow(cx),
            Page::Files => self.fetch_files(cx),
            Page::Actions => self.fetch_jobs(cx),
            Page::Packages => self.scan_packages(cx),
            Page::Projects => self.refresh_projects(cx),
            _ => self.read_desk(cx),
        }
        self.shell.reading = self.shell.working;
    }
    fn content(&self, p: Palette, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let page = self.shell.page;
        if page == Page::Editor && (!self.repo_active() || self.focus_view) {
            return self.editor_view(cx);
        }
        let l = self.language;
        let body = match page {
            Page::Feedback => self.feedback_view(p, w, cx),
            Page::Distribution => self.distribution_view(p, cx),
            Page::Knowledge | Page::Rendering | Page::Engine => self.knowledge_view(p, w, cx),
            Page::Runtime => self.devtool_view(p,w,cx),
            Page::Maps | Page::Raster => self.source_view(p, w, cx),
            Page::Camera => self.camera_view(p, cx),
            Page::Overview => self.overview(p, w, cx),
            Page::Settings => self.settings_view(p, cx),
            Page::Docs | Page::Notes => self.library_view(p, w, cx),
            Page::Files => self.repo_body(p, w, cx),
            Page::Projects => self.projects_view(p, cx),
            Page::Develop => {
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
            Page::Packages => self.packages_view(p, w, cx),
            Page::Activity => self.activity_view(p, cx),
            Page::Editor => self.editor_view(cx),
        };
        let repo = self.repo_active();
        stack()
            .flex_1()
            .when(repo, |d| {
                d.px_4()
                    .py_3()
                    .gap_4()
                    .min_h_0()
                    .min_w_0()
                    .child(self.repo_header(p, cx))
                    .when(page == Page::Develop || (page == Page::Editor && self.project_terrain), |d| {
                        d.child(self.editor_actions(p, cx))
                    })
            })
            .when(
                !repo
                    && !matches!(
                        page,
                        Page::Overview
                            | Page::Distribution
                            | Page::Docs
                            | Page::Notes
                            | Page::Packages
                            | Page::Maps
                            | Page::Raster
                            | Page::Settings
                            | Page::Runtime
                            | Page::Feedback
                            | Page::Knowledge
                            | Page::Rendering
                            | Page::Engine
                    ),
                |d| {
                    d.gap(px(12.)).py(px(12.)).px(px(16.)).child(
                        row()
                            .justify_between()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(18.))
                                    .child(if page == Page::Projects {
                                        l.t("项目", "Projects")
                                    } else {
                                        page.title(l)
                                    }),
                            )
                            .when(
                                !matches!(
                                    page,
                                    Page::Projects
                                        | Page::Camera
                                        | Page::Develop
                                        | Page::Knowledge
                                        | Page::Rendering
                                        | Page::Engine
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
                },
            )
            .child(body)
    }
}
impl Render for Studio {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let banners = feedback::Banners::begin();
        crate::ui::frame_retirement::begin_frame(w, cx);
        // The splash never gates routing, focus, workers or the first click.
        let mark = self
            .shell
            .startup
            .frame(w, self.smoke || self.failed.is_some());
        self.refresh_transport(cx);
        self.mount_buffer(w, cx);
        if self.project_dialog_open() {
            self.project_placeholders(w, cx);
        }
        self.mount_devtool(w, cx);
        self.mount_camera(w, cx);
        self.mount_editor_packages(cx);
        self.mount_filters(w, cx);
        self.mount_project_metadata(w,cx);
        self.mount_project_shelf(w,cx);
        if self.shell.project.kind_name == "picture_filter"
            && self.repo_active()
            && self.repo_tab() == workbench::repo::Tab::Settings
        {
            self.mount_filter_settings(w, cx);
        }
        self.mount_road(w, cx);
        self.mount_variant(w, cx);
        let paths = super::path_dialog::show(self, w, cx);
        self.modal = super::path_dialog::active(cx) || toast::confirming(w, cx);
        if self.shell.page == Page::Packages {
            self.shell.browser.prepare_guide(w.viewport_size());
        }
        let toasts = self.toast_layer(w, cx);
        let p = *cx.global::<Palette>();
        let l = self.language;
        let tabs = self.tabs_view(p, cx);
        let top = row()
            .h(px(31.))
            .flex_none()
            .bg(rgb(p.surface))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(tabs)
            .when(
                (self.shell.working && self.shell.page != Page::Overview) || self.busy,
                |d| {
                    d.child(muted(
                        p,
                        if self.closing {
                            l.t("写入完成后关闭…", "Closing after write…")
                        } else {
                            l.t("正在处理…", "Working…")
                        },
                    ))
                },
            )
            .child(self.tab_actions(p, cx));
        let frame = stack()
            .size_full()
            .track_focus(&self.focus)
            .font_family("Segoe UI")
            .text_size(px(13.))
            .line_height(px(18.))
            .bg(rgb(p.bg))
            .text_color(rgb(p.ink))
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if super::path_dialog::key(s, e, w, cx) {
                    return;
                }
                if s.shell.startup.dismiss() {
                    cx.notify();
                }
                if e.keystroke.key == "escape" && s.close_resource_notes(cx) {
                    cx.stop_propagation();
                    return;
                }
                if s.decal_viewer_key(e, cx) {
                    return;
                }
                if s.rw4_section_key(e, w, cx) {
                    return;
                }
                if s.project_drawing_open() {
                    s.project_drawing_key(e,w,cx);
                    return
                }
                if s.source_sheet_open(){
                    if e.keystroke.key=="escape"{s.close_source_sheet(w,cx);cx.stop_propagation()}
                    return
                }
                if s.project_dialog_open() {
                    s.project_form_key(e, w, cx);
                    return;
                }
                if s.document_dialog_open() {
                    s.document_dialog_key(e, w, cx);
                    return;
                }
                if s.shell.notices.open && e.keystroke.key == "escape" {
                    s.shell.notices.open = false;
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if s.shell.navigation.searching {
                    s.command_key(&e.keystroke.key, w, cx);
                    return;
                }
                if e.keystroke.key == "escape" && !s.modal
                    && (s.close_package_guide() || s.close_map_guide())
                {
                    cx.stop_propagation();
                    w.prevent_default();
                    cx.notify();
                    return;
                }
                if s.devtool_key(e, w, cx) {
                    return;
                }
                if e.keystroke.key == "escape" && s.shell.analysis.picker.take().is_some() {
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if s.asset_viewer_open() {
                    let command = e.keystroke.modifiers.control || e.keystroke.modifiers.platform;
                    if e.keystroke.key == "escape" || (command && e.keystroke.key == "w") {
                        s.close_asset_viewer(cx);
                        w.prevent_default();
                        cx.stop_propagation();
                    }
                    if e.keystroke.key != "f11" {
                        return;
                    }
                }
                if e.keystroke.key == "escape" && s.close_terrain_overlay(cx) {
                    cx.stop_propagation();
                    return;
                }
                if e.keystroke.key == "escape" && s.close_map_fullscreen(cx) {
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                if s.shell.page == Page::Raster
                    && !gpui_component::WindowExt::has_focused_input(w, cx)
                    && s.raster_key(e, w, cx)
                {
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                let command = e.keystroke.modifiers.control || e.keystroke.modifiers.platform;
                // Root may retain a previous Input after it is removed. Only the
                // actual workbench focus owns scene shortcuts, never a text field.
                if s.shell.page == Page::Develop && s.focus.is_focused(w) && s.scene_key(e, w, cx) {
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                if e.keystroke.key == "f11" || (e.keystroke.key == "escape" && w.is_fullscreen()) {
                    w.toggle_fullscreen();
                    cx.stop_propagation();
                } else if command && e.keystroke.key == "tab" {
                    cx.stop_propagation();
                    s.cycle_tabs(e.keystroke.modifiers.shift, w, cx)
                } else if command && e.keystroke.key == "w" {
                    cx.stop_propagation();
                    s.close_tab(s.shell.page, w, cx);
                } else if command && e.keystroke.key == "k" {
                    cx.stop_propagation();
                    s.show_search(w, cx)
                } else if s.shell.page == Page::Editor
                    && (s.focus.is_focused(w) || s.coordinate.is_some())
                {
                    s.editor_key(e, w, cx)
                }
            }));
        let frame = if self.asset_viewer_open() {
            // Keep keyboard focus in the viewer’s tag picker and note field across paints.
            if !self.modal && w.focused(cx).is_none() {
                self.focus.focus(w)
            }
            frame.child(self.package_model(p, cx))
        } else if self.project_terrain && self.shell.page == Page::Editor && self.focus_view {
            frame.child(self.editor_view(cx))
        } else if self.focus_view
            && self.project_terrain
            && self.shell.page == Page::Develop
            && self.shell.project.kind_name == "map"
        {
            frame.child(self.flow_view(p, cx).on_key_down(cx.listener(
                |s, e: &KeyDownEvent, _, cx| {
                    if (e.keystroke.modifiers.control || e.keystroke.modifiers.platform)
                        && e.keystroke.key == "s"
                        && s.shell.flow.changed(cx)
                    {
                        s.save_flow(cx);
                        cx.stop_propagation();
                    }
                },
            )))
        } else if self.map_fullscreen() {
            frame.child(self.map_source(p, cx))
        } else {
            frame.child(self.title_bar(p, w, cx)).child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(
                        !self.shell.compact
                            && !(self.shell.page == Page::Editor
                                && self.focus_view
                                && self.editor.is_some()),
                        |d| d.child(self.sidebar(p, cx)),
                    )
                    .child(
                        stack()
                            .flex_1()
                            .h_full()
                            .child(top)
                            .child(motion::route(self.shell.page, if self.is_project_detail(self.shell.page) { self.repo_tab() as usize + 1 } else { 0 }, self.content(p, w, cx))),
                    ),
            )
        };
        let frame = frame
            .when(self.project_drawing_open(),|d|d.child(self.project_drawing(p,w,cx)))
            .when(self.source_sheet_open(),|d|d.child(self.source_sheet(p,cx)))
            .when(self.project_dialog_open(), |d| {
                d.child(self.project_form(p, cx))
            })
            .when(self.document_dialog_open(), |d| {
                d.child(self.document_dialog(p, cx))
            })
            .when(self.shell.notices.open, |d| {
                d.child(self.notices_panel(p, w, cx))
            })
            .when(self.shell.navigation.searching, |d| {
                d.child(self.command_overlay(p, w, cx))
            })
            .when_some(self.decal_overlay(p, cx), |d, sheet| d.child(sheet))
            .when_some(self.rw4_section_overlay(p, w, cx), |d, sheet| {
                d.child(sheet)
            })
            .children(toasts)
            .children(paths)
            .when_some(mark, |d, mark| {
                d.capture_any_mouse_down(cx.listener(|s, _, _, cx| {
                    if s.shell.startup.dismiss() {
                        cx.notify();
                    }
                }))
                .child(mark.view(w.viewport_size().width).absolute().inset_0())
            });
        if self.shell.notices.banners(banners.finish(), self.failed.as_deref()) {
            cx.notify();
        }
        frame
    }
}

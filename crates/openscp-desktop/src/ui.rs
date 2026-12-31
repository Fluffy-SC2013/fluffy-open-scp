#[path = "ui/light_controls.rs"]
mod light_controls;
#[path = "ui/lot_controls.rs"]
mod lot_controls;
#[path = "ui/opening.rs"]
mod opening;
#[path = "ui/path_dialog.rs"]
pub(crate) mod path_dialog;
#[path = "ui/project_terrain.rs"]
mod project_terrain;
#[path = "ui/route_controls.rs"]
mod route_controls;
#[path = "ui/scene_controls.rs"]
mod scene_controls;
mod shell;
pub(crate) use shell::MapScene;
pub(crate) mod map_labels;

pub(crate) use opening::Opening;
#[path = "ui/map_palette.rs"]
pub(crate) mod map_palette;
#[path = "ui/terrain_controls.rs"]
mod terrain_controls;
use super::{
    document::{self, Content, Loaded, Open, Package},
    edit::{Camera, Editor, Tool},
    gpu::Gpu,
    viewport::Viewport,
};
use glam::{Vec2, Vec3};
use gpui::{prelude::*, *};
pub use shell::init;
use shell::{Page, Palette, Shell};
use std::path::PathBuf;

#[derive(Clone, Copy)]
enum Action {
    Open(Open),
    New(bool),
    Load(usize),
    Language,
    Undo,
    Redo,
    Save(bool),
    Fit,
    Display(bool),
    Perspective(bool),
    Time(f32),
    Power(bool),
    Lot(crate::edit::LotAction),
    Select(Tool),
    Radius(i32),
    Strength(i32),
    Ink([u8; 4]),
    Channel(u32),
    MapTab(usize),
    MapBrush(Option<usize>),
    MapLayer(usize, bool),
    Transport(bool, bool),
    Route(crate::edit::RouteAction),
    Nudge(Vec3),
    CycleUnit(i32),
    ChooseUnit(usize),
    ShowUnits(bool),
    ShowGround(bool),
    ShowProps(bool),
    ShowBuilding(bool),
    FocusUnit,
    FocusView,
    ScaleUnit(f32),
    Rotate(f32),
    MoveStep(f32),
    Close,
}
#[derive(Clone, Copy, Default)]
struct Locale(bool);
impl Locale {
    fn t(self, zh: &'static str, en: &'static str) -> &'static str {
        if self.0 { en } else { zh }
    }
}
pub struct Studio {
    shell: Shell,
    language: Locale,
    focus: FocusHandle,
    gpu: Option<Gpu>,
    graphics_task: Option<Task<anyhow::Result<Gpu>>>,
    prepared: Option<crate::gpu::Painter>,
    coordinate: Option<scene_controls::Coordinate>,
    outline: UniformListScrollHandle,
    preview_clock: light_controls::Clock,
    opening_since: Option<std::time::Instant>,
    loading_since: Option<std::time::Instant>,
    lot_sheets: crate::lot_preview::SheetCache,
    viewport: Option<Viewport>,
    editor: Option<Editor>,
    package: Option<Package>,
    bounds: Bounds<Pixels>,
    drag: Option<Vec2>,
    pub(super) focus_view: bool,
    pub(crate) map_visibility: [bool; 4],
    navigation_drag: Option<(MouseButton, Vec2)>,
    shell_test: bool,
    busy: bool,
    loading: bool,
    closing: bool,
    failed: Option<String>,
    project_terrain: bool,
    map_load: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    modal: bool,
    toasts: shell::toast::Host,
    saved: bool,
    discard: bool,
    smoke: bool,
    smoke_frames: u8,
}
async fn warm_graphics(models: bool) -> anyhow::Result<Gpu> {
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    let started = std::time::Instant::now();
    let gpu = Gpu::new().await?;
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    eprintln!("OpenSCP GPU device ready {:?}", started.elapsed());
    // A scene can have zero, one or both material families. Let prepare()
    // select them from the decoded document on this same worker pool.
    // Map outlines and route controls can compile during the height read.
    if !models {
        gpu.precompile_canvas();
        #[cfg(all(feature = "shell-smoke", debug_assertions))]
        eprintln!("OpenSCP overlay pipeline ready {:?}", started.elapsed());
    }
    Ok(gpu)
}
fn xy(p: Point<Pixels>) -> Vec2 {
    Vec2::new(p.x.into(), p.y.into())
}
impl Studio {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);
        Self {
            language: cx.global::<Palette>().language,
            shell: Shell::new(window, cx),
            focus,
            gpu: None,
            graphics_task: None,
            prepared: None,
            coordinate: None,
            outline: Default::default(),
            preview_clock: light_controls::clock(cx),
            opening_since: None,
            loading_since: None,
            lot_sheets: Default::default(),
            viewport: None,
            editor: None,
            package: None,
            bounds: Default::default(),
            drag: None,
            focus_view: false,
            map_visibility: [true; 4],
            navigation_drag: None,
            shell_test: false,
            busy: false,
            loading: false,
            closing: false,
            failed: None,
            project_terrain: false,
            map_load: None,
            modal: false,
            toasts: Default::default(),
            saved: false,
            discard: false,
            smoke_frames: 0,
            smoke: std::env::var("OPENSCP_DESKTOP_SMOKE").as_deref() == Ok("1")
                && std::env::args_os().nth(1).is_some(),
        }
    }
    fn changed(&self) -> bool {
        self.editor.as_ref().is_some_and(Editor::changed)
    }
    fn writing(&self) -> bool {
        self.busy && !self.loading && self.map_load.is_none()
            || self.shell.working && !self.shell.reading && self.shell.services.is_some()
    }
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.writing() {
            // Never drop a close request or terminate halfway through a write.
            if !self.closing {
                self.closing = true;
                cx.notify();
                cx.spawn_in(window, async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(40))
                            .await;
                        let wait = this.update_in(cx, |s, w, cx| {
                            if s.writing() {
                                return true;
                            }
                            s.closing = false;
                            cx.notify();
                            if s.failed.is_none() && s.close(w, cx) {
                                w.remove_window();
                            }
                            false
                        });
                        if !matches!(wait, Ok(true)) {
                            break;
                        }
                    }
                })
                .detach();
            }
            return false;
        }
        if (!self.finish_coordinate(cx)
            || self.changed()
            || self.shell.text_changed(cx)
            || self.shell.other_changed(cx))
            && !self.discard
        {
            self.confirm(Action::Close, window, cx);
            return false;
        }
        self.cancel_map_load();
        self.viewport = None;
        true
    }
    fn confirm(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let l = self.language;
        let answer = window.prompt(
            PromptLevel::Warning,
            l.t("放弃尚未保存的修改？", "Discard unsaved changes?"),
            None,
            &[l.t("继续编辑", "Keep editing"), l.t("放弃修改", "Discard")],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update_in(cx, |s, w, cx| {
                    s.discard = true;
                    if matches!(action, Action::Close) {
                        if s.close(w, cx) {
                            w.remove_window();
                        }
                    } else {
                        s.action(action, w, cx);
                    }
                    s.discard = false
                });
            }
        })
        .detach()
    }
    pub fn load(&mut self, path: PathBuf, mode: Open, cx: &mut Context<Self>) {
        if self.opening_project_terrain()
            && path.file_name().is_some_and(|v| v == "package.json")
            && let Some(root) = path.parent()
        {
            return self.request_project_map(root.to_owned(), cx);
        }
        let scene = opening::is_scene(&path);
        if scene && self.shell.services.is_none() && !self.smoke {
            return self.start_services(
                Some(path),
                || openscp_app::Application::system().map(std::sync::Arc::new),
                cx,
            );
        }
        let services = self.shell.services.clone();
        let sheets = self.lot_sheets.clone();
        self.request(
            false,
            move || {
                if scene {
                    let directory = services
                        .as_ref()
                        .and_then(|a| {
                            a.block_on(openscp_app::settings::settings_get(&a.state))
                                .ok()?
                                .game_data_path
                        })
                        .map(PathBuf::from);
                    let mut loaded =
                        document::open_with_game_data(&path, mode, directory.as_deref())?;
                    if let Loaded::Doc(doc) = &mut loaded
                        && let Some(root) = path.parent()
                    {
                        crate::scene_floor::attach(
                            doc,
                            root,
                            services.as_deref(),
                            directory
                                .as_ref()
                                .and_then(|p| p.to_str())
                                .unwrap_or_default(),
                            &sheets,
                        );
                    }
                    Ok(loaded)
                } else {
                    document::open(&path, mode)
                }
            },
            cx,
        )
    }
    // A plain dashboard launch doesn't need a second graphics device.
    // Start DX12 only for an actual canvas, in parallel with decoding.
    fn prepare_graphics(&mut self, models: bool, cx: &mut Context<Self>) {
        if self.gpu.is_none() && self.graphics_task.is_none() {
            self.graphics_task = Some(cx.background_executor().spawn(warm_graphics(models)));
        }
    }
    fn request(
        &mut self,
        keep: bool,
        op: impl FnOnce() -> anyhow::Result<Loaded> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.loading = true;
        if !keep {
            self.project_terrain = self.opening_project_terrain();
        }
        self.navigate(Page::Editor, cx);
        self.failed = None;
        self.saved = false;
        cx.notify();
        let started = std::time::Instant::now();
        self.prepare_graphics(true, cx);
        let mut initializing = self.graphics_task.take();
        let mut gpu = self.gpu.clone();
        let task = cx.background_executor().spawn(async move {
            let result = op()?;
            let prepared = if let Loaded::Doc(doc) = &result {
                if let Some(task) = initializing.take() {
                    gpu = Some(task.await?)
                }
                Some(gpu.as_ref().unwrap().prepare(doc)?)
            } else {
                None
            };
            Ok::<_, anyhow::Error>((result, gpu, prepared, initializing))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                s.loading = false;
                match result {
                    Ok((loaded, gpu, prepared, initializing)) => {
                        s.graphics_task = initializing;
                        s.prepared = prepared;
                        if let Some(gpu) = gpu {
                            s.gpu = Some(gpu)
                        }
                        s.viewport = None;
                        s.coordinate = None;
                        s.drag = None;
                        s.navigation_drag = None;
                        s.editor = None;
                        if !keep {
                            s.package = None
                        }
                        match loaded {
                            Loaded::Doc(doc) => {
                                let mut ed = Editor::new(doc);
                                ed.time_of_day = s.preview_clock.read(cx).value().start();
                                if s.smoke {
                                    let started = s.opening_since.take().unwrap_or(started);
                                    s.loading_since = Some(started);
                                    eprintln!(
                                        "OpenSCP document prepared {:?} {}",
                                        started.elapsed(),
                                        ed.doc.name
                                    );
                                }
                                if s.prepared.is_some() {
                                    ed.dirty = None;
                                    ed.geometry_dirty = false
                                }
                                if ed.map().is_some() {
                                    if s.project_terrain {
                                        ed.camera.frame_map(&ed.doc);
                                        ed.tool = Tool::Orbit;
                                    }
                                    ed.map_layers = s.map_visibility;
                                    ed.geometry_dirty = true;
                                }
                                s.editor = Some(ed)
                            }
                            Loaded::Package(p) => s.package = Some(p),
                        }
                    }
                    Err(e) => s.failed = Some(e.to_string()),
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn save(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        let Some(mut ed) = self.editor.take() else {
            return;
        };
        ed.finish();
        self.busy = true;
        self.failed = None;
        let committed = path.is_none() || !ed.doc.project();
        let task = cx.background_executor().spawn(async move {
            let status = ed.doc.save(path);
            (ed, status)
        });
        cx.spawn(async move |this, cx| {
            let (mut ed, status) = task.await;
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match status {
                    Ok(()) => {
                        if committed {
                            ed.mark_saved();
                        }
                        s.saved = true
                    }
                    Err(e) => s.failed = Some(e.to_string()),
                }
                s.editor = Some(ed);
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn action(&mut self, a: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.finish_coordinate(cx) {
            return;
        }
        if self.changed()
            && !self.discard
            && matches!(a, Action::Open(_) | Action::Load(_) | Action::New(_))
        {
            return self.confirm(a, window, cx);
        }
        if !matches!(a, Action::Language) {
            self.failed = None;
            self.saved = false;
        }
        let l = self.language;
        match a {
            Action::Close => {
                self.viewport = None;
                window.remove_window()
            }
            Action::Language => self.change_language(cx),
            Action::Open(mode) => {
                let dialog = crate::ui::path_dialog::pick(
                    cx,
                    PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: false,
                        prompt: Some(l.t("打开文件", "Open file").into()),
                    },
                );
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(mut paths))) = dialog.await
                        && let Some(path) = paths.pop()
                    {
                        let _ = this.update(cx, |s, cx| s.load(path, mode, cx));
                    }
                })
                .detach()
            }
            Action::Load(i) => {
                let Some(p) = &self.package else { return };
                let file = p.file.clone();
                self.request(true, move || document::entry(&file, i).map(Loaded::Doc), cx)
            }
            Action::New(map) => self.request(
                false,
                move || {
                    Ok(Loaded::Doc(if map {
                        let field =
                            sc_map::terrain::Terrain::noise(1024, 8192., -870., 523, 64., 5.)
                                .map_err(|e| anyhow::anyhow!(e))?;
                        document::Document::height("height.png".into(), 1024, field.heights)
                    } else {
                        document::Document::texture(
                            "texture.png".into(),
                            2048,
                            2048,
                            vec![0; 2048 * 2048 * 4],
                        )?
                    }))
                },
                cx,
            ),
            Action::Save(export) => {
                if !export && self.map_scene_has_draft(cx) {
                    return self.save_map_scene_draft(cx);
                }
                let Some(ed) = &self.editor else { return };
                if matches!(ed.doc.content, Content::Mesh(_)) {
                    return;
                }
                if ed.doc.project() && !export {
                    return self.save(None, cx);
                }
                let name = if matches!(ed.doc.content, Content::Scene { .. }) {
                    "edited.lot.json"
                } else {
                    "edited.png"
                };
                let path = crate::ui::path_dialog::save(
                    cx,
                    &std::env::current_dir().unwrap_or_default(),
                    Some(name),
                );
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(path))) = path.await {
                        let _ = this.update(cx, |s, cx| s.save(Some(path), cx));
                    }
                })
                .detach()
            }
            _ => {
                let Some(ed) = self.editor.as_mut() else {
                    return;
                };
                ed.finish();
                match a {
                    Action::FocusView => self.focus_view = !self.focus_view,
                    Action::Perspective(on) => ed.camera.perspective = on,
                    Action::Display(white) => ed.white_model = white,
                    Action::Time(hour) => {
                        ed.time_of_day = hour;
                        self.preview_clock
                            .update(cx, |v, cx| v.set_value(hour, window, cx));
                    }
                    Action::Power(on) => ed.powered = on,
                    Action::Lot(cmd) => ed.lot_action(cmd),
                    Action::Undo => ed.history(false),
                    Action::Redo => ed.history(true),
                    Action::Fit => {
                        ed.switch_flatten(Tool::Pan);
                        if ed.tool == Tool::Route {
                            ed.geometry_dirty = true
                        }
                        ed.camera = Camera::framed(&ed.doc, ed.camera.perspective);
                        if self.project_terrain && ed.map().is_some() {
                            ed.camera.frame_map(&ed.doc);
                            ed.tool = Tool::Orbit;
                        } else {
                            ed.tool = Tool::Pan;
                        }
                        ed.cursor = None
                    }
                    Action::Route(cmd) => {
                        if let Err(e) = ed.route_action(cmd) {
                            self.failed = Some(e)
                        }
                    }
                    Action::MapLayer(index, on) => {
                        self.map_visibility[index] = on;
                        ed.map_layers = self.map_visibility;
                        ed.geometry_dirty = true;
                    }
                    Action::Transport(air, on) => ed.transport(air, on),
                    Action::MapTab(tab) => ed.map_tab = tab,
                    Action::MapBrush(layer) => {
                        ed.map_sidebar.wind = false;
                        ed.map_sidebar.placing_exit = false;
                        ed.map_sidebar.great_work = None;
                        ed.geometry_dirty |= ed.map_sidebar.city.take().is_some();
                        ed.switch_flatten(Tool::Paint);
                        ed.map_tab = 4;
                        ed.choose_resource(layer);
                    }
                    Action::Select(t) => {
                        ed.map_sidebar.wind = false;
                        ed.map_sidebar.placing_exit = false;
                        ed.map_sidebar.great_work = None;
                        ed.geometry_dirty |= ed.map_sidebar.city.take().is_some();
                        if ed.map().is_some() {
                            if !matches!(t, Tool::Pan | Tool::Orbit) {
                                ed.channel = 0;
                            }
                            if t == Tool::Route {
                                ed.map_tab = 0;
                            } else if t.brush() || t == Tool::Sample {
                                ed.map_tab = 4;
                            }
                        }
                        ed.switch_flatten(t);
                        if ed.tool == Tool::Route || t == Tool::Route {
                            ed.geometry_dirty = true
                        }
                        if t == Tool::Route && !self.project_terrain {
                            ed.camera.perspective = false;
                            ed.camera.pitch = 0.;
                            ed.camera.yaw = 0.
                        }
                        if t == Tool::Orbit && ed.camera.pitch == 0. {
                            ed.camera.pitch = 0.85;
                            ed.camera.yaw = 0.5
                        }
                        if t == Tool::Move {
                            ed.show_units = true;
                        }
                        ed.tool = t;
                        ed.sync_map_preview();
                    }
                    Action::Radius(v) if ed.tool == Tool::Flatten => {
                        let (radius, amount, _) = ed.flatten_controls();
                        ed.set_flatten(radius.saturating_add_signed(v * 8), amount)
                    }
                    Action::Radius(v) => ed.radius = (ed.radius as i32 + v).clamp(1, 256) as u32,
                    Action::Strength(v) => ed.power = (ed.power as i32 + v).clamp(1, 16) as u32,
                    Action::Ink(rgba) => {
                        ed.color = rgba;
                        ed.tool = Tool::Paint
                    }
                    Action::Channel(c) => ed.channel = c,
                    Action::CycleUnit(direction) => {
                        ed.show_units = true;
                        ed.cycle_unit(direction);
                        if let Some(i) = ed.selected {
                            self.outline.scroll_to_item(i, ScrollStrategy::Center);
                        }
                    }
                    Action::ChooseUnit(index) => ed.choose_unit(index),
                    Action::ShowBuilding(on) => ed.show_building = on,
                    Action::ShowGround(on) => ed.show_ground = on,
                    Action::ShowProps(on) => ed.show_props = on,
                    Action::ShowUnits(on) => {
                        ed.show_units = on;
                        if !on && ed.tool == Tool::Move {
                            ed.tool = Tool::Pan
                        }
                    }
                    Action::MoveStep(step) => ed.unit_step = step,
                    Action::ScaleUnit(factor) => {
                        ed.transform_unit(glam::Mat3::from_diagonal(Vec3::splat(factor)))
                    }
                    Action::Rotate(degrees) => {
                        ed.transform_unit(glam::Mat3::from_rotation_z(degrees.to_radians()))
                    }
                    Action::FocusUnit => {
                        if let (Some(i), Content::Scene { units, .. }) =
                            (ed.selected, &ed.doc.content)
                        {
                            let view = Vec2::new(
                                self.bounds.size.width.into(),
                                self.bounds.size.height.into(),
                            );
                            if view.min_element() > 0. {
                                ed.camera.zoom = ed.camera.zoom.max(2.);
                                ed.camera.pan = Vec2::ZERO;
                                ed.camera.pivot = units[i].position / ed.doc.extent;
                            }
                        }
                    }
                    Action::Nudge(delta) => {
                        ed.translate(delta);
                        ed.finish()
                    }
                    _ => {}
                }
            }
        }
        self.focus.focus(window);
        cx.notify()
    }
    fn pointer(&mut self, pos: Point<Pixels>, down: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(ed) = self.editor.as_mut() else {
            return;
        };
        let view = Vec2::new(
            self.bounds.size.width.into(),
            self.bounds.size.height.into(),
        );
        if view.min_element() <= 0. {
            return;
        }
        let ndc =
            (xy(pos) - xy(self.bounds.origin)) / view * Vec2::new(2., -2.) + Vec2::new(-1., 1.);
        if ed.tool == Tool::Sample {
            if matches!(ed.doc.content, Content::Height { .. }) {
                ed.cursor = ed.brush_hit(ndc, view);
                if down {
                    ed.sample_terrain();
                }
                cx.notify()
            } else if down {
                ed.sample_lot(ed.pick(ndc, view));
                cx.notify()
            }
            self.drag = None;
            return;
        }
        let prev = if down { ndc } else { self.drag.unwrap_or(ndc) };
        if down {
            ed.finish();
            self.drag = Some(ndc)
        }
        let last_hit = ed.cursor;
        if ed.tool.brush() {
            ed.cursor = ed.brush_hit(ndc, view)
        }
        if self.drag.is_none() {
            if ed.tool.brush() {
                cx.notify()
            }
            return;
        }
        let delta = ndc - prev;
        match ed.tool {
            Tool::Pan => ed.camera.pan += delta,
            Tool::Orbit if ed.map().is_some() => {
                ed.camera
                    .drag_map(delta * view * Vec2::new(0.5, -0.5), view, false);
            }
            Tool::Orbit => {
                ed.camera.yaw += delta.x * 2.;
                ed.camera.pitch = (ed.camera.pitch + delta.y * 2.).clamp(0., 1.48)
            }
            Tool::Route => {
                if let Err(e) = ed.route_pointer(ndc, view, down) {
                    self.failed = Some(e)
                }
            }
            Tool::Move if down => {
                ed.select(ndc, view);
                if let Some(i) = ed.selected {
                    self.outline.scroll_to_item(i, ScrollStrategy::Center);
                }
            }
            Tool::Move => ed.drag_unit(delta, view),
            _ => {
                if let Some(point) = ed.cursor {
                    let from = if down {
                        point
                    } else {
                        last_hit.unwrap_or(point)
                    };
                    ed.line(from, point)
                }
            }
        }
        self.drag = Some(ndc);
        self.saved = false;
        cx.notify()
    }
    fn camera_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editor.as_mut() else {
            return;
        };
        if (self.busy && self.map_load.is_none()) || self.drag.is_some() {
            return;
        }
        if e.button == MouseButton::Right
            && (!matches!(
                ed.doc.content,
                Content::Mesh(_) | Content::Scene { .. } | Content::Height { .. }
            ) || (ed.tool == Tool::Route && ed.map().is_none()))
        {
            return;
        }
        ed.finish();
        self.focus.focus(window);
        ed.cursor = None;
        self.navigation_drag = Some((e.button, xy(e.position)));
        cx.notify()
    }
    fn camera_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        let Some((button, prev)) = self.navigation_drag else {
            return false;
        };
        let view = Vec2::new(
            self.bounds.size.width.into(),
            self.bounds.size.height.into(),
        );
        if e.pressed_button != Some(button)
            || (self.busy && self.map_load.is_none())
            || view.min_element() <= 0.
        {
            self.navigation_drag = None;
            return false;
        }
        let Some(ed) = self.editor.as_mut() else {
            return false;
        };
        let now = xy(e.position);
        self.navigation_drag = Some((button, now));
        let delta = (now - prev) * Vec2::new(2., -2.) / view;
        if ed.map().is_some() {
            ed.camera
                .drag_map(now - prev, view, button == MouseButton::Right);
        } else if button == MouseButton::Middle {
            ed.camera.pan += delta
        } else {
            ed.camera.yaw += delta.x * 2.;
            ed.camera.pitch = (ed.camera.pitch + delta.y * 2.).clamp(0., 1.48)
        }
        cx.notify();
        true
    }
    fn camera_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.navigation_drag = None
    }
    fn end_drag(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        if let Some(ed) = self.editor.as_mut() {
            ed.finish()
        }
        cx.notify()
    }
    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window) -> anyhow::Result<()> {
        if self.modal || self.shell.navigation.searching || self.shell.notices.open || self.loading
        {
            if let Some(view) = &mut self.viewport {
                view.hide()
            }
            return Ok(());
        }
        self.bounds = bounds;
        let Some(ed) = self.editor.as_mut() else {
            return Ok(());
        };
        if self.viewport.is_none() {
            // A raster can be created and exported with no DX12 device. Its
            // previous document can still exist during a page transition.
            let Some(gpu) = self.gpu.clone() else {
                return Ok(());
            };
            self.viewport = Some(Viewport::new(window, gpu, ed, self.prepared.take())?)
        }
        let viewport = self.viewport.as_mut().unwrap();
        viewport.draw(
            bounds,
            window,
            ed,
            self.project_terrain.then_some(self.language.0),
        )?;
        if self.project_terrain && !self.shell.map_picker_open() {
            viewport.layer(3, None, window.scale_factor())
        }
        if viewport.presented
            && let Some(start) = self.loading_since.take()
        {
            eprintln!(
                "OpenSCP request through first present {:?} {}",
                start.elapsed(),
                ed.doc.name
            );
        }
        Ok(())
    }
}

fn button(
    label: impl Into<SharedString>,
    active: bool,
    action: Action,
    cx: &Context<Studio>,
) -> impl IntoElement {
    let p = *cx.global::<Palette>();
    let label = label.into();
    div()
        .id(label.clone())
        .flex()
        .items_center()
        .justify_center()
        .px_2()
        .h(px(28.))
        .rounded(px(4.))
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .border_1()
        .border_color(rgb(if active { p.ring } else { p.line }))
        .focus(|d| p.focused_control(d))
        .active(|d| d.border_color(rgb(p.ring)))
        .text_color(rgb(if active && matches!(action, Action::Save(_)) {
            0xffffff
        } else {
            p.ink
        }))
        .bg(rgb(if active && matches!(action, Action::Save(_)) {
            p.primary
        } else if active {
            p.active
        } else {
            p.surface
        }))
        .hover(move |s| {
            s.bg(rgb(if active && matches!(action, Action::Save(_)) {
                p.primary_hover
            } else if active {
                p.active
            } else {
                p.hover
            }))
        })
        .on_click(cx.listener(move |s, _, w, cx| s.action(action, w, cx)))
        .child(label)
}
fn caption(text: impl Into<SharedString>) -> Div {
    div().text_size(px(12.)).opacity(0.76).child(text.into())
}
fn row() -> Div {
    div().flex().items_center().gap_2()
}
fn tools(
    ed: &Editor,
    clock: &light_controls::Clock,
    outline: &UniformListScrollHandle,
    edit: Option<&scene_controls::Coordinate>,
    l: Locale,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    let p = *cx.global::<Palette>();
    let mut side = div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .border_l_1()
        .border_color(rgb(p.line))
        .w(px(if ed.map().is_some() { 372. } else { 224. }))
        .flex_none()
        .bg(rgb(p.surface));
    let b = |t: Tool, label: &'static str| button(label, ed.tool == t, Action::Select(t), cx);
    side = side
        .child(caption(l.t("视图", "View")))
        .child(row().child(b(Tool::Pan, l.t("平移", "Pan"))).child(button(
            l.t("复位", "Fit"),
            false,
            Action::Fit,
            cx,
        )))
        .when(!matches!(ed.doc.content, Content::Texture(_)), |d| {
            d.child(b(Tool::Orbit, l.t("旋转视角", "Orbit")))
        });
    if ed.doc.has_models() {
        side = side.child(
            row()
                .justify_between()
                .child(caption(l.t("透视投影  ·  P", "Perspective  ·  P")))
                .child(
                    gpui_component::switch::Switch::new("perspective-view")
                        .checked(ed.camera.perspective)
                        .on_click(cx.listener(|s, on: &bool, w, cx| {
                            s.action(Action::Perspective(*on), w, cx)
                        })),
                ),
        );
    }
    match &ed.doc.content {
        Content::Height {
            project: Some(map), ..
        } => side = side.child(map_palette::controls(ed, map, l, cx)),
        Content::Height {
            project, ground, ..
        } => {
            side = side
                .child(caption(l.t("地形", "Terrain")))
                .child(
                    row()
                        .child(b(Tool::Raise, l.t("抬高", "Raise")))
                        .child(b(Tool::Lower, l.t("降低", "Lower"))),
                )
                .child(b(Tool::Level, l.t("平整", "Level")))
                .child(terrain_controls::controls(ed, l, cx));
            if ground.is_some() {
                let mut channels = row().flex_wrap();
                for (i, name) in [
                    l.t("地表", "Surface"),
                    l.t("土壤", "Soil"),
                    l.t("森林", "Forest"),
                    l.t("地下水", "Groundwater"),
                ]
                .into_iter()
                .enumerate()
                {
                    channels = channels.child(button(
                        name,
                        ed.channel == i as u32,
                        Action::Channel(i as u32),
                        cx,
                    ));
                }
                side = side
                    .child(caption(l.t("生态数据", "Ecology")))
                    .child(channels);
            }
            if let Some(p) = project {
                side = side
                    .child(caption(format!(
                        "{} m  ·  {} {}",
                        p.meters(),
                        p.routes().count(),
                        l.t("条路线", "routes")
                    )))
                    .child(b(Tool::Route, l.t("编辑路线", "Edit routes")));
                if ed.tool == Tool::Route {
                    side = side.child(route_controls::controls(ed, l, cx))
                }
            }
        }
        Content::Texture(_) if ed.doc.lot.is_some() => {
            side = side.child(lot_controls::controls(ed, l, cx))
        }
        Content::Texture(_) => {
            let mut colors = row();
            for (i, color) in [
                [56, 186, 150, 255],
                [237, 103, 84, 255],
                [238, 189, 71, 255],
                [65, 128, 218, 255],
                [255; 4],
                [0, 0, 0, 255],
            ]
            .into_iter()
            .enumerate()
            {
                colors = colors.child(
                    div()
                        .id(("color", i))
                        .size(px(23.))
                        .rounded_full()
                        .cursor_pointer()
                        .bg(rgb(u32::from_be_bytes(color) >> 8))
                        .when(ed.color == color, |d| {
                            d.border_2().border_color(rgb(p.brand))
                        })
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.action(Action::Ink(color), w, cx)),
                        ),
                )
            }
            side = side
                .child(caption(l.t("贴图", "Texture")))
                .child(colors)
                .child(
                    row()
                        .child(b(Tool::Paint, l.t("绘制", "Paint")))
                        .child(b(Tool::Erase, l.t("擦除", "Erase"))),
                )
                .child(button("RGBA", ed.channel == 0, Action::Channel(0), cx))
                .child(
                    row().children(["R", "G", "B", "A"].into_iter().enumerate().map(|(i, t)| {
                        button(
                            t,
                            ed.channel == i as u32 + 1,
                            Action::Channel(i as u32 + 1),
                            cx,
                        )
                    })),
                );
        }
        Content::Scene { building, .. } => {
            side = side.child(scene_controls::controls(ed, outline, edit, l, cx));
            if ed.show_building
                && !ed.white_model
                && building
                    .as_ref()
                    .is_some_and(|v| v.parts.iter().any(|p| p.facade.is_some()))
            {
                side = side.child(light_controls::controls(ed, clock, l, cx))
            }
        }
        Content::Mesh(v) => {
            side = side
                .child(caption(l.t("着色模式", "Shading")))
                .child(
                    row()
                        .child(button(
                            l.t("精细", "Detailed"),
                            !ed.white_model,
                            Action::Display(false),
                            cx,
                        ))
                        .child(button(
                            l.t("白模", "White"),
                            ed.white_model,
                            Action::Display(true),
                            cx,
                        )),
                )
                .child(caption(format!(
                    "{} {}",
                    v.len() / 3,
                    l.t("个三角面", "triangles")
                )))
                .child(caption(format!(
                    "{} {} · {} {}",
                    v.parts
                        .iter()
                        .filter(|p| p.texture.is_some() || p.facade.is_some())
                        .count(),
                    l.t("贴图网格", "textured meshes"),
                    v.colored,
                    l.t("调色网格", "tinted meshes")
                )))
                .when(
                    !ed.white_model && v.parts.iter().any(|p| p.facade.is_some()),
                    |d| d.child(light_controls::controls(ed, clock, l, cx)),
                )
        }
    }
    if matches!(ed.doc.content, Content::Texture(_) | Content::Height { .. }) {
        for (id, text, n, dec, inc) in [
            (
                0,
                l.t("半径", "Radius"),
                ed.radius,
                Action::Radius(-1),
                Action::Radius(1),
            ),
            (
                1,
                l.t("强度", "Strength"),
                ed.power,
                Action::Strength(-1),
                Action::Strength(1),
            ),
        ] {
            if ed.tool == Tool::Flatten
                || (ed.doc.lot.is_some() && id == 1)
                || (ed.map().is_some() && (ed.map_tab != 4 || (ed.tool == Tool::Erase && id == 1)))
            {
                continue;
            }
            side = side.child(
                row()
                    .id(("adjust", id as usize))
                    .justify_between()
                    .child(caption(text))
                    .child(
                        row()
                            .child(button("−", false, dec, cx))
                            .child(if ed.map().is_some() && id == 0 {
                                format!("{:.0} m", n as f32 * ed.doc.extent / ed.doc.size[0] as f32)
                            } else if ed.map().is_some() && ed.tool == Tool::Paint {
                                format!("{:.0}%", n as f32 * 100. / 16.)
                            } else {
                                format!("{n}")
                            })
                            .child(button("+", false, inc, cx)),
                    ),
            );
        }
    }
    side.id("editor-tools").overflow_y_scroll()
}
impl Studio {
    fn editor_view(&self, cx: &Context<Self>) -> Div {
        let p = *cx.global::<Palette>();
        if self.project_terrain && (self.loading || self.editor.is_none() && self.failed.is_some())
        {
            return self.pending_terrain_view(p, cx);
        }
        let l = self.language;
        let mut bar = row()
            .h(px(40.))
            .border_b_1()
            .border_color(rgb(p.line))
            .flex_none()
            .px_3()
            .bg(rgb(p.surface))
            .child(button(
                l.t("打开", "Open"),
                false,
                Action::Open(Open::Auto),
                cx,
            ));
        if let Some(ed) = &self.editor {
            use gpui_component::{Icon, IconName, tooltip::Tooltip};
            let mut history = row().gap_0();
            for (id, name, icon, enabled, action) in [
                (
                    "undo-view",
                    l.t("撤销  ·  Ctrl Z", "Undo  ·  Ctrl Z"),
                    IconName::Undo2,
                    ed.can_undo(),
                    Action::Undo,
                ),
                (
                    "redo-view",
                    l.t("重做  ·  Ctrl Y", "Redo  ·  Ctrl Y"),
                    IconName::Redo2,
                    ed.can_redo(),
                    Action::Redo,
                ),
            ] {
                history = history.child(
                    div()
                        .id(id)
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .size(px(28.))
                        .child(Icon::new(icon).size(px(15.)))
                        .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
                        .when(!enabled, |d| d.opacity(0.35))
                        .when(enabled, |d| {
                            d.cursor_pointer()
                                .hover(move |a| a.bg(rgb(p.hover)))
                                .on_click(cx.listener(move |s, _, w, cx| s.action(action, w, cx)))
                        }),
                )
            }
            bar = bar
                .child(history)
                .child(div().w(px(1.)).h(px(16.)).bg(rgb(p.line)));
            if let Some(link) = self.map_settings_link(cx) {
                bar = bar.child(link);
            }
            if ed.doc.project() {
                bar = bar.child(button(
                    l.t("保存项目", "Save project"),
                    true,
                    Action::Save(false),
                    cx,
                ))
            }
            if !matches!(ed.doc.content, Content::Mesh(_)) {
                bar = bar.child(button(
                    l.t("导出副本", "Export copy"),
                    false,
                    Action::Save(true),
                    cx,
                ))
            }
            let (icon, hint) = if self.focus_view {
                (
                    IconName::Minimize,
                    l.t("还原面板  ·  Shift F12", "Restore panels  ·  Shift F12"),
                )
            } else {
                (
                    IconName::Maximize,
                    l.t("专注视口  ·  Shift F12", "Focus viewport  ·  Shift F12"),
                )
            };
            bar = bar.child(div().flex_1().min_w_0()).child(
                div()
                    .id("focus-viewport")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(28.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(self.focus_view, |d| {
                        d.bg(rgb(p.active)).text_color(rgb(p.brand))
                    })
                    .hover(move |d| d.bg(rgb(p.hover)))
                    .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
                    .on_click(cx.listener(|s, _, w, cx| s.action(Action::FocusView, w, cx)))
                    .child(Icon::new(icon).size(px(16.))),
            )
        }
        let mut body = div().flex().flex_1().min_h_0();
        if let Some(package) = &self.package
            && (!self.focus_view || self.editor.is_none())
        {
            let file = package.file.clone();
            let count = file.entries().len();
            let this = cx.weak_entity();
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(260.))
                    .bg(rgb(p.side))
                    .flex_none()
                    .p_3()
                    .gap_2()
                    .child(package.name.clone())
                    .child(caption(format!("{count} {}", l.t("个资源", "resources"))))
                    .child(
                        uniform_list("resources", count, move |range, _, _| {
                            range
                                .map(|i| {
                                    let entry = &file.entries()[i];
                                    let this = this.clone();
                                    div()
                                        .id(("entry", i))
                                        .h(px(30.))
                                        .flex()
                                        .items_center()
                                        .text_size(px(12.))
                                        .cursor_pointer()
                                        .hover(move |d| d.bg(rgb(p.hover)))
                                        .child(entry.id.to_string())
                                        .on_click(move |_, w, cx| {
                                            let _ = this.update(cx, |s, cx| {
                                                s.action(Action::Load(i), w, cx)
                                            });
                                        })
                                })
                                .collect()
                        })
                        .flex_1(),
                    ),
            );
        }
        let mut status = l
            .t(
                "选择 package.json 打开已有地图项目",
                "Select package.json to open a saved map",
            )
            .to_owned();
        if let Some(ed) = &self.editor {
            status = format!(
                "{}{}    {}    {:.0}%     {}",
                if ed.changed() { "● " } else { "" },
                ed.doc.name,
                match &ed.doc.content {
                    Content::Mesh(_) => if ed.white_model {
                        l.t("白模", "White model")
                    } else {
                        l.t("精细", "Detailed")
                    }
                    .to_owned(),
                    Content::Scene { units, .. } =>
                        format!("{} {}", units.len(), l.t("场景对象", "objects")),
                    _ => format!("{} × {}", ed.doc.size[0], ed.doc.size[1]),
                },
                ed.camera.zoom * 100.,
                if matches!(ed.doc.content, Content::Mesh(_) | Content::Scene { .. }) {
                    l.t(
                        "滚轮缩放 · 中键平移 · 右键旋转",
                        "Wheel to zoom · Middle to pan · Right to orbit",
                    )
                } else if ed.map().is_some() {
                    l.t(
                        "滚轮缩放 · 右键平移 · 中键旋转 · 左键编辑",
                        "Wheel to zoom · Right to pan · Middle to orbit · Left to edit",
                    )
                } else {
                    l.t(
                        "滚轮缩放 · 中键平移 · 左键编辑",
                        "Wheel to zoom · Middle to pan · Left to edit",
                    )
                }
            );
            let this = cx.weak_entity();
            let viewport = div()
                .id("viewport")
                .flex_1()
                .min_w_0()
                .h_full()
                .cursor_crosshair()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, e: &MouseDownEvent, _, cx| {
                        if s.navigation_drag.is_none() {
                            s.pointer(e.position, true, cx)
                        }
                    }),
                )
                .on_mouse_down(MouseButton::Middle, cx.listener(Self::camera_down))
                .on_mouse_down(MouseButton::Right, cx.listener(Self::camera_down))
                .on_mouse_up(MouseButton::Middle, cx.listener(Self::camera_up))
                .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::camera_up))
                .on_mouse_up(MouseButton::Right, cx.listener(Self::camera_up))
                .on_mouse_up_out(MouseButton::Right, cx.listener(Self::camera_up))
                .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                    if s.camera_move(e, cx) {
                        return;
                    }
                    if e.pressed_button != Some(MouseButton::Left) && s.drag.take().is_some() {
                        if let Some(ed) = s.editor.as_mut() {
                            ed.finish()
                        }
                    }
                    s.pointer(e.position, false, cx)
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(Self::end_drag))
                .on_mouse_up_out(MouseButton::Left, cx.listener(Self::end_drag))
                .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                    if let Some(ed) = s.editor.as_mut() {
                        let size =
                            Vec2::new(s.bounds.size.width.into(), s.bounds.size.height.into());
                        let ndc = (xy(e.position) - xy(s.bounds.origin)) / size
                            * Vec2::new(2., -2.)
                            + Vec2::new(-1., 1.);
                        ed.camera
                            .zoom_at(ndc, e.delta.pixel_delta(px(40.)).y.into());
                        if ed.tool == Tool::Route {
                            ed.geometry_dirty = true
                        }
                        cx.notify()
                    }
                }))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, cx| {
                            let _ = this.update(cx, |s, cx| {
                                if s.failed.is_none() || s.viewport.is_some() {
                                    if let Err(e) = s.paint(bounds, window) {
                                        s.failed = Some(e.to_string());
                                        s.viewport = None;
                                        if s.smoke {
                                            eprintln!("viewport failed: {e}");
                                            window.defer(cx, |w, _| w.remove_window());
                                        }
                                        window.defer(cx, |w, _| w.refresh());
                                    } else if s.smoke && !s.shell_test {
                                        s.smoke_frames += 1;
                                        if s.smoke_frames == 1 {
                                            eprintln!("OpenSCP viewport ready");
                                            let view = cx.weak_entity();
                                            window.defer(cx, move |w, cx| {
                                                let _ = view.update(cx, |s, cx| {
                                                    if s.editor.as_ref().is_some_and(|ed| {
                                                        matches!(
                                                            &ed.doc.content,
                                                            Content::Height {
                                                                project: Some(_),
                                                                ..
                                                            }
                                                        )
                                                    }) {
                                                        s.action(
                                                            Action::Select(Tool::Route),
                                                            w,
                                                            cx,
                                                        );
                                                        eprintln!("OpenSCP route controls ready");
                                                    }
                                                    s.action(Action::Language, w, cx)
                                                });
                                            });
                                        } else {
                                            eprintln!("OpenSCP {}", s.language.t("视图", "View"));
                                            s.viewport = None;
                                            window.defer(cx, |w, _| w.remove_window());
                                        }
                                    }
                                }
                            });
                        },
                    )
                    .size_full(),
                );
            if self.project_terrain && ed.map().is_some() {
                return self.terrain_workbench(ed, viewport, p, cx);
            }
            body = body.child(viewport).when(!self.focus_view, |body| {
                body.child(
                    div()
                        .id("tool-scroll")
                        .bg(rgb(p.surface))
                        .overflow_y_scroll()
                        .h_full()
                        .flex_none()
                        .child(tools(
                            ed,
                            &self.preview_clock,
                            &self.outline,
                            self.coordinate.as_ref(),
                            l,
                            cx,
                        )),
                )
            });
        } else if self.busy {
            body = body.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(l.t("正在处理…", "Working…")),
            );
        } else if self.package.is_some() {
            body = body.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(l.t("选择 RW4 模型或贴图资源", "Select an RW4 model or texture")),
            );
        } else {
            let mut start = div()
                .w(px(560.))
                .flex()
                .flex_col()
                .gap_4()
                .child(caption(l.t("原生编辑器", "Native editor")))
                .child(
                    div()
                        .text_size(px(24.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(l.t("打开项目或资源", "Open a project or resource")),
                )
                .child(caption(
                    "package.json   /   .package   /   .rw4   /   .png   /   asset.lot.json",
                ));
            for (id, action, title, info) in [
                (
                    0,
                    Action::Open(Open::Auto),
                    l.t("浏览文件", "Browse files"),
                    l.t(
                        "地图项目、资源包、模型与场景",
                        "Maps, packages, models and scenes",
                    ),
                ),
                (
                    1,
                    Action::Open(Open::Height),
                    l.t("导入高度图", "Import heightmap"),
                    l.t(
                        "灰度 PNG，保留 16 位精度",
                        "Grayscale PNG with 16-bit precision",
                    ),
                ),
                (
                    2,
                    Action::Open(Open::Texture),
                    l.t("导入贴图", "Import texture"),
                    l.t(
                        "RGBA 绘制与独立通道",
                        "RGBA painting and individual channels",
                    ),
                ),
            ] {
                start = start.child(
                    row()
                        .id(("open", id as usize))
                        .justify_between()
                        .rounded_md()
                        .p_4()
                        .cursor_pointer()
                        .bg(rgb(p.surface))
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .child(title)
                        .child(caption(info))
                        .child("→")
                        .on_click(cx.listener(move |s, _, w, cx| s.action(action, w, cx))),
                );
            }
            body = body.child(
                div().flex().items_center().justify_center().flex_1().child(
                    start.child(
                        row()
                            .child(button(
                                l.t("新建地形", "New terrain"),
                                true,
                                Action::New(true),
                                cx,
                            ))
                            .child(button(
                                l.t("新建贴图", "New texture"),
                                false,
                                Action::New(false),
                                cx,
                            )),
                    ),
                ),
            );
        }
        if self.busy {
            status = l.t("正在处理…", "Working…").into()
        }
        if self.saved {
            status = format!("{}   {status}", l.t("已写入", "Written"))
        }
        if let Some(error) = &self.failed {
            let message = match error.as_str() {
                "input.size" | "texture.size" | "map.terrain.invalidImageDimensions" => l.t(
                    "文件过大或尺寸不支持，高度图须为正方形，最长边 8192 像素",
                    "Unsupported size. Heightmaps must be square. Maximum dimension is 8192 px.",
                ),
                "lot.invalid" | "lot.file" | "lot.mask" | "lot.incomplete" => l.t(
                    "Lot 配置或遮罩缺失、无效或过大。",
                    "Missing, invalid or oversized Lot metadata or mask.",
                ),
                "lot.project" | "lot.scene" => l.t(
                    "项目或场景不支持地面编辑。",
                    "This project or scene does not support Lot editing.",
                ),
                "lot.changed" => l.t(
                    "Lot 文件已在外部修改，请重新加载。",
                    "Lot files changed externally. Reload to continue.",
                ),
                "lot.rollback" => l.t(
                    "无法恢复原文件，请检查地面文件后重试。",
                    "Could not restore all files. Check the Lot files before retrying.",
                ),
                "input.unsupported" => l.t(
                    "暂不支持预览该资源",
                    "Preview unavailable for this resource",
                ),
                "viewport.adapter" | "viewport.surface" | "viewport.window" => l.t(
                    "无法创建 DirectX 12 视口",
                    "Could not create a DirectX 12 viewport",
                ),
                "viewport.windows" => l.t("此视口需要 Windows", "This viewport requires Windows"),
                "scene.changed" | "mapEditor.projectChanged" => l.t(
                    "项目文件已变化，请重新打开项目",
                    "Project files changed. Reopen the project.",
                ),
                "mapEditor.heightMismatch" => l.t(
                    "高度图回读不一致，项目未更新",
                    "Heightmap verification failed. Project unchanged.",
                ),
                "mapEditor.notMap" => l.t(
                    "请选择已有地图项目的 package.json",
                    "Choose package.json from a saved map project",
                ),
                "mapEditor.invalidGreatWork" => l.t(
                    "请在城内陆地选择未被其他伟大工程使用的点位。",
                    "Choose a distinct Great Work site on land inside the CityBox.",
                ),
                "mapEditor.greatWorkAccess" => l.t(
                    "工程无法接入高速，请移到靠近地面高速的连续陆地上。",
                    "Move the site onto land with a clear connection to a ground highway.",
                ),
                "mapEditor.invalidRoute" => l.t(
                    "路线无效，请检查控制点位置、高度及数量。",
                    "Invalid route. Check control point positions, elevation and count.",
                ),
                "scene.empty" | "scene.units" => {
                    l.t("场景没有可移动的单元", "No movable units in this scene")
                }
                "scene.writes" | "scene.bin" | "scene.matrix" => {
                    l.t("场景编辑数据无效", "Invalid scene editing data")
                }
                "startup.worker" => l.t(
                    "无法准备文件或图形设备，请重新打开。",
                    "Could not prepare the file or graphics device. Reopen to retry.",
                ),
                "output.type" => l.t(
                    "场景副本请使用 .json，图像请使用 .png",
                    "Use .json for scenes and .png for images",
                ),
                _ => l.t("操作失败", "Operation failed"),
            };
            status = format!("{message}   ·   {error}");
            if self.smoke {
                eprintln!("{status}")
            }
        }
        div()
            .w_full()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(p.bg))
            .text_color(rgb(p.ink))
            .text_size(px(14.))
            .child(bar)
            .when_some(
                self.editor.as_ref().filter(|v| {
                    v.doc.lot.is_none() && matches!(v.doc.content, Content::Texture(_))
                }),
                |d, ed| d.child(self.raster_controls(ed, cx)),
            )
            .child(body)
            .child(
                row()
                    .px_4()
                    .h(px(34.))
                    .flex_none()
                    .bg(rgb(p.side))
                    .text_size(px(12.))
                    .text_color(rgb(if self.failed.is_some() {
                        p.danger
                    } else {
                        p.muted
                    }))
                    .min_w_0()
                    .child(div().flex_1().min_w_0().truncate().child(status)),
            )
    }
}

impl Studio {
    fn editor_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.coordinate.is_some() {
            if e.keystroke.key == "escape" {
                self.coordinate = None;
                self.focus.focus(w);
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if !(e.keystroke.key == "s"
                && (e.keystroke.modifiers.control || e.keystroke.modifiers.platform))
            {
                return;
            }
        }
        if !e.keystroke.modifiers.control && !e.keystroke.modifiers.platform {
            if let Some(ed) = self.editor.as_ref() {
                let key = e.keystroke.key.as_str();
                if matches!(key, "m" | "n") && ed.tool == Tool::Route && ed.map().is_some() {
                    if let Some(ed) = self.editor.as_mut() {
                        map_palette::adjust_lift(ed, if key == "m" { 6. } else { -6. });
                        cx.stop_propagation();
                        cx.notify();
                    }
                    return;
                }
                let command = match key {
                    "p" if ed.doc.has_models() => Action::Perspective(!ed.camera.perspective),
                    "w" if ed.doc.has_models() => Action::Display(!ed.white_model),
                    "f12" if e.keystroke.modifiers.shift => Action::FocusView,
                    "escape" if self.focus_view => Action::FocusView,
                    "f" => Action::Fit,
                    "[" => Action::Radius(-2),
                    "]" => Action::Radius(2),
                    "b" if ed.doc.lot.is_some() => Action::Select(Tool::Paint),
                    "e" if ed.map().is_some() => Action::MapBrush(None),
                    "b" if ed.map().is_some() => {
                        Action::MapBrush(Some(ed.map().unwrap().field_layer()))
                    }
                    "e" if ed.doc.lot.is_some() => Action::Select(Tool::Erase),
                    "i" if ed.doc.lot.is_some()
                        || matches!(ed.doc.content, Content::Height { .. }) =>
                    {
                        Action::Select(Tool::Sample)
                    }
                    "1" | "2" | "3" | "4" if ed.doc.lot.is_some() => Action::Lot(
                        crate::edit::LotAction::Use(usize::from(key.as_bytes()[0] - b'1')),
                    ),
                    _ => return,
                };
                self.action(command, w, cx);
                cx.stop_propagation();
            }
            return;
        }
        let action = match e.keystroke.key.as_str() {
            "o" => Action::Open(Open::Auto),
            "s" => Action::Save(false),
            "y" => Action::Redo,
            "z" if e.keystroke.modifiers.shift => Action::Redo,
            "z" => Action::Undo,
            _ => return,
        };
        cx.stop_propagation();
        self.action(action, w, cx)
    }
}

#[path = "ui/route_controls.rs"]
mod route_controls;
mod shell;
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
    Select(Tool),
    Radius(i32),
    Strength(i32),
    Ink([u8; 4]),
    Channel(u32),
    Route(crate::edit::RouteAction),
    Nudge(Vec3),
    CycleUnit(i32),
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
    viewport: Option<Viewport>,
    editor: Option<Editor>,
    package: Option<Package>,
    bounds: Bounds<Pixels>,
    drag: Option<Vec2>,
    busy: bool,
    failed: Option<String>,
    saved: bool,
    discard: bool,
    smoke: bool,
    smoke_frames: u8,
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
            viewport: None,
            editor: None,
            package: None,
            bounds: Default::default(),
            drag: None,
            busy: false,
            failed: None,
            saved: false,
            discard: false,
            smoke_frames: 0,
            smoke: cfg!(debug_assertions) && std::env::var_os("OPENSCP_DESKTOP_SMOKE").is_some(),
        }
    }
    fn changed(&self) -> bool {
        self.editor.as_ref().is_some_and(Editor::changed)
    }
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.busy || self.shell.working {
            return false;
        }
        if (self.changed() || self.shell.text_changed(cx) || self.shell.other_changed(cx))
            && !self.discard
        {
            self.confirm(Action::Close, window, cx);
            return false;
        }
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
                    s.action(action, w, cx);
                    s.discard = false
                });
            }
        })
        .detach()
    }
    pub fn load(&mut self, path: PathBuf, mode: Open, cx: &mut Context<Self>) {
        self.request(false, move || document::open(&path, mode), cx)
    }
    fn request(
        &mut self,
        keep: bool,
        op: impl FnOnce() -> anyhow::Result<Loaded> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        self.failed = None;
        self.saved = false;
        cx.notify();
        let need_gpu = self.gpu.is_none();
        let task = cx.background_executor().spawn(async move {
            let result = op()?;
            let gpu = if need_gpu && matches!(result, Loaded::Doc(_)) {
                Some(Gpu::new().await?)
            } else {
                None
            };
            Ok::<_, anyhow::Error>((result, gpu))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok((loaded, gpu)) => {
                        if let Some(gpu) = gpu {
                            s.gpu = Some(gpu)
                        }
                        s.navigate(Page::Editor, cx);
                        s.viewport = None;
                        s.drag = None;
                        s.editor = None;
                        if !keep {
                            s.package = None
                        }
                        match loaded {
                            Loaded::Doc(doc) => s.editor = Some(Editor::new(doc)),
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
        if self.busy {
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
                let dialog = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(l.t("打开文件", "Open file").into()),
                });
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
                let path = cx
                    .prompt_for_new_path(&std::env::current_dir().unwrap_or_default(), Some(name));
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
                    Action::Undo => ed.history(false),
                    Action::Redo => ed.history(true),
                    Action::Fit => {
                        if ed.tool == Tool::Route {
                            ed.geometry_dirty = true
                        }
                        ed.camera = Camera::default();
                        ed.tool = Tool::Pan;
                        ed.cursor = None
                    }
                    Action::Route(cmd) => {
                        if let Err(e) = ed.route_action(cmd) {
                            self.failed = Some(e)
                        }
                    }
                    Action::Select(t) => {
                        if ed.tool == Tool::Route || t == Tool::Route {
                            ed.geometry_dirty = true
                        }
                        if t.brush() || matches!(t, Tool::Move | Tool::Route) {
                            ed.camera.pitch = 0.;
                            ed.camera.yaw = 0.
                        }
                        if t == Tool::Orbit && ed.camera.pitch == 0. {
                            ed.camera.pitch = 0.85;
                            ed.camera.yaw = 0.5
                        }
                        ed.tool = t;
                    }
                    Action::Radius(v) => ed.radius = (ed.radius as i32 + v).clamp(1, 256) as u32,
                    Action::Strength(v) => ed.power = (ed.power as i32 + v).clamp(1, 16) as u32,
                    Action::Ink(rgba) => {
                        ed.color = rgba;
                        ed.tool = Tool::Paint
                    }
                    Action::Channel(c) => ed.channel = c,
                    Action::CycleUnit(direction) => ed.cycle_unit(direction),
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
        let prev = if down { ndc } else { self.drag.unwrap_or(ndc) };
        if down {
            ed.finish();
            self.drag = Some(ndc)
        }
        if ed.tool.brush() {
            ed.cursor = Some(ed.pick(ndc, view))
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
            Tool::Orbit => {
                ed.camera.yaw += delta.x * 2.;
                ed.camera.pitch = (ed.camera.pitch + delta.y * 2.).clamp(0., 1.48)
            }
            Tool::Route => {
                if let Err(e) = ed.route_pointer(ndc, view, down) {
                    self.failed = Some(e)
                }
            }
            Tool::Move if down => ed.select(ndc, view),
            Tool::Move => ed.translate(
                (delta * view / (2. * ed.camera.zoom * view.min_element()) * ed.doc.extent)
                    .extend(0.),
            ),
            _ => ed.line(ed.pick(prev, view), ed.pick(ndc, view)),
        }
        self.drag = Some(ndc);
        self.saved = false;
        cx.notify()
    }
    fn end_drag(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        if let Some(ed) = self.editor.as_mut() {
            ed.finish()
        }
        cx.notify()
    }
    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window) -> anyhow::Result<()> {
        self.bounds = bounds;
        let Some(ed) = self.editor.as_mut() else {
            return Ok(());
        };
        if self.viewport.is_none() {
            ed.dirty = Some(crate::edit::Rect::full(ed.doc.size));
            ed.geometry_dirty = true;
            self.viewport = Some(Viewport::new(window, self.gpu.clone().unwrap(), ed)?)
        }
        self.viewport.as_mut().unwrap().draw(bounds, window, ed)?;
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
        .text_size(px(13.))
        .text_color(rgb(if active { 0xffffff } else { p.ink }))
        .bg(rgb(if active { p.primary } else { p.hover }))
        .hover(move |s| s.bg(rgb(if active { p.brand } else { p.active })))
        .on_click(cx.listener(move |s, _, w, cx| s.action(action, w, cx)))
        .child(label)
}
fn caption(text: impl Into<SharedString>) -> Div {
    div().text_size(px(12.)).opacity(0.76).child(text.into())
}
fn row() -> Div {
    div().flex().items_center().gap_2()
}
fn tools(ed: &Editor, l: Locale, cx: &Context<Studio>) -> Stateful<Div> {
    let p = *cx.global::<Palette>();
    let mut side = div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .w(px(220.))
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
    match &ed.doc.content {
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
                .child(b(Tool::Level, l.t("平整", "Level")));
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
        Content::Scene { units, .. } => {
            side = side
                .child(caption(format!(
                    "{} {}",
                    units.len(),
                    l.t("个场景标记", "scene markers")
                )))
                .child(b(Tool::Move, l.t("选择并移动", "Select and move")))
                .child(
                    row()
                        .child(button(
                            l.t("上一个", "Previous"),
                            false,
                            Action::CycleUnit(-1),
                            cx,
                        ))
                        .child(button(
                            l.t("下一个", "Next"),
                            false,
                            Action::CycleUnit(1),
                            cx,
                        )),
                );
            if let Some(i) = ed.selected {
                let u = &units[i];
                side = side
                    .child(caption(format!("#{}   {}", u.index, u.family)))
                    .child(caption(format!(
                        "{:.2}  {:.2}  {:.2}",
                        u.position.x, u.position.y, u.position.z
                    )))
                    .children([("X", Vec3::X), ("Y", Vec3::Y), ("Z", Vec3::Z)].map(
                        |(label, axis)| {
                            row()
                                .child(button(
                                    format!("{label} −"),
                                    false,
                                    Action::Nudge(axis * -0.5),
                                    cx,
                                ))
                                .child(button(
                                    format!("{label} +"),
                                    false,
                                    Action::Nudge(axis * 0.5),
                                    cx,
                                ))
                        },
                    ))
            }
        }
        Content::Mesh(v) => {
            side = side
                .child(caption(format!(
                    "{} {}",
                    v.len() / 3,
                    l.t("个三角面", "triangles")
                )))
                .child(caption(format!(
                    "{} {} · {} {}",
                    v.parts.iter().filter(|p| p.texture.is_some()).count(),
                    l.t("贴图网格", "textured meshes"),
                    v.colored,
                    l.t("调色网格", "tinted meshes")
                )))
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
            side = side.child(
                row()
                    .id(("adjust", id as usize))
                    .justify_between()
                    .child(caption(text))
                    .child(
                        row()
                            .child(button("−", false, dec, cx))
                            .child(format!("{n}"))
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
        let l = self.language;
        let mut bar = row()
            .h(px(40.))
            .flex_none()
            .px_4()
            .bg(rgb(p.surface))
            .child(button(
                l.t("打开", "Open"),
                false,
                Action::Open(Open::Auto),
                cx,
            ));
        if let Some(ed) = &self.editor {
            bar = bar
                .child(button(l.t("撤销", "Undo"), ed.can_undo(), Action::Undo, cx))
                .child(button(l.t("重做", "Redo"), ed.can_redo(), Action::Redo, cx));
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
        }
        let mut body = div().flex().flex_1().min_h_0();
        if let Some(package) = &self.package {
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
                "{}{}    {} × {}    {:.0}%     {}",
                if ed.changed() { "● " } else { "" },
                ed.doc.name,
                ed.doc.size[0],
                ed.doc.size[1],
                ed.camera.zoom * 100.,
                l.t("滚轮缩放 · 拖动操作", "Scroll to zoom · Drag to edit")
            );
            let this = cx.weak_entity();
            body = body
                .child(
                    div()
                        .id("viewport")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .cursor_crosshair()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, e: &MouseDownEvent, _, cx| {
                                s.pointer(e.position, true, cx)
                            }),
                        )
                        .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                            if e.pressed_button != Some(MouseButton::Left)
                                && s.drag.take().is_some()
                            {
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
                                let size = Vec2::new(
                                    s.bounds.size.width.into(),
                                    s.bounds.size.height.into(),
                                );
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
                                            } else if s.smoke {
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
                                                                eprintln!(
                                                                    "OpenSCP route controls ready"
                                                                );
                                                            }
                                                            s.action(Action::Language, w, cx)
                                                        });
                                                    });
                                                } else {
                                                    eprintln!(
                                                        "OpenSCP {}",
                                                        s.language.t("视图", "View")
                                                    );
                                                    s.viewport = None;
                                                    window.defer(cx, |w, _| w.remove_window());
                                                }
                                            }
                                        }
                                    });
                                },
                            )
                            .size_full(),
                        ),
                )
                .child(
                    div()
                        .id("tool-scroll")
                        .bg(rgb(p.surface))
                        .overflow_y_scroll()
                        .h_full()
                        .flex_none()
                        .child(tools(ed, l, cx)),
                );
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
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if !e.keystroke.modifiers.control && !e.keystroke.modifiers.platform {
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
                s.action(action, w, cx)
            }))
            .child(bar)
            .when_some(
                self.editor
                    .as_ref()
                    .filter(|v| matches!(v.doc.content, Content::Texture(_))),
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
                    .child(status),
            )
    }
}

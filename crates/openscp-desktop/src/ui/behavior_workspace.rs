//! AssetSourceTree, SceneWorkbenchLayout and the package.json landing page.
use super::*;

pub(in super::super) fn title(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let data = &b.draft.data;
    let path = data["assetPath"]
        .as_str()
        .or_else(|| data["nativeLotm"].as_str())
        .unwrap_or_default();
    let key = if b.assets.native.is_some() || data["source"] == "native" {
        l.t("游戏资源", "Game resource")
    } else if path.is_empty() {
        l.t("未加载资产", "No asset loaded")
    } else {
        l.t("外部模型", "External model")
    };
    let text = if path.is_empty() {
        l.t("资产 Mod 工作台", "Asset Mod workbench")
    } else {
        path.rsplit('/').next().unwrap_or(path)
    };
    let mut body = row()
        .flex_1()
        .min_w(px(if l.0 { 216. } else { 159. }))
        .gap_1()
        .child(
            muted(p, key)
                .flex_none()
                .whitespace_nowrap()
                .px_1()
                .py_1()
                .rounded(crate::ui::control_radius())
                .border_1()
                .border_color(rgb(p.line)),
        )
        .child(heading(text.to_owned()).flex_1().min_w_0().truncate());
    if !b.assets.child && !array(&data["nearbyDraft"]).is_empty() {
        body = body.child(
            ctl(
                "asset-attached-annex",
                l.t("附属建筑", "Annexes"),
                false,
                cx,
                |s, _, cx| s.edit_behavior(cx, |b, _| b.assets.section = Section::Annex),
            )
            .debug_selector(|| "asset-attached-annex".into()),
        );
    }
    if !b.assets.child
        && array(&data["lodModels"]).is_empty()
        && array(&data["nearbyDraft"]).is_empty()
    {
        body = body.child(tgi("tgi-top", p, cx))
    }
    body
}
fn tgi(id: &'static str, p: Palette, cx: &Context<Studio>) -> impl IntoElement {
    ctl(
        id,
        p.language.t("#  TGI 解析", "#  Parse TGI"),
        false,
        cx,
        |s, w, cx| tgi::begin(s, w, cx, None),
    )
    .debug_selector(move || id.into())
}
fn button(
    id: &'static str,
    title: &'static str,
    section: Section,
    b: &Behaviors,
    p: Palette,
    cx: &Context<Studio>,
) -> impl IntoElement {
    item(id, b.assets.section == section, cx, move |s, w, cx| {
        s.edit_behavior(cx, |b, _| {
            b.assets.section = section;
            if let Some(key) = match section {
                Section::Properties => Some(INFO),
                Section::Logic => Some(CORE),
                _ => None,
            } {
                b.draft.selected = nodes(&b.draft.data)
                    .iter()
                    .find(|n| n["kind"] == key)
                    .map(super::id)
                    .unwrap_or_default()
                    .to_string();
            }
        });
        if let Some(b) = s.shell.flow.behavior.as_mut()
            && b.assets.section == section
        {
            b.assets.manifest.enter(section, w, cx);
        }
    })
    .debug_selector(move || id.into())
    .text_size(px(12.))
    .text_color(rgb(if b.assets.section == section {
        p.primary
    } else {
        p.muted
    }))
    .gap_2()
    .child(match section {
        Section::Summary => asset_icon("ListChecks", 13.),
        Section::Basic => asset_icon("FileText", 13.),
        Section::Menu => gpui_component::Icon::new(gpui_component::IconName::Menu).size(px(13.)),
        Section::Panels => asset_icon("LayoutDashboard", 13.),
        Section::Properties => asset_icon("CircleUserRound", 13.),
        Section::Logic => asset_icon("Gauge", 13.),
        Section::Dependencies => asset_icon("GitBranch", 13.),
        Section::Advanced => asset_icon("Braces", 13.),
        Section::Paths => asset_icon("Route", 13.),
        _ => asset_icon("Map", 13.),
    })
    .child(title)
}
use source::files;
fn empty(p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let art = canvas(
        |_, _, _| (),
        move |area, _, w, _| {
            let width: f32 = area.size.width.into();
            let height: f32 = area.size.height.into();
            let line = |x: f32, y: f32| area.origin + point(px(x), px(y));
            let mut grid = gpui::PathBuilder::stroke(px(0.6));
            for i in -10..=10 {
                let x = i as f32 * width / 20.;
                grid.move_to(line(width * 0.5 + x * 0.47, 0.));
                grid.line_to(line(width * 0.5 + x * 1.9, height));
            }
            for i in 1..=10 {
                let y = height * (i as f32 / 10.).powf(1.6);
                let dx = width * (0.23 + y / height * 0.72);
                grid.move_to(line(width * 0.5 - dx, y));
                grid.line_to(line(width * 0.5 + dx, y));
            }
            if let Ok(shape) = grid.build() {
                w.paint_path(shape, rgb(p.active))
            }
        },
    )
    .absolute()
    .bottom_0()
    .w_full()
    .h(relative(0.35));
    stack()
        .relative()
        .overflow_hidden()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_2()
        .child(art)
        .child(div().text_size(px(28.)).child("◇"))
        .child(heading(l.t("未加载模型", "No model loaded")))
        .child(muted(
            p,
            l.t(
                "选择 GLB/LOTM 模型文件，或输入 TGI 解析游戏资源。",
                "Choose a GLB/LOTM model or enter a TGI to open a game resource.",
            ),
        ))
        .child(
            row()
                .gap_2()
                .child(
                    ctl(
                        "asset-empty-import",
                        l.t("从文件树选择模型", "Select a model from the file tree"),
                        true,
                        cx,
                        |s, _, cx| s.asset_pick(Binding::Model(0), cx),
                    )
                    .debug_selector(|| "asset-empty-import".into()),
                )
                .child(tgi("tgi-empty", p, cx)),
        )
}
fn library(_s: &Studio, b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let active = match b.assets.section {
        Section::Model | Section::Material | Section::Schema | Section::Ground | Section::Parts => {
            b.assets.section
        }
        Section::Paths => Section::Parts,
        _ => Section::Scene,
    };
    let mut tabs = row()
        .id("asset-library-tabs")
        .flex_none()
        .min_w_0()
        .overflow_x_scroll()
        .border_b_1()
        .border_color(rgb(p.line));
    for (section, id, label) in [
        (Section::Scene, "asset-tree", l.t("组件树", "Components")),
        (Section::Parts, "asset-parts", l.t("组件库", "Library")),
        (Section::Model, "asset-model", l.t("地块", "Lot")),
        (
            Section::Ground,
            "asset-lotlib",
            l.t("Lot 绘制素材", "Lot drawings"),
        ),
        (Section::Material, "asset-material", l.t("材质槽", "Slots")),
        (Section::Schema, "asset-schema", "Schema"),
    ] {
        if section == Section::Material && b.draft.data["nativeBlender"] == true {
            continue;
        }
        tabs = tabs.child(
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex_none()
                .h(px(30.))
                .flex()
                .justify_center()
                .items_center()
                .px(px(2.))
                .text_size(px(10.5))
                .cursor_pointer().map(crate::ui::pressable)
                .gap(px(3.))
                .child(asset_icon(
                    match section {
                        Section::Scene => "List",
                        Section::Parts => "Boxes",
                        Section::Model => "Layers",
                        Section::Ground => "Map",
                        Section::Material => "Image",
                        _ => "CodeXml",
                    },
                    11.,
                ))
                .child(label)
                .when(section == active, |d| {
                    d.border_b_2().border_color(rgb(p.primary))
                })
                .on_click(cx.listener(move |s, _: &ClickEvent, w, cx| {
                    s.focus.focus(w);
                    if section == Section::Parts {
                        parts::activate(s, w, cx, 1);
                    } else {
                        s.edit_behavior(cx, |b, _| b.assets.section = section)
                    }
                })),
        );
    }
    let list = match b.assets.section {
        Section::Paths if paths::drawing(b) => "asset-path-drawing",
        Section::Paths => "asset-path-list",
        _ => "asset-outliner",
    };
    let mut outline = if b.assets.section == Section::Schema {
        stack().id(list).flex_1().min_h_0().overflow_hidden()
    } else {
        scroll(list)
    }.p_2().gap_1()
        .when(b.assets.section == Section::Paths, |v| v.py_1());
    #[cfg(any(test, all(feature = "shell-smoke", debug_assertions)))]
    if _s.smoke && b.assets.section == Section::Parts && b.assets.parts.kind == 2 {
        outline = outline
            .track_scroll(&_s.shell.tools.decal_scroll)
            .debug_selector(|| "studio-library-scroll".into());
    }
    let hint = l.t(
        "加载资产后这里显示组件与属性。",
        "Load an asset to see components and properties here.",
    );
    let mut inspector = stack()
        .flex_1()
        .p_2()
        .gap_2()
        .border_t_1()
        .border_color(rgb(p.line));
    let loaded = !b.base.revision.is_empty()
        || (b.assets.section == Section::Paths && !array(&b.draft.data["pathPointUnits"]).is_empty())
        || b.draft.data["pendingScene"].is_object()
        || b.draft.data["assetPath"].is_string();
    let subpage = matches!(
        b.assets.section,
        Section::Model
            | Section::Material
            | Section::Parts
            | Section::Ground
            | Section::Schema
            | Section::Paths
    );
    if subpage {
        if b.assets.section == Section::Paths {
            outline = outline.child(parts::view(b, p, cx).border_0().p_1().gap_2());
        } else if let Some(content) = page(b, p, cx) {
            outline = outline.child(content.border_0().p_1().gap_2());
        }
    } else if !loaded {
        outline = outline.child(muted(p, hint).text_center().mt_2());
    } else {
        outline = outline.child(inspector::outline(b, p, cx));
        if !b.base.revision.is_empty() {
            outline = outline.child(
                ctl(
                    "asset-scene",
                    l.t("编辑场景", "Edit scene"),
                    false,
                    cx,
                    |s, w, cx| {
                        if !s.flow_guard(cx)
                            && let Some(b) = s.shell.flow.behavior.as_ref()
                        {
                            let path = b.base.path.clone();
                            s.confirm_view(w, cx, move |s, cx| {
                                s.load(path, crate::document::Open::Auto, cx)
                            })
                        }
                    },
                )
                .debug_selector(|| "asset-scene".into()),
            );
            for (id, text, sec) in [
                ("asset-paths", l.t("路径规划", "Paths"), Section::Paths),
                (
                    "asset-ground",
                    l.t("绘制地面", "Paint ground"),
                    Section::Ground,
                ),
            ] {
                outline = outline.child(button(id, text, sec, b, p, cx));
            }
        }
    }
    if inspector::compact_paths(b) {
        return stack()
            .size_full()
            .overflow_hidden()
            .child(tabs)
            .child(outline)
            .child(inspector::view(b, p, cx));
    }
    if loaded {
        inspector = inspector::view(b, p, cx);
    } else {
        inspector = inspector.child(muted(p, hint).text_center().mt_2());
    }
    stack()
        .h_full()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .child(
            stack()
                .h(relative(b.assets.split.sizes[2]))
                .flex_none()
                .overflow_hidden()
                .child(tabs)
                .child(outline),
        )
        .child(divider(2, b, p, cx))
        .child(
            stack()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(inspector),
        )
}
pub(in super::super) fn scene(s: &Studio, b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let body = if let Some(sheet) = b.assets.tgi.as_ref() {
        tgi::view(sheet, p, cx)
    } else if b.assets.section == Section::Paths && !b.assets.render_available(b) {
        paths::board(b, p, cx)
    } else if !b.assets.render_available(b) {
        empty(p, cx)
    } else {
        scene_preview(b, s.editor_directory(), p, cx)
    };
    layout(s, b, body, p, cx)
}
pub(in super::super) fn summary(
    s: &Studio,
    b: &Behaviors,
    p: Palette,
    cx: &Context<Studio>,
    body: Option<Div>,
) -> Div {
    let l = p.language;
    let mut tabs = stack()
        .w(px(168.))
        .p_2()
        .border_r_1()
        .border_color(rgb(p.line));
    for (sec, id, text) in [
        (Section::Summary, "asset-summary", l.t("概览", "Overview")),
        (Section::Basic, "asset-basic", l.t("基础配置", "Basics")),
        (Section::Menu, "asset-menu", l.t("菜单", "Menu")),
        (
            Section::Panels,
            "asset-panels",
            l.t("建筑面板", "Building panel"),
        ),
        (
            Section::Properties,
            "asset-properties",
            l.t("建筑属性", "Building properties"),
        ),
        (Section::Logic, "asset-logic", l.t("行为", "Behaviors")),
        (
            Section::Dependencies,
            "asset-dependencies",
            l.t("依赖与资源", "Dependencies and resources"),
        ),
        (
            Section::Advanced,
            "asset-advanced",
            l.t("高级（JSON）", "Advanced (JSON)"),
        ),
    ] {
        tabs = tabs.child(button(id, text, sec, b, p, cx))
    }
    let mut center = scroll("asset-summary-body").p_3().gap_2();
    if let Some(content) = body {
        center = center.child(content)
    } else if let Some(doc) = s.shell.flow.doc.as_ref() {
        let current = b.assets.manifest.current(cx);
        let manifest = if current.is_object() {
            &current
        } else {
            &doc.metadata
        };
        if matches!(b.assets.section, Section::Basic | Section::Advanced) {
            center = center.child(b.assets.manifest.view(b.assets.section, p, cx));
        } else {
            center = center.child(summary::view(b, manifest, p, cx));
        }
    }
    let heading = row()
        .flex_none()
        .gap_2()
        .p_2()
        .border_b_1()
        .border_color(rgb(p.line))
        .child(
            heading(l.t("package.json 项目配置", "package.json configuration"))
                .flex_1()
                .truncate(),
        )
        .child(
            ctl(
                "asset-parts",
                l.t("组件库", "Library"),
                false,
                cx,
                |s, w, cx| parts::activate(s, w, cx, 1),
            )
            .debug_selector(|| "asset-parts".into()),
        )
        .child(ctl(
            "asset-return-scene",
            l.t("← 返回场景", "← Back to scene"),
            false,
            cx,
            |s, _, cx| s.edit_behavior(cx, |b, _| b.assets.section = Section::Scene),
        ))
        .child(
            ctl(
                "asset-save-config",
                l.t("保存配置", "Save configuration"),
                true,
                cx,
                |s, _, cx| s.save_flow(cx),
            )
            .debug_selector(|| "asset-save-config".into()),
        );
    let body = stack()
        .flex_1()
        .min_w_0()
        .child(heading)
        .child(div().flex().flex_1().min_h_0().child(tabs).child(center));
    // The component library and inspector belong to the scene. Let the
    // package form use that space without changing the saved scene splits.
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .child(stack().w(relative(0.17)).max_w(px(245.)).min_w_0().overflow_hidden()
            .child(files(s,b,p,cx)))
        .child(body)
}

/// SceneWorkbenchLayout.vue with hide-lower. Keep percentages when the window is resized.
pub(super) struct Split {
    pub(super) sizes: [f32; 3],
    bounds: std::sync::Arc<std::sync::Mutex<Bounds<Pixels>>>,
    dragging: Option<(usize, Point<Pixels>, f32)>,
    adjusted: bool,
}
impl Default for Split {
    fn default() -> Self {
        Self {
            sizes: [0.17, 0.26, 0.52],
            bounds: Default::default(),
            dragging: None,
            adjusted: false,
        }
    }
}
impl Split {
    fn resize(&mut self, pos: Point<Pixels>) {
        let Some((i, start, frac)) = self.dragging else {
            return;
        };
        let b = self.bounds.lock().unwrap().size;
        let d = pos - start;
        let (delta, span, max) = if i == 2 {
            (f32::from(d.y), f32::from(b.height) - 5., 1.)
        } else {
            (
                f32::from(d.x) * if i == 0 { 1. } else { -1. },
                f32::from(b.width) - 10.,
                1. - self.sizes[1 - i],
            )
        };
        self.sizes[i] = (frac + delta / span.max(1.)).clamp(0., max.max(0.));
    }
}
fn divider(i: usize, b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Stateful<Div> {
    let vertical = i == 2;
    let id = [
        "asset-resize-tree",
        "asset-resize-library",
        "asset-resize-inspector",
    ][i];
    let l = p.language;
    let tip = [
        l.t("调整文件树宽度", "Resize the file tree"),
        l.t("调整右侧栏宽度", "Resize the right sidebar"),
        l.t("调整检查器高度", "Resize the inspector"),
    ][i];
    row()
        .id(id)
        .debug_selector(move || id.into())
        .flex_none()
        .justify_center()
        .map(|d| {
            if vertical {
                d.h(px(5.)).w_full().cursor(CursorStyle::ResizeUpDown)
            } else {
                d.w(px(5.)).h_full().cursor(CursorStyle::ResizeLeftRight)
            }
        })
        .hover(move |d| d.bg(rgb(p.active)))
        .child(
            div()
                .map(|d| {
                    if vertical {
                        d.w_full().h(px(1.))
                    } else {
                        d.h_full().w(px(1.))
                    }
                })
                .bg(rgb(if b.assets.split.dragging.is_some_and(|v| v.0 == i) {
                    p.primary
                } else {
                    p.line
                })),
        )
        .tooltip(move |w, cx| {
            gpui_component::tooltip::Tooltip::new(tip)
                .rounded(crate::ui::control_radius())
                .build(w, cx)
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                if let Some(b) = s.shell.flow.behavior.as_mut() {
                    let split = &mut b.assets.split;
                    if i == 1 && !split.adjusted {
                        let w = f32::from(split.bounds.lock().unwrap().size.width).max(1.);
                        split.sizes[1] = split.sizes[1]
                            .max(if l.0 { 438. / w } else { 362. / w })
                            .min(1. - split.sizes[0]);
                        split.adjusted = true;
                    }
                    split.dragging = Some((i, e.position, split.sizes[i]));
                    b.assets.drag = None;
                    b.assets.tap = None;
                    cx.notify();
                }
            }),
        )
}
fn layout(s: &Studio, b: &Behaviors, body: Div, p: Palette, cx: &Context<Studio>) -> Div {
    let bounds = b.assets.split.bounds.clone();
    let [left, right, _] = b.assets.split.sizes;
    let finish = |s: &mut Studio, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Studio>| {
        if let Some(b) = s.shell.flow.behavior.as_mut() {
            b.assets.parts.dragging = None;
            b.assets.drag = None;
            b.assets.tap = None;
            if b.assets.split.dragging.take().is_some() {
                cx.notify();
            }
        }
    };
    let pane = |w: f32| {
        stack()
            .flex_none()
            .w(relative(w))
            .min_w_0()
            .h_full()
            .overflow_hidden()
    };
    div()
        .relative()
        .flex()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .child(
            canvas(
                move |area, _, _| *bounds.lock().unwrap() = area,
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .child(pane(left).child(files(s, b, p, cx)))
        .child(divider(0, b, p, cx))
        .child(
            stack()
                .flex_1()
                .h_full()
                .min_w_0()
                .overflow_hidden()
                .child(body),
        )
        .child(divider(1, b, p, cx))
        .child(
            pane(right)
                .when(!b.assets.split.adjusted, |d| {
                    d.min_w(px(if p.language.0 { 438. } else { 362. }))
                })
                .child(library(s, b, p, cx)),
        )
        .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
            if let Some(b) = s.shell.flow.behavior.as_mut()
                && b.assets.split.dragging.is_some()
            {
                if e.dragging() {
                    b.assets.split.resize(e.position);
                } else {
                    b.assets.split.dragging = None;
                }
                cx.notify()
            }
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(finish))
        .on_mouse_up_out(MouseButton::Left, cx.listener(finish))
}

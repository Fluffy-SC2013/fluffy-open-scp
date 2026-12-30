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
        "GLB / LOTM"
    };
    let text = if path.is_empty() {
        l.t("资产 Mod 工作台", "Asset Mod workbench")
    } else {
        path.rsplit('/').next().unwrap_or(path)
    };
    let mut body = row()
        .flex_1()
        .min_w_0()
        .gap_2()
        .child(
            muted(p, key)
                .px_2()
                .py_1()
                .rounded(px(12.))
                .border_1()
                .border_color(rgb(p.line)),
        )
        .child(heading(text.to_owned()).flex_1().truncate());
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
fn library(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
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
            l.t("Lot 绘制素材", "Lot library"),
        ),
        (
            Section::Material,
            "asset-material",
            l.t("材质槽", "Material slots"),
        ),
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
                .items_center()
                .px_1()
                .text_size(px(12.))
                .cursor_pointer()
                .gap_1()
                .child(asset_icon(
                    match section {
                        Section::Scene => "List",
                        Section::Parts => "Boxes",
                        Section::Model => "Layers",
                        Section::Ground => "Map",
                        Section::Material => "Image",
                        _ => "CodeXml",
                    },
                    12.,
                ))
                .child(label)
                .when(section == active, |d| {
                    d.border_b_2().border_color(rgb(p.primary))
                })
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.edit_behavior(cx, |b, _| b.assets.section = section)
                })),
        );
    }
    let mut outline = scroll("asset-outliner").p_2().gap_1();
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
        if matches!(b.assets.section, Section::Parts | Section::Paths) {
            outline = outline.child(
                row()
                    .flex_none()
                    .child(ctl(
                        "asset-components",
                        l.t("组件库", "Library"),
                        b.assets.section == Section::Parts,
                        cx,
                        |s, _, cx| s.edit_behavior(cx, |b, _| b.assets.section = Section::Parts),
                    ))
                    .child(
                        ctl(
                            "asset-paths",
                            l.t("路径规划", "Paths"),
                            b.assets.section == Section::Paths,
                            cx,
                            |s, _, cx| {
                                s.edit_behavior(cx, |b, _| b.assets.section = Section::Paths)
                            },
                        )
                        .debug_selector(|| "asset-paths".into()),
                    ),
            );
        }
        if let Some(content) = page(b, p, cx) {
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
    if loaded {
        inspector = inspector::view(b, p, cx);
    } else {
        inspector = inspector.child(muted(p, hint).text_center().mt_2());
    }
    stack()
        .h_full()
        .w(relative(if subpage { 0.33 } else { 0.26 }))
        .min_w(px(if subpage { 300. } else { 220. }))
        .border_l_1()
        .border_color(rgb(p.line))
        .child(tabs)
        .child(outline.when(subpage, |d| d.flex_grow().flex_basis(relative(0.40))))
        .child(inspector)
}
pub(in super::super) fn scene(s: &Studio, b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let body = if let Some(sheet) = b.assets.tgi.as_ref() {
        tgi::view(sheet, p, cx)
    } else if b.assets.native.is_none()
        && b.base.revision.is_empty()
        && !b.draft.data["assetPath"].is_string()
    {
        empty(p, cx)
    } else {
        scene_preview(b, p, cx)
    };
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .child(files(s, b, p, cx))
        .child(body)
        .child(library(b, p, cx))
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
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .child(files(s, b, p, cx))
        .child(
            stack()
                .flex_1()
                .child(heading)
                .child(div().flex().flex_1().min_h_0().child(tabs).child(center)),
        )
        .child(library(b, p, cx))
}

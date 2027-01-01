//! ModAssetWorkbench.vue and AssetLodGrid.vue. Only the primary model opens
//! the workbench. Secondary models inherit its scene, materials and controls.
use super::*;

fn dashed(p: Palette) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |area, _, w, _| {
            let width: f32 = area.size.width.into();
            let height: f32 = area.size.height.into();
            for (extent, vertical) in [(width, false), (height, true)] {
                let mut pos = 1.;
                while pos < extent {
                    let n = (extent - pos).min(3.);
                    for edge in [0., if vertical { width - 1. } else { height - 1. }] {
                        let (x, y, dx, dy) = if vertical {
                            (edge, pos, 1., n)
                        } else {
                            (pos, edge, n, 1.)
                        };
                        w.paint_quad(fill(
                            Bounds::new(
                                area.origin + point(px(x), px(y)),
                                gpui::size(px(dx), px(dy)),
                            ),
                            rgb(p.line),
                        ));
                    }
                    pos += 6.;
                }
            }
        },
    )
    .absolute()
    .size_full()
}

fn detail(b: &Behaviors, p: Palette, cx: &Context<Studio>, index: usize, last: bool) -> Div {
    let l = p.language;
    let mut header = row()
        .gap_2()
        .px_2()
        .py_1()
        .border_b_1()
        .border_color(rgb(p.line))
        .flex_none()
        .flex_wrap()
        .child(
            ctl(
                "lod-overview",
                l.t("← 模型总览", "← Model overview"),
                false,
                cx,
                |s, _, cx| s.edit_behavior(cx, |b, _| b.assets.show_overview()),
            )
            .debug_selector(|| "lod-overview".into()),
        )
        .child(heading(format!("LOD{}", index + 1)))
        .child(muted(p, l.t("继承 LOD1 场景", "Uses the LOD1 scene")).flex_1())
        .child(
            ctl(
                "lod-replace",
                l.t("替换模型", "Replace model"),
                false,
                cx,
                move |s, _, cx| s.asset_pick(Binding::Model(index), cx),
            )
            .debug_selector(|| "lod-replace".into()),
        );
    if last {
        let project = b.project.clone();
        header = header.child(
            ctl(
                "lod-remove",
                l.t("移除此档", "Remove level"),
                false,
                cx,
                move |_, w, cx| {
                    let message = if !l.0 {
                        format!("移除 LOD{}？项目中的模型文件将保留。", index + 1)
                    } else {
                        format!(
                            "Remove LOD{}? The model file will stay in the project.",
                            index + 1
                        )
                    };
                    let prompt = w.prompt(
                        PromptLevel::Warning,
                        &message,
                        None,
                        &[l.t("取消", "Cancel"), l.t("移除", "Remove")],
                        cx,
                    );
                    let project = project.clone();
                    cx.spawn(async move |this, cx| {
                        if let Ok(1) = prompt.await {
                            let _ = this.update(cx, |s, cx| {
                                if !s.shell.flow.behavior.as_ref().is_some_and(|b| {
                                    b.project == project
                                        && b.assets.lod == index
                                        && array(&b.draft.data["lodModels"]).len() == index
                                }) {
                                    return;
                                }
                                let mut next =
                                    s.shell.flow.behavior.as_ref().unwrap().draft.data.clone();
                                Binding::Model(index).apply(&mut next, None);
                                s.commit_lod(next["lodModels"].clone(), 0, cx)
                            });
                        }
                    })
                    .detach();
                },
            )
            .debug_selector(|| "lod-remove".into()),
        );
    }
    stack()
        .flex_1()
        .child(header)
        .child(scene_preview(b, None, p, cx))
}

pub(in super::super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>, busy: bool) -> Div {
    let l = p.language;
    let data = &b.draft.data;
    let main = data["assetPath"]
        .as_str()
        .or_else(|| data["nativeLotm"].as_str())
        .filter(|path| !path.is_empty());
    let secondary = array(&data["lodModels"]);
    let count = if main.is_some() {
        1 + secondary.len().min(3)
    } else {
        0
    };
    let can_add = count > 0 && data["source"] == "lotm";
    let nearby = b.assets.section == Section::Annex && can_add;
    if b.assets.lod > 0 && b.assets.lod < count {
        return detail(b, p, cx, b.assets.lod, b.assets.lod + 1 == count);
    }
    let mut nav = row()
        .flex_none()
        .gap_3()
        .w_full()
        .border_b_1()
        .border_color(rgb(p.line));
    let n = array(&data["nearbyDraft"]).len();
    for (id, label, annex) in [
        ("lod-tab-main", l.t("主建筑", "Main building"), false),
        ("lod-tab-annex", l.t("附属建筑", "Extensions"), true),
    ] {
        let enabled = !annex || (can_add && !busy);
        let text = if annex && n > 0 {
            format!("{label} · {n}")
        } else {
            label.to_string()
        };
        nav = nav.child(
            div()
                .id(id)
                .debug_selector(move || id.into())
                .px_1()
                .h(px(50.))
                .flex()
                .items_center()
                .text_size(px(13.))
                .text_color(rgb(if annex == nearby { p.primary } else { p.muted }))
                .when(annex == nearby, |d| {
                    d.border_b_2().border_color(rgb(p.primary))
                })
                .when(!enabled, |d| d.opacity(0.65))
                .when(enabled, |d| {
                    d.cursor_pointer().map(crate::ui::pressable)
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            s.edit_behavior(cx, |b, _| {
                                b.assets.section = if annex {
                                    Section::Annex
                                } else {
                                    Section::Model
                                }
                            })
                        }))
                })
                .child(text),
        );
    }
    if b.changed(cx) {
        nav = nav.child(
            ctl(
                "behavior-save",
                l.t("保存草稿", "Save draft"),
                true,
                cx,
                |s, _, cx| s.save_flow(cx),
            )
            .debug_selector(|| "behavior-save".into()),
        );
    }
    let outer = stack().flex_1().px_3().child(nav);
    let mut content = scroll("lod-panel-main").py_3().gap_2();
    if nearby {
        return outer.child(content.child(annex::view(b, p, cx)));
    }
    content = content.child(
        row()
            .gap_1()
            .flex_none()
            .child(heading(l.t("模型精度", "Model detail")).text_size(px(13.)))
            .child(muted(p, format!("{count} / 4"))),
    );
    let mut grid = row().flex_none().w_full().gap_3().justify_center();
    let triangle_count = |path: &str| {
        b.assets
            .planner
            .thumbs
            .get(path)
            .and_then(Option::as_ref)
            .map(|v| v.triangles)
    };
    for index in 0..count {
        let path = if index == 0 {
            main.unwrap_or_default()
        } else {
            secondary[index - 1].as_str().unwrap_or_default()
        };
        let id = [
            "asset-behavior",
            "lod-inspect-2",
            "lod-inspect-3",
            "lod-inspect-4",
        ][index];
        let mut meta = row()
            .justify_between()
            .child(heading(format!("LOD{}", index + 1)));
        let triangles = triangle_count(path);
        if let (Some(tri), Some(base)) = (triangles, main.and_then(triangle_count))
            && base > 0
        {
            let ratio = format!("{:.1}", 100. * tri as f64 / base as f64);
            meta = meta.child(muted(p, format!("{}%", ratio.trim_end_matches(".0"))));
        }
        let art = annex::thumb::view(b, &json!({"model":path,"overview":true}), index, p, cx);
        let card = stack()
            .id(id)
            .debug_selector(move || id.into())
            .flex_1()
            .h(px(248.))
            .gap_1()
            .p_3()
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.surface))
            .cursor_pointer().map(crate::ui::pressable)
            .hover(move |d| d.border_color(rgb(p.brand)).bg(rgb(p.hover)))
            .child(stack().flex_1().justify_center().child(art))
            .child(meta)
            .when_some(triangles, |card, n| {
                card.child(muted(p, format!("{} {}", n, l.t("个三角面", "triangles"))))
            })
            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    b.assets.show_overview();
                    b.assets.editing_primary = index == 0;
                    b.assets.lod = index
                })
            }));
        grid = grid.child(card);
    }
    if count == 0 || (count < 4 && can_add) {
        let next = count + 1;
        let id = if count == 0 {
            "asset-behavior"
        } else {
            "lod-create"
        };
        if b.assets.creating && count > 0 {
            grid = grid.child(
                stack()
                    .flex_1()
                    .h(px(248.))
                    .gap_2()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgb(p.brand))
                    .child(heading(format!("LOD{next}")))
                    .child(
                        ctl(
                            "lod-upload",
                            l.t("上传模型", "Upload model"),
                            false,
                            cx,
                            move |s, _, cx| s.asset_pick(Binding::Model(count), cx),
                        )
                        .debug_selector(|| "lod-upload".into()),
                    )
                    .child(
                        ctl(
                            "lod-generate",
                            format!(
                                "{} LOD{next}",
                                if busy {
                                    l.t("正在生成", "Generating")
                                } else {
                                    l.t("自动生成", "Generate")
                                }
                            ),
                            false,
                            cx,
                            |s, _, cx| lod::start(s, cx),
                        )
                        .text_color(rgb(p.brand))
                        .debug_selector(|| "lod-generate".into()),
                    )
                    .child(muted(
                        p,
                        format!(
                            "{} LOD{count}{}",
                            l.t("根据", "Simplify"),
                            l.t(
                                " 自动减面，保留材质和场景。",
                                " and keep its materials and scene."
                            )
                        ),
                    ))
                    .child(
                        ctl(
                            "lod-cancel",
                            l.t("取消", "Cancel"),
                            false,
                            cx,
                            |s, _, cx| s.edit_behavior(cx, |b, _| b.assets.creating = false),
                        )
                        .debug_selector(|| "lod-cancel".into()),
                    ),
            );
        } else {
            let title = if count == 0 && !b.base.revision.is_empty() {
                l.t("继续编辑 LOD1", "Resume LOD1").to_owned()
            } else {
                format!("{} LOD{next}", l.t("创建", "Create"))
            };
            let card = stack()
                .relative()
                .id(id)
                .debug_selector(move || id.into())
                .flex_1()
                .h(px(248.))
                .gap_1()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .text_size(px(14.))
                .text_color(rgb(p.muted))
                .cursor_pointer().map(crate::ui::pressable)
                .hover(move |d| d.bg(rgb(p.hover)).text_color(rgb(p.brand)))
                .child(dashed(p))
                .child(div().text_size(px(24.)).child("+"))
                .child(title)
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    s.edit_behavior(cx, |b, _| {
                        if count == 0 {
                            b.assets.show_overview();
                            b.assets.editing_primary = true
                        } else {
                            b.assets.creating = true
                        }
                    })
                }));
            grid = if count == 0 {
                grid.child(
                    row()
                        .w(relative(0.25))
                        .min_w(px(159.))
                        .px(px(4.5))
                        .child(card),
                )
            } else {
                grid.child(card)
            };
        }
    }
    if count > 0 {
        for _ in count + usize::from(can_add && count < 4)..4 {
            grid = grid.child(div().flex_1().min_w_0());
        }
    }
    content = content.child(grid);
    if count > 0 && !can_add {
        content = content.child(muted(
            p,
            l.t(
                "添加更多档位需要使用 Blend 或 LOTM 主模型。",
                "Use a Blend or LOTM primary model to add detail levels.",
            ),
        ));
    }
    outer.child(content)
}

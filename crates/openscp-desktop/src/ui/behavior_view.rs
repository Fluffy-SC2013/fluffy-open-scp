use super::*;
fn warning(p: Palette, text: impl Into<SharedString>) -> Div {
    muted(p, text).text_color(rgb(p.danger))
}
fn selectors(b: &Behaviors, busy: bool, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let v = &b.draft.data;
    let mode = !v["megaTower"].is_null();
    let mut list = scroll("behavior-list").gap_2().child(
        row()
            .flex_none()
            .justify_between()
            .child(heading(l.t("普通单体配方", "Single-unit recipes")))
            .child(
                Switch::new("behavior-mode")
                    .checked(mode)
                    .disabled(busy)
                    .on_click(cx.listener(|s, on: &bool, _, cx| s.set_recipe_mode(*on, cx))),
            ),
    );
    if mode {
        let active = recipes(v);
        list = list.child(muted(
            p,
            l.t(
                "保留原行为图，沿用建筑信息的用工配置。",
                "The graph is preserved. Labor still comes from building information.",
            ),
        ));
        if active.is_empty() || conflict(&active) {
            list = list.child(warning(
                p,
                l.t(
                    "请选择一组兼容的行为。",
                    "Select a compatible set of behaviors.",
                ),
            ))
        }
        for (i, k) in FLOORS.into_iter().enumerate() {
            let on = active.contains(&k);
            let mut trial = active.clone();
            trial.push(k);
            let blocked = !on && conflict(&trial);
            list = list.child(
                row()
                    .h(px(27.))
                    .flex_none()
                    .px_2()
                    .justify_between()
                    .child(
                        div()
                            .child(label(k, l))
                            .when(blocked, |d| d.text_color(rgb(p.muted))),
                    )
                    .child(
                        Switch::new(("behavior-recipe", i))
                            .checked(on)
                            .disabled(busy || blocked)
                            .on_click(cx.listener(move |s, value: &bool, _, cx| {
                                s.toggle_recipe(k, *value, cx)
                            })),
                    ),
            )
        }
    }
    let title = if mode {
        l.t("共享配置", "Shared settings")
    } else {
        l.t("行为图", "Behavior graph")
    };
    list = list.child(
        heading(title)
            .border_t_1()
            .border_color(rgb(p.line))
            .pt_3()
            .mt_1(),
    );
    for (i, node) in nodes(v).iter().enumerate() {
        if mode && node["kind"] != INFO {
            continue;
        }
        let key = id(node).to_string();
        let mut choice = item(
            ("behavior-node", i),
            b.draft.selected == key,
            cx,
            move |s, _, cx| s.edit_behavior(cx, |b, _| b.draft.selected = key.clone()),
        )
        .when(node["kind"] == "behavior-leaf", |d| d.pl_5())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(label(kind(v, node), l)),
        );
        if !attached(v, node) {
            choice = choice.child(warning(p, l.t("未连接", "Unlinked")))
        }
        list = list.child(choice)
    }
    for k in [INFO, CORE] {
        if mode && k != INFO || issue(v, k, l).is_some() {
            continue;
        }
        list = list.child(wiring::draggable(
            ctl(
                k,
                format!("＋ {}", label(k, l)),
                false,
                cx,
                move |s, _, cx| s.add_behavior(k, cx),
            ),
            k,
        ))
    }
    if !mode {
        let kinds: Vec<_> = nodes(v)
            .iter()
            .filter(|n| n["kind"] == "behavior-leaf")
            .map(|n| kind(v, n))
            .collect();
        list = list.child(
            heading(format!(
                "{}    {} / {}",
                l.t("添加行为", "Add behavior"),
                kinds.len(),
                limit()
            ))
            .border_t_1()
            .border_color(rgb(p.line))
            .pt_3()
            .mt_1(),
        );
        if conflict(&kinds) {
            list = list.child(warning(
                p,
                l.t(
                    "此组合可能存在冲突，请检查编译结果。",
                    "Possible conflict. Review the compiler diagnostics.",
                ),
            ))
        }
        let mut options = row().flex_wrap().gap_1().flex_none();
        let mut reasons = vec![];
        for (i, k) in LEAVES.into_iter().enumerate() {
            if kinds.contains(&k) {
                continue;
            }
            if let Some(reason) = issue(v, k, l) {
                if !reasons.contains(&reason) {
                    reasons.push(reason)
                }
                options = options.child(muted(p, label(k, l)).h(px(28.)).px_2().pt_1().opacity(0.7))
            } else {
                options = options.child(wiring::draggable(
                    ctl(
                        ("behavior-add", i),
                        label(k, l),
                        false,
                        cx,
                        move |s, _, cx| s.add_behavior(k, cx),
                    ),
                    k,
                ))
            }
        }
        list = list.child(options);
        for reason in reasons {
            list = list.child(muted(p, reason))
        }
    }
    panel(p).flex_none().w(px(262.)).p_3().child(list)
}
pub(super) fn details(b: &Behaviors, busy: bool, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let v = &b.draft.data;
    let mut card = panel(p).flex_none();
    if !v["megaTower"].is_null() {
        let names = recipes(v)
            .into_iter()
            .map(|k| label(k, l))
            .collect::<Vec<_>>();
        card=card.child(heading(if names.is_empty(){l.t("未选择配方","No recipes selected").to_string()}else{names.join("  +  ")}))
            .child(muted(p,l.t("办公与商业可单独配对。灰色选项与当前选择不兼容。","Office and retail may be paired alone. Dimmed choices conflict with this selection.")))
    }
    let Some(node) = nodes(v).iter().find(|n| id(n) == b.draft.selected) else {
        return card.child(muted(p,l.t("添加建筑信息可配置劳工和排班。添加行为会自动创建并连接行为核心。","Add building information to set workers and shifts. Adding a behavior also connects its core.")));
    };
    let k = kind(v, node);
    let mut top = row()
        .flex_wrap()
        .child(heading(label(k, l)))
        .child(muted(p, id(node).to_owned()).flex_1().truncate());
    if !attached(v, node) {
        top = top.child(ctl(
            "behavior-link",
            l.t("连接", "Connect"),
            false,
            cx,
            |s, _, cx| {
                s.edit_behavior(cx, |b, l| {
                    b.mutate(|d| {
                        if !nodes(&d.data).iter().any(|n| n["kind"] == CORE)
                            && nodes(&d.data)
                                .iter()
                                .any(|n| id(n) == d.selected && n["kind"] == "behavior-leaf")
                        {
                            add(&mut d.data, CORE, l);
                        }
                        connect(&mut d.data, &d.selected)
                    })
                })
            },
        ))
    }
    if can_remove(v, node) {
        top = top.child(ctl(
            "behavior-remove",
            l.t("移除", "Remove"),
            false,
            cx,
            |s, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    b.mutate(|d| {
                        remove(&mut d.data, &d.selected);
                        d.select_first()
                    })
                })
            },
        ))
    }
    card = card.child(top);
    let help=match k{
        INFO=>l.t("三档劳工全部填写时按档分配。八班排班用逗号分隔，0 表示关班。","Set all three wealth tiers to override the split. Enter eight comma-separated shift sizes. Zero closes a shift."),
        CORE=>l.t("继承原有行为，或自定义每次消耗量与模拟间隔。","Keep inherited utility behavior or customize consumption per cycle and its interval."),
        "office"=>l.t("办公岗位受建筑信息中各收入档的劳工预算限制。","Office jobs are limited by the labor budget for each wealth tier."),
        "commercial"=>l.t("请核对商业岗位与建筑用工安排，避免购物者和商品配额失衡。","Review commercial jobs, building labor, goods and shopper quotas together."),
        _=>l.t("单击数值编辑。可选字段留空时沿用模板。","Click a value to edit. Leave optional fields empty to inherit the template.")
    };
    let params = &v["logic"]["params"][id(node)];
    if !params.is_object() {
        return card.child(warning(
            p,
            l.t(
                "节点缺少参数，请检查原始场景。",
                "Missing node parameters. Inspect the original scene.",
            ),
        ));
    }
    card.child(muted(p, help))
        .child(fields::form(b, k, busy, p, cx))
}
fn diagnostics(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut d = panel(p)
        .flex_none()
        .gap_2()
        .child(heading(l.t("编译检查", "Compiler diagnostics")));
    let Some(r) = b.report.as_ref().filter(|_| !b.pending(cx)) else {
        return d.child(muted(
            p,
            l.t(
                "当前修改尚未检查。保存草稿会同时检查行为配置，构建请使用 Actions。",
                "Unchecked edits. Saving a draft checks its behavior. Use Actions to build.",
            ),
        ));
    };
    if r.errors.is_empty() {
        d = d.child(muted(
            p,
            l.t("工作台行为检查通过。", "Workbench behavior check passed."),
        ))
    } else {
        d = d.child(warning(
            p,
            l.t(
                "草稿可保存，构建前需修复以下问题。",
                "Drafts can be saved. Resolve these issues before building.",
            ),
        ));
        for e in &r.errors {
            d = d.child(warning(p, e.clone()))
        }
    }
    for e in &r.warnings {
        d = d.child(muted(p, e.clone()))
    }
    if !b.conflicts.is_empty() {
        d = d.child(heading(l.t(
            "行为槽冲突与未知行为包",
            "Bin conflicts and unknown bundles",
        )));
        for e in &b.conflicts {
            d = d.child(warning(p, e.clone()))
        }
    }
    d
}
impl Studio {
    pub(in crate::ui::shell::flow) fn behavior_view(
        &self,
        mut top: Div,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let l = p.language;
        let b = self.shell.flow.behavior.as_ref().unwrap();
        top = top.child(
            ctl(
                "behavior-back",
                if b.assets.child {
                    l.t("返回主楼", "Back to host")
                } else {
                    l.t("返回工作流", "Back to workflow")
                },
                false,
                cx,
                |s, w, cx| s.close_behavior(w, cx),
            )
            .debug_selector(|| "behavior-back".into()),
        );
        if !b.undo.is_empty() || b.pending(cx) {
            top = top.child(
                ctl(
                    "behavior-undo",
                    l.t("撤销", "Undo"),
                    false,
                    cx,
                    |s, _, cx| s.edit_behavior(cx, |b, _| b.history(false)),
                )
                .debug_selector(|| "behavior-undo".into()),
            )
        }
        if !b.redo.is_empty() {
            top = top.child(
                ctl(
                    "behavior-redo",
                    l.t("重做", "Redo"),
                    false,
                    cx,
                    |s, _, cx| s.edit_behavior(cx, |b, _| b.history(true)),
                )
                .debug_selector(|| "behavior-redo".into()),
            )
        }
        top = top
            .child(ctl(
                "behavior-check",
                l.t("检查", "Check"),
                false,
                cx,
                |s, _, cx| s.review_behavior(false, cx),
            ))
            .child(
                ctl(
                    "behavior-save",
                    if b.changed(cx) {
                        l.t("保存草稿 •", "Save draft •")
                    } else {
                        l.t("保存草稿", "Save draft")
                    },
                    true,
                    cx,
                    |s, _, cx| s.save_flow(cx),
                )
                .debug_selector(|| "behavior-save".into()),
            );
        let busy = self.shell.working;
        let outer = stack()
            .size_full()
            .gap_3()
            .child(top)
            .child(assets::tabs(b, p, cx));
        if let Some(page) = assets::page(b, p, cx) {
            return outer.child(
                scroll("asset-workbench-page")
                    .gap_3()
                    .child(page)
                    .child(diagnostics(b, p, cx)),
            );
        }
        outer.child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap_3()
                .child(selectors(b, busy, p, cx))
                .child(
                    scroll("behavior-details")
                        .gap_3()
                        .when(b.draft.data["megaTower"].is_null(), |d| {
                            d.child(wiring::graph(b, busy, p, cx))
                        })
                        .when(
                            !b.draft.data["megaTower"].is_null() || b.draft.selected.is_empty(),
                            |d| d.child(details(b, busy, p, cx)),
                        )
                        .child(diagnostics(b, p, cx)),
                ),
        )
    }
}

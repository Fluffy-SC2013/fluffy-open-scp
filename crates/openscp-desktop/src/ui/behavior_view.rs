use super::*;
fn warning(p: Palette, text: impl Into<SharedString>) -> Div {
    muted(p, text).text_color(rgb(p.danger))
}
fn selectors(b: &Behaviors, busy: bool, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let v = &b.draft.data;
    let mode = !v["megaTower"].is_null();
    let mut list = stack().flex_none().gap_2().child(
        row()
            .flex_none()
            .justify_between()
            .child(heading(
                l.t("启用普通单体行为配方", "Use single-unit recipes"),
            ))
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
                "保留原行为配置，沿用建筑信息的用工配置。",
                "Behavior settings are preserved. Labor still comes from building information.",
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
        l.t(
            "基础行为（水电垃圾）",
            "Basic behavior (utilities and waste)",
        )
    };
    list = list.child(
        heading(title)
            .border_t_1()
            .border_color(rgb(p.line))
            .pt_3()
            .mt_1(),
    );
    for (i, node) in nodes(v).iter().enumerate() {
        if node["kind"] == INFO || mode {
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
    for k in [CORE] {
        if mode && k != INFO || issue(v, k, l).is_some() {
            continue;
        }
        list = list.child(
            ctl(
                k,
                format!("＋ {}", label(k, l)),
                false,
                cx,
                move |s, _, cx| s.add_behavior(k, cx),
            )
            .debug_selector(move || format!("logic-add-{k}")),
        )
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
                options = options.child(
                    ctl(
                        ("behavior-add", i),
                        label(k, l),
                        false,
                        cx,
                        move |s, _, cx| s.add_behavior(k, cx),
                    )
                    .debug_selector(move || format!("logic-add-{k}")),
                )
            }
        }
        list = list.child(options);
        for reason in reasons {
            list = list.child(muted(p, reason))
        }
    }
    list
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
        _top: Div,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let l = p.language;
        let b = self.shell.flow.behavior.as_ref().unwrap();
        let source = self.editor_packages_bar(p, cx);
        if !b.assets.child && !b.assets.editing_primary {
            return stack()
                .size_full()
                .bg(rgb(p.surface))
                .child(source)
                .child(assets::overview::view(b, p, cx, self.shell.working));
        }
        let mut top = row().flex_none().gap_2().flex_wrap().child(
            ctl(
                "behavior-back",
                if b.assets.child {
                    l.t("← 附属建筑", "← Annexes")
                } else {
                    l.t("← 模型总览", "← Model overview")
                },
                false,
                cx,
                |s, w, cx| s.close_behavior(w, cx),
            )
            .debug_selector(|| "behavior-back".into()),
        );
        top = top
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(rgb(p.line))
            .child(assets::workspace::title(b, p, cx));
        let section = b.assets.section;
        let outer = stack().size_full().bg(rgb(p.surface)).child(source);
        let fresh = b.base.revision.is_empty() && !b.changed(cx);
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
        if !fresh
            || !matches!(
                section,
                assets::Section::Scene
                    | assets::Section::Summary
                    | assets::Section::Basic
                    | assets::Section::Advanced
                    | assets::Section::Properties
                    | assets::Section::Logic
            )
        {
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
        }
        let busy = self.shell.working;
        let outer = outer.child(top);
        use assets::Section;
        match section {
            Section::Scene => return outer.child(assets::workspace::scene(self, b, p, cx)),
            Section::Summary | Section::Basic | Section::Advanced => {
                return outer.child(assets::workspace::summary(self, b, p, cx, None));
            }
            Section::Menu | Section::Dependencies | Section::Panels => {
                let page = assets::page(b, p, cx).unwrap().p_1().border_0();
                return outer.child(assets::workspace::summary(self, b, p, cx, Some(page)));
            }
            Section::Properties | Section::Logic => {
                let mut body=stack().flex_none().gap_2().child(muted(p,l.t("建筑信息/行为节点存储在 asset.lot.json 的 editor.workbench.logic，构建时编译进 semantics。","Building information and behavior are stored in asset.lot.json under editor.workbench.logic and compiled into semantics.")));
                if section == Section::Logic {
                    body = body.child(selectors(b, busy, p, cx));
                } else if issue(&b.draft.data, INFO, l).is_none() {
                    body = body.child(
                        panel(p)
                            .child(muted(
                                p,
                                l.t("尚未添加建筑信息节点。", "No building information yet."),
                            ))
                            .child(
                                ctl(
                                    "logic-add-building-info",
                                    l.t("＋ 添加建筑信息节点", "＋ Add building information"),
                                    false,
                                    cx,
                                    |s, _, cx| s.add_behavior(INFO, cx),
                                )
                                .debug_selector(|| "logic-add-building-info".into()),
                            ),
                    );
                }
                if !b.draft.selected.is_empty() {
                    body = body.child(details(b, busy, p, cx));
                }
                body = body.child(diagnostics(b, p, cx));
                return outer.child(assets::workspace::summary(self, b, p, cx, Some(body)));
            }
            _ => {}
        }
        outer.child(assets::tabs(b, p, cx)).child(
            scroll("asset-workbench-page")
                .gap_3()
                .child(assets::page(b, p, cx).unwrap())
                .child(diagnostics(b, p, cx)),
        )
    }
}

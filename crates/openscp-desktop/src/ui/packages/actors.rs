//! SceneEntryPreview.vue, ActorModelPreview.vue and TransportDescription.vue.
//! Resolve full references only after the user asks to see a model.
use super::*;
use gpui_component::{Sizable, switch::Switch};
use sc_properties::{
    actor_model_chain::Resolution,
    vignette::{Actor, Reference, Scene},
};
#[path = "actor_visual.rs"]
mod actor_visual;

#[derive(Default)]
pub(super) struct Actors {
    open: Option<usize>,
    ticket: Option<Arc<()>>,
    chain: Option<Arc<Resolution>>,
    show_chain: bool,
    error: Option<String>,
    model: usize,
    enhanced: bool,
    variant: u32,
    look: Option<[String; 2]>,
}
impl State {
    pub(in crate::ui::shell::packages) fn actor_open(&self) -> bool {
        self.specialized && self.actors.chain.is_some()
    }
}
fn key_of(r: &Reference) -> Tgi {
    Tgi {
        type_id: r.type_id,
        group: r.group_id,
        instance: r.instance_id,
    }
}
fn resolve(a: &Services, package_id: u64, refs: Vec<Tgi>) -> Result<Resolution, CommandError> {
    let mut keys = Vec::new();
    for k in refs {
        if !keys.contains(&k) {
            keys.push(k)
        }
    }
    let request =
        serde_json::from_value(serde_json::json!({"packageId":package_id,"references":keys}))
            .map_err(support::invalid)?;
    a.block_on(openscp_app::actor_model_preview::resolve_actor_models(
        &a.state, request,
    ))
}
impl Studio {
    pub(super) fn close_actor(&mut self, cx: &mut Context<Self>) {
        let d = &mut self.shell.browser.deck;
        if d.prop.actor_open() {
            if let Some(panel) = d.model.take() {
                panel.release(cx)
            }
            d.loading = None;
        }
        d.prop.actors = Actors::default();
        cx.notify();
    }
    fn resolve_actor(&mut self, links: Vec<Tgi>, cx: &mut Context<Self>) {
        let Some((package_id, _)) = self.shell.browser.selected() else {
            return;
        };
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let open = self.shell.browser.deck.prop.actors.open;
        self.close_actor(cx);
        let ticket = Arc::new(());
        self.shell.browser.deck.prop.actors = Actors {
            ticket: Some(ticket.clone()),
            open,
            ..Default::default()
        };
        let task = cx
            .background_executor()
            .spawn(async move { resolve(&app, package_id, links) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let state = &mut s.shell.browser.deck.prop.actors;
                if !state
                    .ticket
                    .as_ref()
                    .is_some_and(|t| Arc::ptr_eq(&ticket, t))
                {
                    return;
                }
                state.ticket = None;
                match result {
                    Ok(chain) => {
                        let available = !chain.models.is_empty();
                        state.chain = Some(Arc::new(chain));
                        if available && s.shell.page == Page::Packages {
                            s.actor_model(0, false, 0, cx)
                        }
                    }
                    Err(e) => state.error = Some(error_text(e)),
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn actor_model(&mut self, index: usize, enhanced: bool, variant: u32, cx: &mut Context<Self>) {
        let b = &mut self.shell.browser;
        let Some((id, _)) = b.selected() else { return };
        let state = &mut b.deck.prop.actors;
        let Some(chain) = state.chain.clone() else {
            return;
        };
        let actor = state
            .open
            .and_then(|i| match b.props.as_ref()?.card.as_ref()? {
                Card::ResourceEntry { scene, .. } => scene.actors.get(i).cloned(),
                _ => None,
            });
        state.enhanced = enhanced;
        state.model = index;
        state.variant = variant;
        state.look = None;
        if let Some(old) = b.deck.model.take() {
            old.release(cx)
        }
        b.deck.loading = None;
        let gpu = self.gpu.clone();
        if let Some(actor) = actor.filter(|_| enhanced) {
            let labels = Arc::new(std::sync::OnceLock::new());
            let copy = labels.clone();
            self.load_preview(
                false,
                None,
                cx,
                move |a| {
                    let (doc, look) = actor_visual::load(a, id, &actor, &chain, index, variant)
                        .map_err(support::invalid)?;
                    let _ = copy.set([look.label(Locale(false)), look.label(Locale(true))]);
                    let mut view = model::Panel::from_doc(gpu, doc, format!("0x{:08X}", actor.id))
                        .map_err(support::invalid)?;
                    look.attach(&mut view);
                    Ok(view)
                },
                move |s, view, cx| {
                    let d = &mut s.shell.browser.deck;
                    d.prop.actors.look = labels.get().cloned();
                    d.model = Some(view);
                    s.package_camera(|_| {}, cx);
                },
            );
        } else if let Some(m) = chain.models.get(index) {
            let k = &m.tgi;
            let target = package::LodModelRef {
                package_id: m.package_id,
                tgi: Tgi {
                    type_id: k.type_id,
                    group: k.group,
                    instance: k.instance,
                },
            };
            let name = format!("0x{:08X}", k.instance);
            self.load_preview(
                false,
                None,
                cx,
                move |a| model::Panel::open(a, gpu, target, None, name).map_err(support::invalid),
                |s, mut v, _| {
                    v.white = true;
                    s.shell.browser.deck.model = Some(v);
                },
            )
        } else {
            cx.notify()
        }
    }
}
fn trace(chain: &Resolution, p: Palette) -> Div {
    let l = p.language;
    let mut pane = stack().gap_1().p_2().bg(rgb(p.side));
    for step in &chain.steps {
        let via = match step.via.as_str() {
            "reference" => l.t("输入引用", "Input reference"),
            "parent" => l.t("父级", "Parent"),
            "vehicle-models" => l.t("载具模型列", "Vehicle models"),
            "lod1" => l.t("LOD1 模型", "LOD1 model"),
            "graphics-wrapper" => l.t("图形包装", "Graphics wrapper"),
            _ => &step.via,
        };
        let status = match step.status.as_str() {
            "missing" => l.t("源资源未找到", "Resource not found"),
            "model" => l.t("已定位 RW4 模型", "RW4 model located"),
            "property" => l.t("已读取属性记录", "Property read"),
            "composite" => l.t("组合人物模板", "Composite actor template"),
            "invalid" => l.t("属性数据无法解析", "Invalid property"),
            "unsupported" => l.t("不支持的引用", "Unsupported reference"),
            "limit" => l.t("达到解析上限", "Resolution limit reached"),
            _ => &step.status,
        };
        let t = &step.tgi;
        pane = pane.child(muted(p, format!("{via} · {status}"))).child(
            div()
                .font_family("Consolas")
                .text_size(px(11.))
                .child(format!(
                    "0x{:08X}:0x{:08X}:0x{:08X}",
                    t.type_id, t.group, t.instance
                )),
        );
        if let Some(v) = &step.parts {
            for (label, lo, hi) in [
                (l.t("身体", "Body"), &v.bodies, &v.bodies_max),
                (l.t("头部", "Head"), &v.heads, &v.heads_max),
                (l.t("服装", "Outfit"), &v.outfits, &v.outfits_max),
            ] {
                pane = pane.child(pair(p, label, format!("{lo:?} – {hi:?}")))
            }
        }
    }
    pane
}
pub(super) fn references(
    studio: &Studio,
    links: Vec<Tgi>,
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let l = p.language;
    let d = &studio.shell.browser.deck;
    let a = &d.prop.actors;
    let mut pane = stack().gap_2().flex_none();
    if links.is_empty() {
        return pane.child(muted(
            p,
            l.t(
                "未提供模型或人物模板引用。",
                "No model or actor template references.",
            ),
        ));
    }
    if a.ticket.is_some() {
        return pane.child(muted(p, l.t("正在读取模型…", "Loading model…")));
    }
    if a.chain.is_none() {
        pane = pane.child(
            row().child(
                ctl(
                    "actor-resolve",
                    l.t("解析模型并预览", "Resolve and preview models"),
                    false,
                    cx,
                    move |s, _, cx| s.resolve_actor(links.clone(), cx),
                )
                .debug_selector(|| "actor-resolve".into()),
            ),
        );
    }
    if let Some(e) = &a.error {
        return pane.child(crate::ui::feedback::banner(p, &e));
    }
    let Some(chain) = &a.chain else { return pane };
    let index = a.model;
    let composite = chain.steps.iter().any(|step| step.parts.is_some());
    if a.open.is_some() && (composite || !chain.models.is_empty()) {
        let mut line =
            row()
                .flex_wrap()
                .gap_2()
                .child(
                    div().debug_selector(|| "actor-appearance".into()).child(
                        Switch::new("actor-appearance")
                            .small()
                            .checked(a.enhanced)
                            .on_click(cx.listener(move |s, on: &bool, _, cx| {
                                s.actor_model(index, *on, 0, cx)
                            })),
                    ),
                )
                .child(muted(
                    p,
                    l.t(
                        "组装人物、贴图与循环动画",
                        "Assemble character, textures and looping animation",
                    ),
                ));
        let variant = a.variant;
        if a.enhanced && d.loading.is_none() {
            line = line.child(ctl(
                "actor-variant",
                l.t("重新采样外观", "Resample appearance"),
                false,
                cx,
                move |s, _, cx| s.actor_model(index, true, variant.wrapping_add(1), cx),
            ))
        }
        pane = pane.child(line);
        if !a.enhanced && !chain.models.is_empty() {
            pane = pane.child(muted(
                p,
                l.t(
                    "白模 · 静止。开启后读取部件、贴图和动画。",
                    "Static white model. Enable to load parts, textures and animation.",
                ),
            ))
        }
        if let Some(look) = &a.look {
            pane = pane.child(muted(p, look[l.0 as usize].clone()))
        }
    }
    let enhanced = a.enhanced;
    if !chain.models.is_empty() {
        pane = pane.child(
            row()
                .flex_wrap()
                .gap_1()
                .children(chain.models.iter().enumerate().map(|(i, m)| {
                    ctl(
                        ("actor-model", i),
                        format!("0x{:08X}", m.tgi.instance),
                        index == i,
                        cx,
                        move |s, _, cx| s.actor_model(i, enhanced, 0, cx),
                    )
                })),
        )
    } else if !enhanced {
        pane = pane.child(muted(
            p,
            if composite {
                l.t("组合人物模板，开启上方开关后按身体、头部和服装范围生成外观。", "Composite character template. Enable the switch above to assemble body, head and outfit.")
            } else {
                l.t("当前引用链未找到可直接预览的网格。", "No directly previewable mesh found in this chain.")
            },
        ));
    }
    if let Some(loading) = &d.loading {
        pane = if loading.failed() {
            pane.child(muted(p, if enhanced {
                l.t("无法加载人物外观。请检查游戏资源包或关闭开关查看白模。", "Could not load the character. Check game packages or disable the switch for the white model.")
            } else {
                l.t("该模型的网格资源不在当前包内，或无法解码。", "The mesh is missing from this package or could not be decoded.")
            }).text_color(rgb(p.danger)))
        } else {
            pane.child(
                stack()
                    .h(px(180.))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .child(model_loading::logo(p)),
            )
        }
    } else if let Some(model) = &d.model {
        if enhanced {
            pane = pane.child(model.actor_controls(p, cx));
        }
        pane = pane.child(
            stack()
                .debug_selector(|| "actor-native-canvas".into())
                .flex_none()
                .w_full()
                .h(px(270.))
                .overflow_hidden()
                .child(studio.package_stage(model, p, cx)),
        )
    }
    pane = pane.child(
        ctl(
            "actor-chain",
            l.t("引用链与解析详情", "Reference chain and details"),
            false,
            cx,
            |s, _, cx| {
                let a = &mut s.shell.browser.deck.prop.actors;
                a.show_chain = !a.show_chain;
                cx.notify();
            },
        )
        .flex_row_reverse()
        .justify_start()
        .child(
            Icon::new(if a.show_chain {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size(px(13.)),
        ),
    );
    if a.show_chain {
        pane = pane.child(trace(chain, p))
    }
    pane
}
fn reference_text(r: &Reference) -> String {
    format!(
        "0x{:08X}:0x{:08X}:0x{:08X}",
        r.type_id, r.group_id, r.instance_id
    )
}
fn actor_links(a: &Actor) -> Vec<Tgi> {
    // The scene's local actor IDs and the "none" name are not file keys.
    a.models
        .iter()
        .chain(&a.templates)
        .filter(|r| !matches!(r.instance_id, 0 | 0x2CA3_3BDB))
        .map(key_of)
        .collect()
}
fn actor_rows(a: &Actor, studio: &Studio, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut pane = stack().gap_2().p_2().flex_none();
    pane = pane.child(references(studio, actor_links(a), p, cx));
    let absent = l.t("未提供", "Not supplied");
    for (label, links) in [
        (l.t("模型引用", "Model references"), &a.models),
        (l.t("人物模板", "Character templates"), &a.templates),
    ] {
        let text = links
            .iter()
            .map(reference_text)
            .collect::<Vec<_>>()
            .join("\n");
        pane = pane.child(pair(
            p,
            label,
            if text.is_empty() { absent.into() } else { text },
        ));
    }
    for (label, val) in [
        (l.t("移动速度（原值）", "Movement speed (raw)"), a.speed),
        (l.t("模型缩放", "Model scale"), a.scale),
    ] {
        pane = pane.child(pair(
            p,
            label,
            val.map_or_else(|| absent.to_owned(), |v| v.to_string()),
        ));
    }
    for (label, r) in [
        (l.t("场景行为类型", "Scene behavior type"), &a.animation),
        (l.t("生成位置标识", "Spawn position ID"), &a.spawn),
        (l.t("销毁位置标识", "Despawn position ID"), &a.destroy),
        (
            l.t("模拟资源绑定", "Simulation resource binding"),
            &a.resource_bind,
        ),
    ] {
        pane = pane.child(pair(
            p,
            label,
            r.as_ref().map_or_else(|| absent.to_owned(), reference_text),
        ));
    }
    if !a.appearances.is_empty() {
        pane = pane.child(title(
            p,
            l.t("外观配置（保留原始范围）", "Appearance (raw ranges)"),
        ));
        let cell = |v: String| {
            div()
                .flex_1()
                .min_w(px(86.))
                .p_2()
                .text_size(px(12.))
                .border_r_1()
                .border_b_1()
                .border_color(rgb(p.line))
                .child(v)
        };
        let header = div()
            .flex()
            .flex_row()
            .w_full()
            .flex_none()
            .bg(rgb(p.surface))
            .children(
                [
                    l.t("身体索引", "Body index"),
                    l.t("肤色下限", "Min skin"),
                    l.t("肤色上限", "Max skin"),
                    l.t("服装下限", "Min outfit"),
                    l.t("服装上限", "Max outfit"),
                ]
                .map(|label| cell(label.into()).font_weight(FontWeight::SEMIBOLD)),
            );
        let mut table = stack()
            .w_full()
            .min_w(px(430.))
            .flex_none()
            .border_t_1()
            .border_l_1()
            .border_color(rgb(p.line))
            .child(header);
        for item in &a.appearances {
            table = table.child(
                div().flex().flex_row().w_full().flex_none().children(
                    [
                        item.body,
                        item.skin,
                        item.skin_max,
                        item.outfit,
                        item.outfit_max,
                    ]
                    .map(|val| cell(val.map_or_else(|| absent.to_string(), |n| n.to_string()))),
                ),
            );
        }
        pane = pane.child(
            stack()
                .id("actor-appearance-ranges")
                .flex_none()
                .w_full()
                .overflow_x_scroll()
                .child(table),
        );
    }
    pane
}

pub(super) fn scene(studio: &Studio, scene: &Scene, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut body = stack()
        .gap_2()
        .flex_none()
        .child(title(p, l.t("场景演员配置", "Scene actor configuration")))
        .child(muted(p, l.t("按场景内部演员 ID 关联模型、人物模板和外观。演员 ID 不是独立文件；负数按原值保留，未提供字段不代表资源损坏。", "Models, templates and appearance are linked by local actor ID. IDs are not individual files. Negative values are preserved and missing fields are allowed.")));
    if !scene.recognized {
        body = body.child(muted(
            p,
            l.t("未识别到受支持的演员表。可切换属性表查看原始字段。", "No supported actor table found. Switch to the property table to inspect the raw fields."),
        ))
    } else {
        body = body.child(muted(
            p,
            format!(
                "{} {} {}",
                l.t("已解析", "Resolved"),
                scene.actors.len(),
                l.t("位演员", "actors")
            ),
        ))
    }
    if let Some(v) = scene.self_destruct {
        body = body.child(pair(
            p,
            l.t("场景自毁", "Scene self-destruct"),
            if v {
                l.t("是", "Yes")
            } else {
                l.t("否", "No")
            },
        ))
    }
    for issue in &scene.issues {
        body = body.child(
            muted(
                p,
                format!(
                    "0x{:08X} · {} {} · {} {}",
                    issue.property,
                    l.t("预期", "Expected"),
                    issue.expected,
                    l.t("实际", "Actual"),
                    issue.actual
                ),
            )
            .text_color(rgb(p.danger)),
        )
    }
    for (i, a) in scene.actors.iter().enumerate() {
        let open = studio.shell.browser.deck.prop.actors.open == Some(i);
        let summary = format!(
            "{} 0x{:08X} · {} {} · {} {}",
            l.t("演员", "Actor"),
            a.id,
            l.t("模型引用", "Models"),
            a.models.len(),
            l.t("人物模板", "Templates"),
            a.templates.len()
        );
        let line = row()
            .id(("pkg-scene-actor", i))
            .debug_selector(move || format!("pkg-scene-actor-{i}"))
            .cursor_pointer().map(crate::ui::pressable)
            .hover(move |d| d.bg(rgb(p.hover)))
            .px_2()
            .py_2()
            .flex_1()
            .min_w_0()
            .child(
                Icon::new(if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size(px(13.)),
            )
            .child(div().flex_1().min_w_0().line_height(px(21.)).child(summary))
            .on_click(cx.listener(move |s, _, _, cx| {
                s.close_actor(cx);
                if !open {
                    s.shell.browser.deck.prop.actors.open = Some(i)
                }
            }));
        let mut header = row().w_full().pr_2().gap_1().child(line);
        if !open {
            let links = actor_links(a);
            if !links.is_empty() {
                header = header.child(
                    ctl(
                        ("station-preview", i),
                        l.t("预览", "Preview"),
                        false,
                        cx,
                        move |s, _, cx| {
                            s.shell.browser.deck.prop.actors.open = Some(i);
                            s.resolve_actor(links.clone(), cx);
                        },
                    )
                    .debug_selector(move || format!("station-preview-{i}")),
                );
            }
        }
        let mut card = stack()
            .flex_none()
            .border_t_1()
            .border_color(rgb(p.line))
            .child(header);
        if open {
            card = card.child(actor_rows(a, studio, p, cx))
        }
        body = body.child(card);
    }
    body
}
#[cfg(all(
    test,
    feature = "overview-tests",
    feature = "shell-smoke",
    debug_assertions
))]
#[path = "station_tests.rs"]
mod station_tests;
#[cfg(test)]
mod tests {
    use super::{Reference, key_of};
    #[test]
    fn actor_links_retain_type_group_and_instance() {
        let r = Reference {
            type_id: 0x00B1B104,
            group_id: 0xABCD,
            instance_id: 0x1234,
        };
        let link = key_of(&r);
        assert_eq!(
            (link.type_id, link.group, link.instance),
            (r.type_id, r.group_id, r.instance_id)
        );
    }
}

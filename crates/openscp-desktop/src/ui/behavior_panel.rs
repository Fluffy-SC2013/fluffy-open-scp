//! PanelProjectEditor.vue and panel-editor/model.ts. Use the same opt-in
//! library, ownership checks and content-addressed schema as the builder.
use super::*;
use service::asset_build_m1::panel::{Component, commands, components};

fn label(id: &str, l: Locale) -> String {
    match id {
        "maintenance" => l.t("维护费用", "Maintenance"),
        "feedback" => l.t("运行反馈", "Operating feedback"),
        "profit" => l.t("每日利润（财务账本）", "Daily profit (financial ledger)"),
        "profit-index" => l.t(
            "利润指标（当前 / 上次）",
            "Profit index (current / previous)",
        ),
        "park-feedback" => l.t("公园反馈", "Park feedback"),
        "park-hours" => l.t("开放时间", "Opening hours"),
        "park-visitors-title" => l.t("每日游客标题", "Daily visitor heading"),
        "park-visitors" => l.t("公园游客统计", "Park visitors"),
        "residence-feedback" => l.t("住宅反馈", "Residential feedback"),
        "residents" => l.t("居民人数", "Residents"),
        "residence-happy-high" => l.t("高收入住宅满意反馈", "High-wealth satisfaction"),
        "residence-happy-medium" => l.t("中收入住宅满意反馈", "Medium-wealth satisfaction"),
        "residence-happy-low" => l.t("低收入住宅满意反馈", "Low-wealth satisfaction"),
        "residence-sad-high" => l.t("高收入住宅问题反馈", "High-wealth issues"),
        "residence-sad-medium" => l.t("中收入住宅问题反馈", "Medium-wealth issues"),
        "residence-sad-low" => l.t("低收入住宅问题反馈", "Low-wealth issues"),
        "shoppers" => l.t("购物者", "Shoppers"),
        "hotel-guests" => l.t("酒店住客", "Hotel guests"),
        "hotel-occupancy" => l.t("客房入住", "Room occupancy"),
        "controlnet-workers" => l.t("ControlNet 到岗", "ControlNet workers"),
        "controlnet-production" => {
            l.t("ControlNet 传输与出售", "ControlNet transmission and sales")
        }
        "fusion-generation" => l.t("当前发电量", "Current power production"),
        "fusion-charge" => l.t("反应炉启动与售电", "Reactor startup and power sales"),
        "fusion-controlnet" => l.t("ControlNet 连接", "ControlNet connection"),
        "casino-gamblers" => l.t("赌客人数", "Gambling visitors"),
        "casino-revenue" => l.t("博彩收入", "Gambling revenue"),
        "tourism-profit" => l.t("每日利润", "Daily profit"),
        "tourism-revenue" => l.t("收入 / 花费", "Income / expenses"),
        "tourists" => l.t("观光游客", "Tourists"),
        "education-feedback" => l.t("教育反馈", "Education feedback"),
        "education-hours" => l.t("学生时间", "Student hours"),
        "students" => l.t("学生统计", "Students"),
        "workers" => l.t("员工人数", "Workers"),
        "land-value-residential" => l.t("住宅地价", "Residential land value"),
        "land-value-commercial" => l.t("商业地价", "Commercial land value"),
        "industrial-tech-level" => l.t("工业技术等级", "Industrial tech level"),
        "density-happiness" => l.t("密度（满意度）", "Density (satisfaction)"),
        "density-profit" => l.t("密度（利润）", "Density (profit)"),
        "residential-happiness-reasons" => l.t("住宅满意原因", "Residential satisfaction reasons"),
        "residential-sadness-reasons" => l.t("住宅不满原因", "Residential dissatisfaction reasons"),
        "commercial-happiness-reasons" => l.t("商业满意原因", "Commercial satisfaction reasons"),
        "commercial-sadness-reasons" => l.t("商业不满原因", "Commercial dissatisfaction reasons"),
        "industrial-happiness-reasons" => l.t("工业满意原因", "Industrial satisfaction reasons"),
        "industrial-sadness-reasons" => l.t("工业不满原因", "Industrial dissatisfaction reasons"),
        "workers-by-wealth" => l.t(
            "全楼在岗劳工与岗位（三档）",
            "Building-wide workers and jobs by wealth",
        ),
        "mall-average-shoppers" => l.t("商场平均客流／小时", "Average mall shoppers per hour"),
        "tower-business-profit" => l.t(
            "全楼净利润（今日／昨日）",
            "Building-wide net profit (today / yesterday)",
        ),
        _ => id,
    }
    .to_owned()
}

fn available(v: &Value) -> Vec<Component> {
    let leaves = nodes(v)
        .iter()
        .filter(|n| n["kind"] == "behavior-leaf" && attached(v, n))
        .collect::<Vec<_>>();
    let kinds = leaves.iter().map(|n| kind(v, n)).collect::<Vec<_>>();
    let has = |k: &str| kinds.contains(&k);
    let managed = conflict(&kinds)
        || (kinds.iter().any(|k| {
            matches!(
                *k,
                "park" | "residence" | "tourism" | "commercial" | "office"
            )
        }) && kinds.iter().all(|k| {
            matches!(
                *k,
                "park" | "residence" | "tourism" | "commercial" | "office" | "tree" | "landvalue"
            )
        }));
    let mall = leaves.iter().any(|node| {
        kind(v, node) == "commercial"
            && matches!(
                v["logic"]["params"][id(node)]["commercialProfile"].as_str(),
                None | Some("ground-mall-mixed-v1" | "ground-megatower-mall-w2-v1")
            )
    });
    let shared = mall && has("office") && !has("hotel") && !has("tourism");
    components()
        .into_iter()
        .filter(|c| {
            if !managed {
                return (!c.tower_operations || shared) && (c.group == "common" || has(&c.group));
            }
            match c.id.as_str() {
                "maintenance" | "feedback" | "profit" => true,
                "tourists" => has("tourism") && !has("hotel"),
                "park-feedback" | "park-hours" | "park-visitors-title" | "park-visitors" => {
                    has("park")
                }
                "residence-feedback"
                | "residents"
                | "land-value-residential"
                | "residential-happiness-reasons"
                | "residential-sadness-reasons" => has("residence"),
                "hotel-occupancy" => has("hotel"),
                "shoppers" | "commercial-happiness-reasons" | "commercial-sadness-reasons" => {
                    has("commercial") && !has("hotel")
                }
                "mall-average-shoppers" => mall,
                "workers-by-wealth" => has("office"),
                "tower-business-profit" => shared,
                _ => {
                    matches!(c.group.as_str(), "controlnet" | "fusion-power" | "casino")
                        && has(&c.group)
                }
            }
        })
        .collect()
}

pub(in crate::ui::shell::flow::behavior) struct Config {
    saved: Value,
    schema: Value,
    library: Option<Value>,
    mode: &'static str,
    closed: bool,
    zoom: f32,
    fusion: usize,
    selected: Option<String>,
    undo: Vec<Value>,
    redo: Vec<Value>,
}
impl Config {
    pub(super) fn read(a: &Services, project: &str) -> Result<Self, CommandError> {
        let saved = a.block_on(commands::panel_project_read(&a.state, project.into()))?;
        let schema = saved["schema"].clone();
        Ok(Self {
            saved,
            schema,
            library: None,
            mode: "click",
            closed: false,
            zoom: 1.,
            fusion: 0,
            selected: None,
            undo: vec![],
            redo: vec![],
        })
    }
    pub(in crate::ui::shell::flow::behavior) fn dirty(&self) -> bool {
        self.schema != self.saved["schema"]
    }
    fn mutate(&mut self, op: impl FnOnce(&mut Value)) {
        let before = self.schema.clone();
        op(&mut self.schema);
        if self.schema != before {
            if self.undo.len() == 80 {
                self.undo.remove(0);
            }
            self.undo.push(before);
            self.redo.clear()
        }
    }
    fn history(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(v) = from.pop() {
            to.push(std::mem::replace(&mut self.schema, v))
        }
    }
    pub(in crate::ui::shell::flow::behavior) fn request(&self) -> Option<Value> {
        self.dirty().then(|| {
            json!({
                "schema":self.schema,
                "schemaRevision":self.saved["schemaRevision"],
                "original":self.saved["dependency"],
                "dependency":self.library.as_ref().unwrap_or(&self.saved)["dependency"],
            })
        })
    }
    pub(in crate::ui::shell::flow::behavior) fn commit(
        a: &Services,
        project: &str,
        mut request: Value,
    ) -> Result<Value, CommandError> {
        let latest = a.block_on(commands::panel_project_read(&a.state, project.into()))?;
        if request["schemaRevision"] != latest["schemaRevision"]
            || request["original"] != latest["dependency"]
        {
            return Err(support::invalid("PANEL_REVISION_CONFLICT"));
        }
        request["manifestRevision"] = latest["manifestRevision"].clone();
        a.block_on(commands::panel_project_save(
            &a.state,
            project.into(),
            request,
        ))
    }
    pub(in crate::ui::shell::flow::behavior) fn accept(&mut self, saved: Value) {
        self.schema = saved["schema"].clone();
        self.saved = saved;
        self.undo.clear();
        self.redo.clear();
    }
}
fn update(s: &mut Studio, cx: &mut Context<Studio>, op: impl FnOnce(&mut Config)) {
    s.edit_behavior(cx, |b, _| {
        if let Some(c) = b.assets.panel.as_mut() {
            op(c)
        }
    })
}
fn custom(s: &mut Studio, cx: &mut Context<Studio>) {
    let Some(project) = s.asset_project().map(str::to_owned) else {
        return;
    };
    let Some(c) = s
        .shell
        .flow
        .behavior
        .as_ref()
        .and_then(|b| b.assets.panel.as_ref())
    else {
        return;
    };
    if !c.schema.is_null() {
        return;
    }
    if let Some(schema) = c
        .library
        .as_ref()
        .map(|lib| lib["schema"].clone())
        .or_else(|| c.saved.get("schema").filter(|v| !v.is_null()).cloned())
    {
        return update(s, cx, |c| c.mutate(|v| *v = schema));
    }
    s.service(
        cx,
        move |a| {
            let source = a.block_on(commands::panel_library(&a.state, project))?;
            Ok(json!({"schema":source["schema"],"dependency":source["dependency"]}))
        },
        |s, lib, cx| {
            update(s, cx, |c| {
                c.mutate(|v| *v = lib["schema"].clone());
                c.library = Some(lib)
            })
        },
    )
}
// PanelCanvas.vue moves a component to a gap in the pre-removal list.
// Power belongs to the header and is never an insertable row.
impl Config {
    fn insert_component(&mut self, key: &str, at: usize) {
        let mode = self.mode;
        if key == "power" || key.is_empty() {
            return;
        }
        self.mutate(|schema| {
            let Some(rows) = schema[mode].as_array_mut() else {
                return;
            };
            let mut idx = at.min(rows.len());
            if let Some(old) = rows.iter().position(|row| row == key) {
                rows.remove(old);
                if old < idx {
                    idx -= 1
                }
            } else if rows.len() >= 48 {
                return;
            }
            rows.insert(idx, json!(key));
        });
        self.selected = Some(key.to_string())
    }
}
#[derive(Clone)]
struct Slot {
    id: String,
    name: String,
    color: u32,
}
impl Render for Slot {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded(px(4.))
            .p_2()
            .bg(rgb(self.color))
            .text_color(rgb(0xffffff))
            .child(self.name.clone())
    }
}
fn drag(source: &Slot, _: Point<Pixels>, _: &mut Window, cx: &mut App) -> Entity<Slot> {
    cx.new(|_| source.clone())
}
fn gap(index: usize, p: Palette, cx: &Context<Studio>) -> Stateful<Div> {
    div()
        .id(("panel-gap", index))
        .debug_selector(move || format!("panel-gap-{index}"))
        .h(px(9.))
        .w_full()
        .flex_none()
        .drag_over::<Slot>(move |v, _, _, _| v.bg(rgb(p.primary)))
        .on_drop(cx.listener(move |s, data: &Slot, _, cx| {
            update(s, cx, |c| c.insert_component(&data.id, index))
        }))
}
// PanelCanvas.vue and panel-editor/native/fixture.js createComboData.
// This is preview-only data. It is never serialized in panel_project_save.
fn fixture(key: &str, closed: bool, fusion: usize) -> Option<(&'static str, Option<f32>)> {
    if closed {
        return None;
    }
    Some(match key {
        "maintenance" => ("§450", None),
        "residents" => ("40 / 60", Some(40. / 60.)),
        "workers" => ("25 / 34", Some(25. / 34.)),
        "shoppers" => ("14 / 175", Some(14. / 175.)),
        "hotel-guests" | "hotel-occupancy" => ("12 / 68", Some(12. / 68.)),
        "students" => ("50 / 250", Some(0.2)),
        "profit-index" => ("60 / 58", None),
        "density-profit" | "density-happiness" => ("60%", Some(0.6)),
        "tourists" => ("8 · 4 · 2", None),
        "workers-by-wealth" => ("80/100 · 32/50 · 0/0", None),
        "park-visitors" => ("9 · 3 · 1", None),
        "fusion-charge" => match fusion {
            1 => ("220,000 / 400,000", Some(0.55)),
            2 => ("400,000 / 400,000", Some(1.)),
            _ => ("0 / 400,000", Some(0.)),
        },
        "fusion-generation" => {
            if fusion == 2 {
                ("13,334", Some(1.))
            } else {
                ("0", Some(0.))
            }
        }
        _ => return None,
    })
}
fn group_name(key: &str, l: Locale) -> &str {
    match key {
        "common" => l.t("通用", "Common"),
        "park" => l.t("公园", "Park"),
        "residence" => l.t("住宅", "Residence"),
        "commercial" => l.t("商业", "Commercial"),
        "hotel" => l.t("酒店", "Hotel"),
        "controlnet" => "ControlNet",
        "fusion-power" => l.t("融合发电", "Fusion power"),
        "casino" => l.t("博彩", "Gambling"),
        "tourism" => l.t("观光", "Tourism"),
        "education" => l.t("教育", "Education"),
        "office" => l.t("办公", "Office"),
        "tree" => l.t("树木", "Trees"),
        "landvalue" => l.t("地价增益", "Land-value boost"),
        _ => key,
    }
}
pub(super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut card = panel(p).flex_none();
    let Some(c) = &b.assets.panel else {
        return card.child(
            muted(
                p,
                b.assets.panel_error.clone().unwrap_or_else(|| {
                    l.t("无法读取建筑面板。", "Could not read building panels.")
                        .into()
                }),
            )
            .text_color(rgb(p.danger)),
        );
    };
    let on = !c.schema.is_null();
    let mut tools = row()
        .flex_wrap()
        .child(ctl(
            "panel-inherit",
            l.t("继承建筑配方", "Inherit building recipe"),
            !on,
            cx,
            |s, _, cx| update(s, cx, |c| c.mutate(|v| *v = Value::Null)),
        ))
        .child(
            ctl(
                "panel-custom",
                l.t("自定义面板", "Custom panel"),
                on,
                cx,
                |s, _, cx| custom(s, cx),
            )
            .debug_selector(|| "panel-custom".into()),
        );
    if !c.undo.is_empty() {
        tools = tools.child(ctl(
            "panel-undo",
            l.t("撤销", "Undo"),
            false,
            cx,
            |s, _, cx| update(s, cx, |c| c.history(false)),
        ))
    }
    if !c.redo.is_empty() {
        tools = tools.child(ctl(
            "panel-redo",
            l.t("重做", "Redo"),
            false,
            cx,
            |s, _, cx| update(s, cx, |c| c.history(true)),
        ))
    }
    if !on {
        return card.child(tools).child(muted(
            p,
            l.t(
                "未配置自定义面板，构建将使用继承配方。",
                "Builds use the inherited recipe until you configure a custom panel.",
            ),
        ));
    }
    for (mode, name) in [
        ("click", l.t("点击面板", "Click panel")),
        ("hover", l.t("悬停面板", "Hover panel")),
    ] {
        tools = tools.child(ctl(mode, name, mode == c.mode, cx, move |s, _, cx| {
            update(s, cx, |c| {
                c.mode = mode;
                c.selected = None
            })
        }));
    }
    card = card.child(tools).child(
        row()
            .flex_wrap()
            .child(
                Switch::new("panel-power")
                    .checked(c.schema["power"] == true)
                    .label(l.t("设施开关", "Facility power"))
                    .on_click(cx.listener(|s, on: &bool, _, cx| {
                        update(s, cx, |c| c.mutate(|v| v["power"] = json!(*on)))
                    })),
            )
            .child(
                Switch::new("panel-closed")
                    .checked(c.closed)
                    .label(l.t("预览关闭状态", "Preview closed state"))
                    .on_click(cx.listener(|s, on: &bool, _, cx| update(s, cx, |c| c.closed = *on))),
            ),
    );
    if let Some(path) = c.saved["schemaPath"].as_str() {
        card = card.child(muted(p, path.to_owned()));
    }
    let catalog = available(&b.draft.data);
    let mode = c.mode;
    let rows = array(&c.schema[mode]);
    let title = b.draft.data["menu"]["label"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| l.t("建筑面板", "Building panel"));
    let mut preview = panel(p).flex_1().child(
        row()
            .justify_between()
            .child(heading(title.to_owned()))
            .child(muted(
                p,
                if c.closed {
                    l.t("已关闭", "Closed")
                } else {
                    l.t("运行中", "Operating")
                },
            )),
    );
    preview = preview.child(muted(
        p,
        l.t(
            "模拟统计仅用于面板预览。",
            "Sample statistics are for panel preview only.",
        ),
    ));
    if !c.closed
        && rows
            .iter()
            .any(|v| v.as_str().is_some_and(|k| k.starts_with("fusion-")))
    {
        let mut statuses = row().flex_wrap();
        for (i, name) in [
            l.t("等待点火", "Ready to ignite"),
            l.t("充电中", "Charging"),
            l.t("运行中", "Running"),
        ]
        .into_iter()
        .enumerate()
        {
            statuses = statuses.child(ctl(
                ("fusion-stage", i),
                name,
                c.fusion == i,
                cx,
                move |s, _, cx| update(s, cx, |c| c.fusion = i),
            ))
        }
        preview = preview.child(statuses)
    }
    let mut scale = row().flex_wrap();
    for (i, factor, name) in [
        (0usize, 1. / 1.2, "−"),
        (1, 1.2, "+"),
        (2, 0., l.t("适应画布", "Fit")),
    ] {
        scale = scale.child(ctl(("panel-zoom", i), name, false, cx, move |s, _, cx| {
            update(s, cx, |c| {
                c.zoom = if factor == 0. {
                    1.
                } else {
                    (c.zoom * factor).clamp(0.25, 3.)
                }
            })
        }));
    }
    let mut canvas = stack()
        .id("panel-viewport")
        .overflow_y_scroll()
        .max_h(px(380.))
        .w_full()
        .gap_0()
        .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
            if e.modifiers.control {
                cx.stop_propagation();
                update(s, cx, |c| {
                    let amount = f32::from(e.delta.pixel_delta(px(20.)).y);
                    c.zoom = (c.zoom * (amount * 0.0015).exp()).clamp(0.25, 3.)
                })
            }
        }));
    preview = preview.child(scale.child(muted(p, format!("{:.0}%", 100. * c.zoom))));
    for (index, v) in rows.iter().enumerate() {
        let key = v.as_str().unwrap_or_default();
        let ok = catalog.iter().any(|c| c.id == key);
        let mut line = row().flex_wrap().child(
            div()
                .min_w_0()
                .flex_1()
                .text_color(rgb(if ok { p.ink } else { p.danger }))
                .child(label(key, l)),
        );
        if ok && let Some((caption, progress)) = fixture(key, c.closed, c.fusion) {
            let mut meter = stack().gap_1().child(muted(p, caption));
            if let Some(n) = progress {
                meter = meter.child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded(px(2.))
                        .bg(rgb(p.line))
                        .child(div().h_full().w(relative(n)).bg(rgb(p.primary))),
                )
            }
            line = line.child(meter)
        }
        for (slot, dest, icon) in [
            (0, index.checked_sub(1), "↑"),
            (1, (index + 1 < rows.len()).then_some(index + 1), "↓"),
            (2, None, "×"),
        ] {
            if slot < 2 && dest.is_none() {
                continue;
            }
            line = line.child(ctl(
                ("panel-slot", 3 * index + slot),
                icon,
                false,
                cx,
                move |s, _, cx| {
                    update(s, cx, |c| {
                        c.mutate(|v| {
                            if let Some(rows) =
                                v[mode].as_array_mut().filter(|rows| index < rows.len())
                            {
                                if let Some(dest) = dest.filter(|dest| *dest < rows.len()) {
                                    rows.swap(index, dest)
                                } else {
                                    rows.remove(index);
                                }
                            }
                        })
                    })
                },
            ));
        }
        let module = Slot {
            id: key.to_owned(),
            name: label(key, l),
            color: p.primary,
        };
        let selected = c.selected.as_deref() == Some(key);
        let pick = module.id.clone();
        let id = module.id.clone();
        let control = line
            .id(("panel-component", index))
            .debug_selector(move || format!("panel-component-{index}"))
            .focusable()
            .cursor_pointer()
            .flex_none()
            .min_h(px(36. * c.zoom))
            .text_size(px((14. * c.zoom).clamp(9., 32.)))
            .when(selected, |v| v.bg(rgb(p.active)))
            .on_drag(module, drag)
            .on_drop(cx.listener(move |s, slot: &Slot, _, cx| {
                update(s, cx, |c| c.insert_component(&slot.id, index))
            }))
            .on_click(
                cx.listener(move |s, _, _, cx| update(s, cx, |c| c.selected = Some(pick.clone()))),
            )
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                match e.keystroke.key.as_str() {
                    "up" => update(s, cx, |c| c.insert_component(&id, index.saturating_sub(1))),
                    "down" => update(s, cx, |c| c.insert_component(&id, index + 2)),
                    "enter" | "space" => update(s, cx, |c| c.selected = Some(id.clone())),
                    "delete" | "backspace" => update(s, cx, |c| {
                        c.mutate(|v| {
                            if let Some(rows) = v[mode].as_array_mut() {
                                rows.retain(|v| v != &id)
                            }
                        });
                        c.selected = None
                    }),
                    _ => return,
                }
                w.prevent_default();
                cx.stop_propagation()
            }));
        canvas = canvas.child(gap(index, p, cx)).child(control);
    }
    preview = preview.child(canvas.child(gap(rows.len(), p, cx)));
    let mut library = panel(p)
        .flex_1()
        .child(heading(l.t("控件组件库", "Component library")));
    let mut groups = Vec::new();
    for component in &catalog {
        if !groups.contains(&component.group.as_str()) {
            groups.push(component.group.as_str())
        }
    }
    for group in groups {
        library = library.child(muted(p, group_name(group, l).to_owned()));
        for (i, component) in catalog.iter().enumerate().filter(|(_, c)| c.group == group) {
            let id = component.id.clone();
            let present = rows.iter().any(|v| v == &id);
            let title = label(&id, l);
            let module = Slot {
                id: id.clone(),
                name: title.clone(),
                color: p.primary,
            };
            library = library.child(
                item(("panel-add", i), present, cx, move |s, _, cx| {
                    update(s, cx, |c| {
                        c.mutate(|v| {
                            if let Some(rows) = v[mode].as_array_mut()
                                && rows.len() < 48
                                && !rows.iter().any(|v| v == &id)
                            {
                                rows.push(json!(id));
                            }
                        })
                    })
                })
                .on_drag(module, drag)
                .child(format!("{} {title}", if present { "✓" } else { "+" })),
            );
        }
    }
    if ["hover", "click"].iter().any(|&mode| {
        array(&c.schema[mode])
            .iter()
            .any(|v| !catalog.iter().any(|c| v == &c.id))
    }) {
        card=card.child(muted(p,l.t("部分控件缺少所需行为，请移除它们或恢复行为。","Some controls require missing behaviors. Remove those controls or restore the behaviors.")).text_color(rgb(p.danger)));
    }
    card.child(div().flex().gap_3().child(preview).child(library))
        .child(muted(
            p,
            l.t(
                "自定义面板使用游戏安装共用的一份 Uni Panel 运行库。",
                "Custom panels use one shared Uni Panel runtime per game installation.",
            ),
        ))
}

#[cfg(test)]
mod tests {
    use super::{Config, Locale, Value, add, available, components, json, label};

    #[test]
    fn studio_panel_follows_attached_building_behaviors_and_history() {
        assert_eq!(
            super::fixture("fusion-charge", false, 1).unwrap().1,
            Some(0.55)
        );
        assert_eq!(
            super::fixture("fusion-generation", false, 2).unwrap().0,
            "13,334"
        );
        assert!(super::fixture("fusion-charge", true, 2).is_none());
        for c in components() {
            assert_ne!(
                label(&c.id, Locale(true)),
                label(&c.id, Locale(false)),
                "{}",
                c.id
            );
        }
        let mut doc = json!({});
        add(&mut doc, "park", Locale(false)).unwrap();
        let catalog = available(&doc);
        assert!(catalog.iter().any(|c| c.id == "park-visitors"));
        assert!(!catalog.iter().any(|c| c.id == "tourists"));
        let mut doc = json!({});
        add(&mut doc, "commercial", Locale(false)).unwrap();
        add(&mut doc, "office", Locale(false)).unwrap();
        let catalog = available(&doc);
        assert!(catalog.iter().any(|c| c.id == "tower-business-profit"));
        assert!(!catalog.iter().any(|c| c.id == "park-feedback"));
        let (_, a, project) = super::super::super::tests::isolated();
        let mut panel = Config::read(&a, &project).unwrap();
        assert!(!panel.dirty());
        panel.mutate(|schema| *schema = json!({"click":["maintenance"],"hover":[],"power":true}));
        panel.mutate(|schema| schema["hover"] = json!(["park-visitors"]));
        panel.history(false);
        assert_eq!(panel.schema["hover"], json!([]));
        panel.history(true);
        assert_eq!(
            panel.request().unwrap()["schema"]["hover"],
            json!(["park-visitors"])
        );
        panel.insert_component("park-visitors", 0);
        panel.insert_component("maintenance", 2);
        assert_eq!(
            panel.schema["click"],
            json!(["park-visitors", "maintenance"])
        );
        panel.insert_component("maintenance", 0);
        assert_eq!(
            panel.schema["click"],
            json!(["maintenance", "park-visitors"])
        );
        panel.history(false);
        assert_eq!(
            panel.schema["click"],
            json!(["park-visitors", "maintenance"])
        );
        assert_eq!(panel.schema["hover"], json!(["park-visitors"]));
        panel.mutate(|schema| *schema = Value::Null);
        assert!(!panel.dirty());
    }
}

#[cfg(all(test, feature = "overview-tests"))]
pub(super) fn exercise_canvas(view: &gpui::Entity<Studio>, cx: &mut gpui::VisualTestContext) {
    use gpui::MouseButton;
    // Test the canvas in isolation from the optional installation-side panel library.
    let test_schema = json!({"click":["maintenance","park-visitors"],"hover":[],"power":true});
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            update(s, cx, |c| c.mutate(|v| *v = test_schema.clone()))
        })
    });
    cx.run_until_parked();
    let rect = cx.debug_bounds("panel-component-0").unwrap();
    let start = gpui::point(rect.left() + px(12.), rect.center().y);
    let end = cx.debug_bounds("panel-gap-2").unwrap().center();
    let button = MouseButton::Left;
    cx.simulate_mouse_down(start, button, Default::default());
    cx.simulate_mouse_move(
        start + gpui::point(px(9.), px(2.)),
        button,
        Default::default(),
    );
    cx.simulate_mouse_move(end, button, Default::default());
    cx.simulate_mouse_up(end, button, Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            update(s, cx, |c| {
                assert_eq!(c.schema["click"], json!(["park-visitors", "maintenance"]));
                c.history(false);
                assert_eq!(c.schema, test_schema);
                c.history(false);
                assert!(!c.dirty());
            })
        })
    });
    cx.run_until_parked()
}

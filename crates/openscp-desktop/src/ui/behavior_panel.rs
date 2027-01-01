//! PanelProjectEditor.vue and panel-editor/model.ts. Use the same opt-in
//! library, ownership checks and content-addressed schema as the builder.
use super::*;
use service::asset_build_m1::panel::{Component, commands, components};
#[path = "behavior_panel_native.rs"]
mod native;
#[path = "behavior_panel_canvas.rs"]
mod native_canvas;
#[cfg(test)]
#[path = "behavior_panel_tests.rs"]
mod parity;

fn label(id: &str, l: Locale) -> String {
    match id {
        "power" => l.t("设施开关", "Facility power"),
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
        "controlnet-workers" => l.t("控制网到岗人数", "ControlNet workers"),
        "controlnet-production" => l.t("控制网传输与出售", "ControlNet transmission and sales"),
        "fusion-generation" => l.t("当前发电量", "Current power production"),
        "fusion-charge" => l.t("反应炉启动与售电", "Reactor startup and power sales"),
        "fusion-controlnet" => l.t("控制网连接", "ControlNet connection"),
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
    library: Option<Arc<Value>>,
    loading: Option<uuid::Uuid>,
    load_error: Option<String>,
    canvas: native_canvas::Canvas,
    collapsed: std::collections::HashSet<String>,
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
            loading: None,
            load_error: None,
            canvas: Default::default(),
            collapsed: Default::default(),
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
    pub(in crate::ui::shell::flow::behavior) fn loading(&self) -> bool {
        self.loading.is_some()
    }
    fn inherit(&mut self) {
        self.loading = None;
        self.load_error = None;
        self.selected = None;
        self.mutate(|v| *v = Value::Null);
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
                "dependency":self.library.as_deref().unwrap_or(&self.saved)["dependency"],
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
pub(super) fn custom(s: &mut Studio, cx: &mut Context<Studio>) {
    if s.shell.working {
        s.failed = Some(s.language.t(
            "项目正在处理其他操作，请稍后再打开自定义面板。",
            "Wait for the current project operation to finish before opening the custom panel.",
        ).into());
        cx.notify();
        return;
    }
    let Some(app) = s.shell.services.clone() else {
        return;
    };
    let Some(project) = s.asset_project().map(str::to_owned) else {
        return;
    };
    let ticket = uuid::Uuid::new_v4();
    let mut start = false;
    update(s, cx, |c| {
        if !c.schema.is_null() || c.loading() {
            return;
        }
        c.load_error = None;
        // Like usePanelProject.enable, prefer the authored layout after toggling back.
        if let Some(schema) = c
            .saved
            .get("schema")
            .filter(|v| !v.is_null())
            .cloned()
            .or_else(|| c.library.as_ref().map(|lib| lib["schema"].clone()))
        {
            c.mutate(|v| *v = schema);
        } else {
            c.loading = Some(ticket);
            start = true;
        }
    });
    if !start {
        return;
    }

    // A library read can hash several GB. Do not lock Studio, and never apply a
    // late response to a reopened project, another annex, or a cancelled choice.
    let task = cx
        .background_executor()
        .spawn(async move { load_library(&app, project) });
    cx.spawn(async move |this, cx| {
        let result = task.await;
        let _ = this.update(cx, |s, cx| {
            let Some(c) = s
                .shell
                .flow
                .behavior
                .as_mut()
                .and_then(|b| b.assets.panel.as_mut())
                .filter(|c| c.loading == Some(ticket))
            else {
                return;
            };
            c.loading = None;
            match result {
                Ok(lib) => {
                    c.mutate(|v| *v = lib["schema"].clone());
                    c.library = Some(lib);
                }
                Err(error) => c.load_error = Some(error),
            }
            cx.notify();
        });
    })
    .detach();
}

fn load_library(app: &Services, project: String) -> Result<Arc<Value>, String> {
    let mut lib = app
        .block_on(commands::panel_library(&app.state, project))
        .map_err(error_text)?;
    if !lib["schema"]["shell"].is_string() {
        return Err("PANEL_SHELL_INVALID".into());
    }
    native::localize_resources(&mut lib);
    Ok(Arc::new(lib))
}

// PanelCanvas.vue moves a component to a gap in the pre-removal list.
// Power belongs to the header and is never an insertable row.
impl Config {
    fn insert_component(&mut self, key: &str, at: usize) {
        let mode = self.mode;
        if key == "power" {
            self.mutate(|v| v["power"] = json!(true));
            self.selected = Some(key.into());
            return;
        }
        if key.is_empty() {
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
fn group_name(key: &str, l: Locale) -> &str {
    match key {
        "building-stats" => l.t("全楼统计", "Building statistics"),
        "common" => l.t("通用", "Common"),
        "park" => l.t("公园", "Park"),
        "residence" => l.t("住宅", "Residence"),
        "commercial" => l.t("商业", "Commercial"),
        "hotel" => l.t("酒店", "Hotel"),
        "controlnet" => l.t("控制网", "ControlNet"),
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
        return card.child(crate::ui::feedback::banner(
            p,
            b.assets
                .panel_error
                .as_deref()
                .unwrap_or("panel_project_failed"),
        ));
    };
    let on = !c.schema.is_null() || c.loading();
    let mut tools = row()
        .flex_wrap()
        .child(ctl(
            "panel-inherit",
            l.t("继承建筑配方", "Inherit building recipe"),
            !on,
            cx,
            |s, _, cx| update(s, cx, Config::inherit),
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
    if c.loading() {
        return card.child(tools).child(
            muted(
                p,
                l.t(
                    "正在加载原版控件和语言包，首次打开需要一些时间。",
                    "Loading game controls and language files. The first load may take a moment.",
                ),
            )
            .debug_selector(|| "panel-loading".into()),
        );
    }
    if let Some(error) = &c.load_error {
        return card
            .child(tools)
            .child(crate::ui::feedback::banner(p, error))
            .child(row().child(ctl(
                "panel-load-retry",
                l.t("重新加载", "Retry"),
                false,
                cx,
                |s, _, cx| custom(s, cx),
            )));
    }
    if !c.undo.is_empty() {
        tools = tools.child(
            ctl(
                "panel-undo",
                l.t("撤销", "Undo"),
                false,
                cx,
                |s, _, cx| update(s, cx, |c| c.history(false)),
            )
            .debug_selector(|| "panel-undo".into()),
        )
    }
    if !c.redo.is_empty() {
        tools = tools.child(
            ctl(
                "panel-redo",
                l.t("重做", "Redo"),
                false,
                cx,
                |s, _, cx| update(s, cx, |c| c.history(true)),
            )
            .debug_selector(|| "panel-redo".into()),
        )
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
        tools = tools.child(
            ctl(mode, name, mode == c.mode, cx, move |s, _, cx| {
                update(s, cx, |c| {
                    c.mode = mode;
                    c.selected = None
                })
            })
            .debug_selector(move || format!("panel-mode-{mode}")),
        );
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
    if let Some(lang) = c
        .library
        .as_ref()
        .and_then(|lib| lib["singleLocale"].as_str())
        && lang != l.t("zh-CN", "en-US")
    {
        card = card.child(muted(p, l.t(
            "当前游戏只提供英文文本。原版控件保留英文，自定义控件使用中文。",
            "This installation only provides Chinese game text. Built-in controls use Chinese and custom controls use English.",
        )));
    }
    if let Some(path) = c.saved["schemaPath"].as_str() {
        card = card.child(
            row()
                .flex_none()
                .min_w_0()
                .child(path_text(p, "asset-panel-schema-path", path).text_color(rgb(p.muted))),
        );
    }
    let catalog = available(&b.draft.data);
    let mode = c.mode;
    let rows = array(&c.schema[mode]);
    let manifest = b.assets.manifest.current(cx);
    let title = b.draft.data["menu"]["label"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| manifest["name"].as_str())
        .unwrap_or_else(|| l.t("建筑面板", "Building panel"));
    let mut preview = panel(p).p_1().gap_1().flex_1().min_w_0();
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
            statuses = statuses.child(
                ctl(
                    ("fusion-stage", i),
                    name,
                    c.fusion == i,
                    cx,
                    move |s, _, cx| update(s, cx, |c| c.fusion = i),
                )
                .debug_selector(move || format!("panel-stage-{i}")),
            )
        }
        preview = preview.child(statuses)
    }
    let mut scale = row().flex_wrap();
    for (i, factor, name) in [
        (0usize, 1. / 1.2, "−"),
        (1, 1.2, "+"),
        (2, 0., l.t("适应画布", "Fit")),
    ] {
        scale = scale.child(
            ctl(("panel-zoom", i), name, false, cx, move |s, _, cx| {
                update(s, cx, |c| c.zoom_by(factor, None))
            })
            .debug_selector(move || format!("panel-zoom-{i}")),
        );
    }
    if let Some(key) = c.selected.clone().filter(|k| {
        if k == "power" {
            c.schema["power"] == true
        } else {
            rows.iter().any(|v| v == k)
        }
    }) {
        let mut actions = row().flex_wrap();
        if let Some(at) = rows.iter().position(|v| v == &key) {
            for (i, allowed, to, caption) in [
                (0usize, at > 0, at.saturating_sub(1), l.t("上移", "Move up")),
                (1, at + 1 < rows.len(), at + 2, l.t("下移", "Move down")),
            ] {
                if allowed {
                    let k = key.clone();
                    actions = actions.child(ctl(
                        ("panel-order", i),
                        caption,
                        false,
                        cx,
                        move |s, _, cx| update(s, cx, |c| c.insert_component(&k, to)),
                    ));
                }
            }
        }
        scale = scale.child(muted(p, label(&key, l))).child(
            actions.child(
                ctl(
                    "panel-remove",
                    l.t("删除控件", "Remove block"),
                    false,
                    cx,
                    move |s, _, cx| update(s, cx, |c| c.delete(&key)),
                )
                .debug_selector(|| "panel-remove".into()),
            ),
        );
    }
    preview = preview.child(scale.child(muted(p, format!("{:.0}%", 100. * c.zoom))));
    if c.schema["shell"].is_string() {
        preview = preview.child(native_canvas::draw(b, c, title, p, cx));
    } else {
        // Keep invalid legacy schemas editable even without an identifiable shell.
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
                .focus(|d| p.focused_control(d))
                .cursor_pointer()
                .map(crate::ui::pressable)
                .flex_none()
                .min_h(px(36. * c.zoom))
                .text_size(px((14. * c.zoom).clamp(9., 32.)))
                .when(selected, |v| v.bg(rgb(p.active)))
                .on_drag(module, drag)
                .on_drop(cx.listener(move |s, slot: &Slot, _, cx| {
                    update(s, cx, |c| c.insert_component(&slot.id, index))
                }))
                .on_click(cx.listener(move |s, _, _, cx| {
                    update(s, cx, |c| c.selected = Some(pick.clone()))
                }))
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
    }
    let mut library = panel(p)
        .p_1()
        .gap_1()
        .w(relative(0.36))
        .min_w(px(106.))
        .max_w(px(270.))
        .flex_none()
        .id("panel-library")
        .max_h(px(520.))
        .overflow_y_scroll()
        .child(heading(l.t("控件组件库", "Component library")));
    let leaves = nodes(&b.draft.data)
        .iter()
        .filter(|n| n["kind"] == "behavior-leaf" && attached(&b.draft.data, n))
        .map(|n| kind(&b.draft.data, n))
        .collect::<Vec<_>>();
    let mapped = |component: &Component| -> String {
        match component.id.as_str() {
            "tower-business-profit" | "workers-by-wealth" => "building-stats".into(),
            "profit-index" if leaves.contains(&"commercial") => "commercial".into(),
            _ => component.group.clone(),
        }
    };
    let metrics =
        serde_json::from_str::<Value>(include_str!("../../../../src/lib/panel-messages.json"))
            .unwrap_or_default();
    let mut groups = vec![String::from("common")];
    for &key in &leaves {
        if !groups.iter().any(|k| k == key) {
            groups.push(key.to_owned());
        }
    }
    for component in &catalog {
        if !groups.contains(&mapped(component)) {
            groups.push(mapped(component))
        }
    }
    for (n, group) in groups.into_iter().enumerate() {
        let open = !c.collapsed.contains(&group);
        let name = group.clone();
        library = library.child(ctl(
            ("panel-group", n),
            format!("{} {}", if open { "▾" } else { "▸" }, group_name(&group, l)),
            false,
            cx,
            move |s, _, cx| {
                update(s, cx, |c| {
                    if open {
                        c.collapsed.insert(name.clone());
                    } else {
                        c.collapsed.remove(&name);
                    }
                })
            },
        ));
        if !open {
            continue;
        }
        let mut empty = true;
        for (i, component) in catalog
            .iter()
            .enumerate()
            .filter(|(_, c)| mapped(c) == group)
        {
            empty = false;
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
                        if present {
                            c.selected = Some(id.clone())
                        } else {
                            c.insert_component(&id, usize::MAX)
                        }
                    })
                })
                .debug_selector(move || format!("panel-library-{i}"))
                .on_drag(module, drag)
                .child(format!("{} {title}", if present { "✓" } else { "+" })),
            );
            let hint = match component.id.as_str() {
                "profit" => "dailyProfitHint",
                "profit-index" => "profitIndexHint",
                "tourism-profit" => "tourismProfitHint",
                "tourism-revenue" => "tourismRevenueHint",
                "tower-business-profit" => "sharedBusinessProfitHint",
                "workers-by-wealth" => "buildingWorkersHint",
                _ => "",
            };
            if let Some(message) = metrics[l.t("zh-CN", "en-US")][hint].as_str() {
                library = library.child(muted(p, message.to_owned()));
            }
        }
        if group == "common" {
            let name = label("power", l);
            library = library.child(
                item("add-power", c.schema["power"] == true, cx, |s, _, cx| {
                    update(s, cx, |c| c.insert_component("power", 0))
                })
                .on_drag(
                    Slot {
                        id: "power".into(),
                        name: name.clone(),
                        color: p.primary,
                    },
                    drag,
                )
                .child(name),
            );
        } else if empty {
            library = library.child(muted(
                p,
                l.t(
                    "此行为没有独立的面板控件。",
                    "This behavior has no separate panel component.",
                ),
            ));
        }
    }
    if ["hover", "click"].iter().any(|&mode| {
        array(&c.schema[mode])
            .iter()
            .any(|v| !catalog.iter().any(|c| v == &c.id))
    }) {
        card=card.child(muted(p,l.t("部分控件缺少所需行为，请移除它们或恢复行为。","Some controls require missing behaviors. Remove those controls or restore the behaviors.")).text_color(rgb(p.danger)));
    }
    card.child(div().flex().w_full().gap_1().child(preview).child(library))
        .child(muted(p,l.t("预览使用本机游戏包与模拟统计。画布缩放不改变游戏面板尺寸。","The preview uses local packages and simulated statistics. Canvas zoom does not affect in-game dimensions.")))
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

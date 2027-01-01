//! Parameter controls mirror logicGraph.ts and the per-leaf editors.
//! Missing optional numbers are inherited. Opening the form never fills
//! defaults into an existing project or replaces nested sibling properties.
use super::*;
#[path = "behavior_schedule.rs"]
pub(super) mod schedule;
#[path = "behavior_leaf.rs"]
pub(super) mod sheet;
#[path = "behavior_templates.rs"]
mod templates;
type Text = &'static str;
type Choice = (Text, Text, Text);
#[derive(Clone, Copy)]
enum Format {
    Integer(i64, i64),
    Amount,
    Decimal(f64, f64),
    String,
    Schedule,
    Switch(bool),
    Choice(&'static [Choice]),
}
#[derive(Clone, Copy)]
struct Spec {
    key: Text,
    title: Text,
    fmt: Format,
}
const MODES: &[Choice] = &[
    ("inherit", "继承", "Inherit"),
    ("explicit", "自定义", "Custom"),
];
const COMMERCIAL: &[Choice] = &[
    ("ground-mall-mixed-v1", "混合商场", "Mixed mall"),
    ("ground-megatower-mall-w2-v1", "商场 W2", "Mall W2"),
    ("ground-commercial-w1-v1", "商业 W1", "Retail W1"),
    ("ground-commercial-w2-v1", "商业 W2", "Retail W2"),
    ("ground-commercial-w3-v1", "商业 W3", "Retail W3"),
];
const RESIDENCE: &[Choice] = &[
    (
        "ground-residence-w1-v1",
        "低收入住宅 ($)",
        "Low-wealth residence ($)",
    ),
    (
        "ground-residence-w2-v1",
        "中收入住宅 ($$)",
        "Medium-wealth residence ($$)",
    ),
    (
        "ground-residence-w3-v1",
        "高收入住宅 ($$$)",
        "High-wealth residence ($$$)",
    ),
    (
        "ground-residence-w1-d3-v1",
        "低收入高密住宅 ($)",
        "High-density low-wealth residence ($)",
    ),
    ("copan-residence-v1", "科潘大厦", "Copan Building"),
    (
        "megatower-residence-v1",
        "超级巨塔 § 公寓",
        "MegaTower § apartment",
    ),
];
fn specs(k: &str, v: &Value, l: Locale) -> Vec<Spec> {
    use Format::*;
    let spec = |key, title, fmt| Spec { key, title, fmt };
    let n = |key: &'static str, title| {
        let fmt = match k {
            "casino" | "controlnet" => Integer(0, 10_000),
            "park" => Integer(1, 100_000),
            "commercial" => Integer(if key.starts_with("goods") { 1 } else { 0 }, 100_000),
            "residence" if key == "happinessCapacity" => Integer(1, 1_100_000),
            "residence" if key == "happinessInitial" => Integer(0, 1_100_000),
            INFO if key == "openingMinimum" => {
                let jobs = tier_total(v).or_else(|| v["workers"].as_i64()).unwrap_or(0).clamp(0, 100_000);
                Integer(i64::from(jobs > 0), jobs)
            }
            INFO | "residence" | "office" => Integer(0, 100_000),
            "landvalue" => Decimal(-100_000., 100_000.),
            "tourism" if key == "attraction" || key.starts_with("income") => Decimal(0., 100_000.),
            "tourism" => Integer(if key == "shoppers" { 1 } else { 0 }, 100_000),
            _ => Integer(0, 16_777_216),
        };
        spec(key, title, fmt)
    };
    let level = |key, title| spec(key, title, Integer(1, 3));
    let jobs = [
        n("jobsW1", l.t("岗位 W1", "Jobs W1")),
        n("jobsW2", l.t("岗位 W2", "Jobs W2")),
        n("jobsW3", l.t("岗位 W3", "Jobs W3")),
    ];
    let income = [
        n("incomeW1", l.t("收入 W1", "Income W1")),
        n("incomeW2", l.t("收入 W2", "Income W2")),
        n("incomeW3", l.t("收入 W3", "Income W3")),
    ];
    let mut list = match k {
        INFO => vec![
            n("workers", l.t("劳工总数", "Total workers")),
            n("w1", l.t("低收入劳工 W1", "Low wealth W1")),
            n("w2", l.t("中收入劳工 W2", "Medium wealth W2")),
            n("w3", l.t("高收入劳工 W3", "High wealth W3")),
            n("openingMinimum", l.t("最小开工人数", "Minimum to open")),
            spec("schedule", l.t("八班排班", "Eight shifts"), Schedule),
        ],
        CORE => {
            let mut modes = vec![spec(
                "composition",
                l.t("行为组合", "Composition"),
                Choice(&[
                    ("shared", "共享", "Shared"),
                    ("independent-v1", "独立组件", "Independent"),
                ]),
            )];
            for (kind, mode, title, amount, rate) in [
                (
                    "power",
                    "power.mode",
                    l.t("电力", "Power"),
                    "power.amount",
                    "power.rate",
                ),
                (
                    "water",
                    "water.mode",
                    l.t("用水", "Water"),
                    "water.amount",
                    "water.rate",
                ),
                (
                    "garbage",
                    "garbage.mode",
                    l.t("垃圾", "Garbage"),
                    "garbage.amount",
                    "garbage.rate",
                ),
            ] {
                modes.push(spec(mode, title, Choice(MODES)));
                if v[kind]["mode"] == "explicit" {
                    let amount_label = if kind == "garbage" {
                        l.t("垃圾生成量", "Garbage generation amount")
                    } else {
                        l.t("单次消费量", "Consumption per cycle")
                    };
                    modes.push(spec(amount, amount_label, Amount));
                    if kind == "garbage" {
                        continue;
                    }
                    modes.push(spec(
                        rate,
                        l.t(
                            "消费间隔（游戏分钟）",
                            "Consumption interval (game minutes)",
                        ),
                        Integer(1, 16_777_216),
                    ))
                }
            }
            modes
        }
        "education" => vec![
            spec(
                "capacity",
                l.t("学生容量", "Capacity"),
                Integer(1, 16_777_216),
            ),
            spec("walkPath", l.t("步行路径", "Walk path"), Switch(true)),
            spec("servicePath", l.t("服务路径", "Service path"), Switch(true)),
            spec(
                "pedestrianPath",
                l.t("行人路径", "Pedestrian path"),
                Switch(false),
            ),
            spec(
                "presentationPackage",
                l.t("展示包", "Presentation package"),
                String,
            ),
            spec(
                "presentationUnit",
                l.t("展示单元", "Presentation unit"),
                String,
            ),
            spec("boardInstance", l.t("面板实例", "Board instance"), String),
            spec(
                "signatureBundles",
                l.t("特征行为包", "Signature bundles"),
                String,
            ),
            spec("removeBundles", l.t("移除行为包", "Remove bundles"), String),
            spec("titleOverride", l.t("自定义标题", "Custom title"), String),
        ],
        "tourism" => vec![
            spec(
                "tourismProfile",
                l.t("观光模板", "Tourism profile"),
                Choice(&[
                    ("native-tourism-v1", "原版观光", "Native tourism"),
                    ("", "旧版模板", "Legacy template"),
                ]),
            ),
            spec("lodging", l.t("提供住宿", "Lodging"), Switch(false)),
            n("attraction", l.t("吸引力", "Attraction")),
            n("shoppers", l.t("购物者", "Shoppers")),
            n("quotaW1", l.t("配额 W1", "Quota W1")),
            n("quotaW2", l.t("配额 W2", "Quota W2")),
            n("quotaW3", l.t("配额 W3", "Quota W3")),
            spec(
                "templateInstance",
                l.t("模板实例", "Template instance"),
                String,
            ),
        ],
        "residence" => vec![
            spec(
                "residenceProfile",
                l.t("入住配方", "Move-in recipe"),
                Choice(RESIDENCE),
            ),
            spec("population", l.t("人口", "Population"), Integer(1, 100_000)),
            n("residentWorkers", l.t("居民劳工", "Resident workers")),
            n("residentShoppers", l.t("居民购物者", "Resident shoppers")),
            n("residentChildren", l.t("儿童", "Children")),
            n("happinessInitial", l.t("初始幸福度", "Initial happiness")),
            n("happinessCapacity", l.t("幸福度上限", "Happiness capacity")),
        ],
        "commercial" => vec![
            spec(
                "commercialProfile",
                l.t("商业模板", "Commercial profile"),
                Choice(COMMERCIAL),
            ),
            n("shoppersW1", l.t("购物者 W1", "Shoppers W1")),
            n("shoppersW2", l.t("购物者 W2", "Shoppers W2")),
            n("shoppersW3", l.t("购物者 W3", "Shoppers W3")),
            n("goodsW1", l.t("商品 W1", "Goods W1")),
            n("goodsW2", l.t("商品 W2", "Goods W2")),
            n("goodsW3", l.t("商品 W3", "Goods W3")),
            n("shoppers", l.t("购物者合计", "Total shoppers")),
            n("goods", l.t("商品合计", "Total goods")),
        ],
        "office" => vec![],
        "hotel" => vec![
            spec("rooms", l.t("房间数", "Rooms"), Integer(1, 1000)),
            level("wealth", l.t("收入档", "Wealth level")),
        ],
        "park" => vec![
            n("residentCapacity", l.t("居民接待容量", "Resident capacity")),
            n("childrenCapacity", l.t("儿童接待容量", "Children capacity")),
            n(
                "visitBudget",
                l.t("每日服务额度（含收入档）", "Daily visit budget"),
            ),
        ],
        "landvalue" => vec![
            spec(
                "landValueProfile",
                l.t("地价模板", "Land value profile"),
                Choice(&[
                    ("copan-land-value-v1", "科潘", "Copan"),
                    ("", "旧版模板", "Legacy template"),
                ]),
            ),
            n("value", l.t("地价", "Land value")),
            level("wealth", l.t("收入档", "Wealth level")),
            n("value2", l.t("第二地价", "Second land value")),
            level("wealth2", l.t("第二收入档", "Second wealth level")),
        ],
        "fusion-power" => vec![
            spec(
                "requiresControlNet",
                l.t("需要控制网", "Requires ControlNet"),
                Switch(true),
            ),
            spec(
                "chargeCapacity",
                l.t("充电容量", "Charge capacity"),
                Integer(1, 10_000_000),
            ),
            spec(
                "generationAmount",
                l.t("发电量", "Generation"),
                Integer(1, 10_000_000),
            ),
        ],
        "controlnet" => vec![
            spec("weightW1", l.t("权重 W1", "Weight W1"), Integer(0, 100)),
            spec("weightW2", l.t("权重 W2", "Weight W2"), Integer(0, 100)),
            spec("weightW3", l.t("权重 W3", "Weight W3"), Integer(0, 100)),
        ],
        "tree" => vec![spec(
            "enabled",
            l.t("启用绿化", "Enable trees"),
            Switch(true),
        )],
        "casino" => vec![
            n("capacityW1", l.t("容量 W1", "Capacity W1")),
            n("capacityW2", l.t("容量 W2", "Capacity W2")),
            n("capacityW3", l.t("容量 W3", "Capacity W3")),
        ],
        _ => vec![],
    };
    if matches!(k, "tourism" | "casino") {
        list.extend(income)
    }
    if k == "controlnet" {
        list.extend(jobs)
    }
    if matches!(k, "office" | "commercial") {
        list.extend([
            n("allocation.w1", l.t("分配岗位 W1", "Allocated jobs W1")),
            n("allocation.w2", l.t("分配岗位 W2", "Allocated jobs W2")),
            n("allocation.w3", l.t("分配岗位 W3", "Allocated jobs W3")),
        ]);
    }
    if k == "park" {
        list.extend(
            [
                n("landValue", l.t("旧版地价", "Legacy land value")),
                n("landWealth", l.t("旧版收入档", "Legacy wealth")),
                n("landValue2", l.t("旧版第二地价", "Legacy second value")),
                n("landWealth2", l.t("旧版第二收入档", "Legacy second wealth")),
                n("attraction", l.t("旧版吸引力", "Legacy attraction")),
            ]
            .into_iter()
            .filter(|s| v.get(s.key).is_some()),
        )
    }
    list.retain(|s| match k {
        "commercial" => s.key.starts_with("goodsW") || s.key.starts_with("shoppersW") || s.key.starts_with("allocation."),
        "residence"
            if !v["residenceProfile"]
                .as_str()
                .is_some_and(|p| p.starts_with("ground-residence-")) =>
        {
            matches!(s.key, "population" | "residenceProfile")
        }
        "landvalue" if !v["landValueProfile"].is_null() => matches!(s.key, "value" | "value2"),
        "tourism" if !v["tourismProfile"].is_null() => {
            !matches!(s.key, "templateInstance" | "tourismProfile")
        }
        _ => true,
    });
    list
}
fn get<'a>(v: &'a Value, key: &str) -> &'a Value {
    if let Some((a, b)) = key.split_once('.') {
        &v[a][b]
    } else {
        &v[key]
    }
}
fn set(v: &mut Value, key: &str, mut value: Value) {
    if !v.is_null() && !v.is_object() {
        return;
    }
    templates::patch(v, key, &mut value);
    if let Some((a, b)) = key.split_once('.') {
        if v[a].is_null() || v[a].is_object() {
            if a == "allocation" && value.is_null() {
                if let Some(m) = v[a].as_object_mut() {
                    m.remove(b);
                }
            } else {
                v[a][b] = value
            }
        }
    } else if value.as_str() == Some("") && key.ends_with("Profile") {
        if let Some(m) = v.as_object_mut() {
            m.remove(key);
        }
    } else {
        v[key] = value;
        if matches!(key, "w1" | "w2" | "w3") && let Some(total) = tier_total(v) {
            v["workers"] = json!(total);
        }
    }
}
fn display(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Array(list) => list
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        _ => v.to_string(),
    }
}
impl Spec {
    fn parse(self, text: &str, l: Locale) -> Result<Value, String> {
        let input = text.trim();
        if matches!(self.fmt, Format::String) {
            return Ok(json!(text));
        }
        if input.is_empty() {
            return Ok(Value::Null);
        }
        match self.fmt {
            Format::Schedule => {
                let data = input
                    .split([',', '，', ' ', '\t'])
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| s.parse::<u16>().ok().filter(|i| *i <= 999))
                    .collect::<Vec<_>>();
                if data.len() != 8
                    || input
                        .split([',', '，', ' ', '\t'])
                        .filter(|s| !s.is_empty())
                        .count()
                        != 8
                {
                    return Err(l
                        .t(
                            "请输入 8 个 0 到 999 之间的整数，用逗号分隔。",
                            "Enter eight integers from 0 to 999, separated by commas.",
                        )
                        .into());
                }
                Ok(json!(data))
            }
            Format::Integer(min, max) => input
                .parse::<i64>()
                .ok()
                .filter(|n| (min..=max).contains(n))
                .map(|n| json!(n))
                .ok_or_else(|| {
                    format!(
                        "{}  ·  {min} – {max}",
                        l.t("请输入范围内的整数", "Expected an integer in range")
                    )
                }),
            Format::Decimal(min, max) => input
                .parse::<f64>()
                .ok()
                .filter(|n| (min..=max).contains(n))
                .map(|n| json!(n))
                .ok_or_else(|| {
                    format!(
                        "{}  ·  {min} – {max}",
                        l.t("请输入范围内的数值", "Expected a value in range")
                    )
                }),
            Format::Amount => input
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 1.)
                .map(|n| json!(n))
                .ok_or_else(|| l.t("用量至少为 1。", "Amount must be at least 1.").into()),
            _ => Err(l.t("参数无效。", "Invalid parameter.").into()),
        }
    }
}
pub(super) struct Edit {
    spec: Spec,
    original: String,
    input: Entity<InputState>,
}
impl Edit {
    pub(super) fn changed(&self, cx: &App) -> bool {
        val(&self.input, cx) != self.original
    }
    pub(super) fn apply(&self, current: &Value, cx: &App, l: Locale) -> Result<Value, String> {
        let mut updated = current.clone();
        set(
            &mut updated,
            self.spec.key,
            self.spec.parse(&val(&self.input, cx), l)?,
        );
        Ok(updated)
    }
}
// UtilityConsumerFields / GarbageBehaviorFields use inline numeric inputs.
// Share the pending edit with save, tab changes, undo and close protection.
#[derive(IntoElement)]
struct UtilityInput {
    owner: gpui::WeakEntity<Studio>,
    project: String,
    node: String,
    spec: Spec,
    text: String,
    hint: Text,
    busy: bool,
    editing: bool,
}
impl gpui::RenderOnce for UtilityInput {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui::Focusable;
        use gpui_component::input::InputEvent;
        let Self {
            owner,
            project,
            node,
            spec,
            text,
            hint,
            busy,
            editing,
        } = self;
        let key = spec.key;
        let id: gpui::SharedString = format!("behavior-utility/{project}/{node}/{key}").into();
        let target = owner.clone();
        let input = w
            .use_keyed_state(id, cx, |w, cx| {
                let field = cx.new(|cx| {
                    if !hint.is_empty() {
                        cx.observe_global_in::<Palette>(w, |v: &mut InputState, w, cx| {
                            let l = cx.global::<Palette>().language;
                            v.set_placeholder(
                                l.t("留空沿用原版间隔", "Leave blank for the native interval"),
                                w,
                                cx,
                            )
                        })
                        .detach();
                    }
                    InputState::new(w, cx)
                        .default_value(text.clone())
                        .placeholder(hint)
                });
                cx.subscribe(
                    &field,
                    move |_: &mut Entity<InputState>, input, event: &InputEvent, cx| {
                        if !matches!(
                            event,
                            InputEvent::Change | InputEvent::Blur | InputEvent::PressEnter { .. }
                        ) {
                            return;
                        }
                        let _ = target.update(cx, |s, cx| {
                            let Some(b) = s.shell.flow.behavior.as_mut() else {
                                return;
                            };
                            if b.project != project || b.draft.selected != node || s.shell.working {
                                return;
                            }
                            let own = b.edit.as_ref().is_some_and(|e| e.input == input);
                            if matches!(event, InputEvent::Change) {
                                let original =
                                    display(get(&b.draft.data["logic"]["params"][&node], key));
                                if val(&input, cx) == original {
                                    if own {
                                        b.edit = None;
                                        s.failed = None;
                                    }
                                    return;
                                }
                                if !own && b.edit.is_some() {
                                    return;
                                }
                                b.edit = Some(Edit {
                                    spec,
                                    original,
                                    input,
                                });
                                s.saved = false;
                                cx.notify();
                            } else if own {
                                s.edit_behavior(cx, |_, _| {});
                            }
                        });
                    },
                )
                .detach();
                field
            })
            .read(cx)
            .clone();
        if !editing
            && !input.read(cx).focus_handle(cx).is_focused(w)
            && input.read(cx).value().as_ref() != text
        {
            input.update(cx, |v, cx| v.set_value(text, w, cx));
        }

        div()
            .w_full()
            .debug_selector(move || format!("behavior-field-{key}"))
            .capture_any_mouse_down(move |_, _, cx| {
                // A pointer transfer may precede the previous InputState's Blur.
                // Never let the next editor replace a pending numeric edit.
                let _ = owner.update(cx, |s, cx| {
                    let pending = s.shell.flow.behavior.as_ref().and_then(|b| b.edit.as_ref());
                    if pending.is_some_and(|e| e.spec.key != key) {
                        s.edit_behavior(cx, |_, _| {});
                        if s.failed.is_some() {
                            cx.stop_propagation();
                        }
                    }
                });
            })
            .child(Input::new(&input).disabled(busy).w_full())
    }
}

fn patch(s: &mut Studio, cx: &mut Context<Studio>, key: &str, value: Value) {
    s.edit_behavior(cx, |b, _| {
        b.mutate(|d| set(&mut d.data["logic"]["params"][&d.selected], key, value))
    })
}
pub(super) fn form(b: &Behaviors, k: &str, busy: bool, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let params = &b.draft.data["logic"]["params"][&b.draft.selected];
    let info = nodes(&b.draft.data)
        .iter()
        .find(|n| n["kind"] == INFO)
        .map(|n| &b.draft.data["logic"]["params"][id(n)])
        .unwrap_or(&Value::Null);
    let fallback = templates::fallback(k, params, info);
    let mut result = stack().gap_1();
    if let Some(problem) = templates::issue(k, params, &fallback, l) {
        result = result.child(muted(p, problem).text_color(rgb(p.danger)))
    }
    if k == "commercial" {
        result = result.child(muted(
            p,
            format!(
                "{}   {}",
                l.t("购物者总数", "Total shoppers"),
                templates::total(
                    &fallback,
                    &fallback,
                    &["shoppersW1", "shoppersW2", "shoppersW3"]
                )
            ),
        ))
    }
    let fields = specs(k, params, l);
    for (i, spec) in fields.iter().copied().enumerate() {
        let key = spec.key;
        if k == CORE && key == "composition" && !params["composition"].is_string() {
            continue;
        }
        if k == INFO && key == "openingMinimum" && b.assets.child {
            continue;
        }
        if k == INFO && key == "workers" && let Some(total) = tier_total(params) {
            result = result.child(
                row().min_h(px(34.)).flex_none()
                    .child(div().w(px(158.)).flex_none().child(spec.title))
                    .child(heading(total.to_string()))
                    .child(muted(p, l.t("三档合计", "Sum of all tiers")))
            );
            continue;
        }
        if k == INFO && key == "schedule" {
            result = result
                .child(muted(p, l.t("上班时间排班", "Shift schedule")).mt_2())
                .child(schedule::view(params, busy, p, cx));
            continue;
        }
        if k == CORE
            && key.starts_with("power.")
            && nodes(&b.draft.data)
                .iter()
                .any(|n| kind(&b.draft.data, n) == "fusion-power")
        {
            if key == "power.mode" {
                result = result.child(muted(
                    p,
                    l.t(
                        "聚变发电自行管理电力。",
                        "Fusion power manages its own electricity supply.",
                    ),
                ));
            }
            continue;
        }
        let value = get(params, key);
        if k == CORE && key.ends_with(".mode") {
            use gpui_component::{
                Sizable,
                button::Button,
                menu::{DropdownMenu, PopupMenuItem},
            };
            let explicit = value == "explicit";
            let owner = cx.weak_entity();
            let options = [
                ("inherit", l.t("继承 donor", "Inherit donor")),
                ("explicit", l.t("显式写入", "Write values")),
            ];
            let select = Button::new(("asset-utility", i)).map(crate::ui::pressable)
                .small()
                .w_full()
                .disabled(busy)
                .label(options[usize::from(explicit)].1)
                .dropdown_caret(true)
                .dropdown_menu(move |mut menu, _, _| {
                    for (mode, title) in options {
                        let owner = owner.clone();
                        menu = menu.item(
                            PopupMenuItem::new(title)
                                .checked((mode == "explicit") == explicit)
                                .on_click(move |_, _, cx| {
                                    let _ =
                                        owner.update(cx, |s, cx| patch(s, cx, key, json!(mode)));
                                }),
                        );
                    }
                    menu
                });
            let hint = if key == "garbage.mode" {
                l.t("继承使用原建筑的生成量。显式写入只覆盖生成量，仍按原版周期生产和回收。","Inherit the source building’s amount or enter a custom amount. The native generation and recycling schedule still applies.")
            } else {
                l.t("只调整基底的消费量和间隔；水电库存上限按单次量的三倍派生。消费间隔沿用原版模拟时钟。","Changes consumption on the base only. Utility storage is three times the amount per cycle. Intervals use the native simulation clock.")
            };
            let mut card = panel(p)
                .p_2()
                .gap_2()
                .flex_none()
                .child(heading(spec.title).text_size(px(12.)))
                .child(
                    div()
                        .debug_selector(move || format!("asset-utility-{key}"))
                        .child(select),
                );
            let prefix = key.trim_end_matches("mode");
            for &number in fields[i + 1..]
                .iter()
                .take_while(|f| f.key.starts_with(prefix))
            {
                let hint = if number.key.ends_with(".rate") {
                    l.t("留空沿用原版间隔", "Leave blank for the native interval")
                } else {
                    ""
                };
                card = card.child(stack().gap_1().flex_none().child(number.title).child(
                    UtilityInput {
                        owner: cx.weak_entity(),
                        project: b.project.clone(),
                        node: b.draft.selected.clone(),
                        spec: number,
                        text: display(get(params, number.key)),
                        hint,
                        busy,
                        editing: b.edit.as_ref().is_some_and(|e| e.spec.key == number.key),
                    },
                ));
            }
            result = result.child(card.child(muted(p, hint)));
            continue;
        }
        if k == CORE && key.contains('.') {
            continue;
        }
        let line = row()
            .min_h(px(34.))
            .flex_none()
            .child(div().w(px(158.)).flex_none().child(spec.title));
        let line = match spec.fmt {
            Format::Switch(default) => line.child(
                Switch::new(("behavior-switch", i))
                    .checked(value.as_bool().unwrap_or(default))
                    .disabled(busy)
                    .on_click(cx.listener(move |s, checked: &bool, _, cx| {
                        patch(s, cx, key, json!(*checked))
                    })),
            ),
            Format::Choice(options) => {
                let mut choices = row().flex_wrap().flex_1();
                for (j, &(choice, zh, en)) in options.iter().enumerate() {
                    let current = value.as_str().unwrap_or(if key.ends_with(".mode") {
                        "inherit"
                    } else if key == "composition" {
                        "shared"
                    } else {
                        ""
                    });
                    choices = choices.child(ctl(
                        ("behavior-option", i * 16 + j),
                        l.t(zh, en),
                        choice == current,
                        cx,
                        move |s, _, cx| patch(s, cx, key, json!(choice)),
                    ))
                }
                line.child(choices)
            }
            _ => {
                if let Some(e) = &b.edit
                    && e.spec.key == key
                {
                    line.child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .debug_selector(move || format!("behavior-edit-{key}"))
                            .child(Input::new(&e.input).disabled(busy)),
                    )
                    .child(
                        ctl(
                            "behavior-apply",
                            l.t("应用", "Apply"),
                            true,
                            cx,
                            |s, _, cx| s.edit_behavior(cx, |_, _| {}),
                        )
                        .debug_selector(|| "behavior-apply".into()),
                    )
                    .child(ctl(
                        "behavior-cancel",
                        l.t("取消", "Cancel"),
                        false,
                        cx,
                        |s, _, cx| {
                            if !s.shell.working
                                && let Some(b) = s.shell.flow.behavior.as_mut()
                            {
                                b.edit = None;
                                s.failed = None;
                                cx.notify()
                            }
                        },
                    ))
                } else {
                    let text = display(value);
                    let content = if text.is_empty() {
                        let hint = display(get(&fallback, key));
                        muted(p, format!("{}   {}", l.t("默认", "Default"), hint))
                    } else {
                        div().child(text).truncate()
                    };
                    line.child(
                        item(("behavior-input", i), false, cx, move |s, w, cx| {
                            let mut ready = false;
                            s.edit_behavior(cx, |_, _| ready = true);
                            if ready && let Some(b) = s.shell.flow.behavior.as_mut() {
                                let original = display(get(
                                    &b.draft.data["logic"]["params"][&b.draft.selected],
                                    key,
                                ));
                                let input = field(w, cx, original.clone());
                                input.update(cx, |v, cx| v.focus(w, cx));
                                b.edit = Some(Edit {
                                    spec,
                                    input,
                                    original,
                                });
                            }
                        })
                        .debug_selector(move || format!("behavior-field-{key}"))
                        .flex_1()
                        .min_w_0()
                        .bg(rgb(p.bg))
                        .child(content),
                    )
                }
            }
        };
        result = result.child(line);
        if k == INFO && key == "w3" && tier_total(params).is_none() {
            result = result.child(muted(p, l.t(
                "三档未填全时，按总数计入低收入劳工。没有岗位的档位请填 0。",
                "Until all tiers are filled, the total goes to W1. Enter 0 for empty tiers.",
            )));
        }
    }
    result
}

/// ProjectConfigOverview reuses the editor's field order, labels and default choices.
pub(super) fn overview(k: &str, v: &Value, child: bool, l: Locale) -> Vec<(Text, String)> {
    specs(k, v, l)
        .into_iter()
        .filter(|spec| !child || spec.key != "openingMinimum")
        .map(|spec| {
            let value = get(v, spec.key);
            if k == INFO && spec.key == "workers" && let Some(total) = tier_total(v) {
                return (spec.title, total.to_string());
            }
            if k == INFO && spec.key == "openingMinimum" && value.is_null() {
                return (spec.title, display(&templates::fallback(k, v, v)[spec.key]));
            }
            let text = match spec.fmt {
                Format::Switch(default) => if value.as_bool().unwrap_or(default) {
                    l.t("开启", "On")
                } else {
                    l.t("关闭", "Off")
                }
                .to_owned(),
                Format::Choice(options) => {
                    let current = value.as_str().unwrap_or(if spec.key.ends_with(".mode") {
                        "inherit"
                    } else if spec.key == "composition" {
                        "shared"
                    } else {
                        ""
                    });
                    options
                        .iter()
                        .find(|o| o.0 == current)
                        .map(|&(_, zh, en)| l.t(zh, en))
                        .unwrap_or(current)
                        .to_owned()
                }
                _ if value.is_object() => String::new(),
                _ => display(value),
            };
            (spec.title, text)
        })
        .collect()
}

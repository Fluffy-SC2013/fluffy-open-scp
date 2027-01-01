//! BehaviorLeafSheet.vue: edit a private draft. Apply writes exactly one undo entry.
use super::*;
pub(in super::super) struct Leaf {
    key: String,
    k: String,
    draft: Value,
    inputs: Vec<(Text, Entity<InputState>, String)>,
}
impl Leaf {
    pub(in super::super) fn open(
        data: &Value,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Studio>,
        l: Locale,
    ) -> Self {
        let draft = data["logic"]["params"][key].clone();
        let k = draft["type"].as_str().unwrap_or_default().to_owned();
        let mut sheet = Self {
            key: key.into(),
            k,
            draft,
            inputs: vec![],
        };
        sheet.rebuild(w, cx, l);
        sheet
    }
    fn rebuild(&mut self, w: &mut Window, cx: &mut Context<Studio>, l: Locale) {
        let defaults = templates::fallback(&self.k, &self.draft, &Value::Null);
        self.inputs = specs(&self.k, &self.draft, l)
            .into_iter()
            .filter(|s| !matches!(s.fmt, Format::Choice(_) | Format::Switch(_)))
            .map(|s| {
                let text = display(get(&self.draft, s.key));
                let input = field(w, cx, text.clone());
                if self.k == "residence" {
                    let placeholder = display(get(&defaults, s.key));
                    input.update(cx, |state, cx| state.set_placeholder(placeholder, w, cx));
                    let name = s.key;
                    cx.subscribe_in(
                        &input,
                        w,
                        move |studio, input, event: &gpui_component::input::InputEvent, w, cx| {
                            if !matches!(event, gpui_component::input::InputEvent::Change) {
                                return;
                            }
                            let Some(leaf) = studio
                                .shell
                                .flow
                                .behavior
                                .as_mut()
                                .and_then(|b| b.assets.sheet.as_mut())
                            else {
                                return;
                            };
                            let Some((_, _, old)) = leaf.inputs.iter_mut().find(|v| v.1 == *input)
                            else {
                                return;
                            };
                            let text = val(&input, cx);
                            if *old == text {
                                return;
                            }
                            let Ok(value) = s.parse(&text, studio.language) else {
                                return;
                            };
                            *old = text;
                            set(&mut leaf.draft, name, value);
                            // Editing either capacity clears the opposite override. Keep
                            // the cleared input and its calculated placeholder in sync.
                            let other = match name {
                                "residentWorkers" => "residentShoppers",
                                "residentShoppers" => "residentWorkers",
                                _ => "",
                            };
                            let defaults =
                                templates::fallback("residence", &leaf.draft, &Value::Null);
                            for (field_name, field, initial) in &mut leaf.inputs {
                                let hint = display(get(&defaults, field_name));
                                if *field_name == other {
                                    initial.clear();
                                    field.update(cx, |v, cx| v.set_value("", w, cx));
                                }
                                field.update(cx, |v, cx| v.set_placeholder(hint, w, cx));
                            }
                            cx.notify();
                        },
                    )
                    .detach();
                }
                (s.key, input, text)
            })
            .collect();
    }
    fn values(&self, cx: &App, l: Locale) -> Result<Value, String> {
        let mut v = self.draft.clone();
        for spec in specs(&self.k, &self.draft, l) {
            if let Some((_, input, initial)) = self.inputs.iter().find(|t| t.0 == spec.key) {
                let value = val(input, cx);
                if &value != initial {
                    set(
                        &mut v,
                        spec.key,
                        spec.parse(&value, l)
                            .map_err(|msg| format!("{} · {msg}", spec.title))?,
                    );
                }
            }
        }
        Ok(v)
    }
    pub(in super::super) fn dirty(&self, data: &Value, cx: &App) -> bool {
        self.draft != data["logic"]["params"][&self.key]
            || self
                .inputs
                .iter()
                .any(|(_, input, before)| val(input, cx) != *before)
    }
    #[cfg(all(test, feature = "overview-tests"))]
    pub(in super::super) fn input(&self, key: &str) -> Entity<InputState> {
        self.inputs.iter().find(|s| s.0 == key).unwrap().1.clone()
    }
}
pub(in super::super) fn begin(s: &mut Studio, key: &str, w: &mut Window, cx: &mut Context<Studio>) {
    let mut ok = false;
    s.edit_behavior(cx, |_, _| ok = true);
    if ok && let Some(b) = s.shell.flow.behavior.as_mut() {
        b.assets.sheet = Some(Leaf::open(&b.draft.data, key, w, cx, s.language));
        cx.notify();
    }
}
fn patch(s: &mut Studio, key: Text, value: Value, w: &mut Window, cx: &mut Context<Studio>) {
    if let Some(leaf) = s
        .shell
        .flow
        .behavior
        .as_mut()
        .and_then(|b| b.assets.sheet.as_mut())
        && let Ok(mut v) = leaf.values(cx, s.language)
    {
        set(&mut v, key, value);
        leaf.draft = v;
        leaf.rebuild(w, cx, s.language);
        cx.notify();
    }
}
fn dismiss(s: &mut Studio, cx: &mut Context<Studio>) {
    if let Some(b) = s.shell.flow.behavior.as_mut() {
        b.assets.sheet = None;
        cx.notify();
    }
}
fn checked(sheet: &Leaf, data: &Value, cx: &App, l: Locale) -> Result<Value, String> {
    let v = sheet.values(cx, l)?;
    let info = nodes(data)
        .iter()
        .find(|n| n["kind"] == INFO)
        .map(|n| &data["logic"]["params"][id(n)])
        .unwrap_or(&Value::Null);
    let defaults = templates::fallback(&sheet.k, &v, info);
    if let Some(error) = templates::issue(&sheet.k, &v, &defaults, l) {
        return Err(error.into());
    }
    Ok(v)
}
fn apply(s: &mut Studio, cx: &mut Context<Studio>) {
    if let Some(b) = s.shell.flow.behavior.as_mut()
        && let Some(sheet) = b.assets.sheet.as_ref()
        && let Ok(next) = checked(sheet, &b.draft.data, cx, s.language)
    {
        let key = sheet.key.clone();
        b.mutate(|d| d.data["logic"]["params"][key] = next);
        b.assets.sheet = None;
        cx.notify();
    }
}
pub(in super::super) fn overlay(
    sheet: &Leaf,
    data: &Value,
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let l = p.language;
    let k = &sheet.k;
    let info = nodes(data)
        .iter()
        .find(|n| n["kind"] == INFO)
        .map(|n| &data["logic"]["params"][id(n)])
        .unwrap_or(&Value::Null);
    let defaults = templates::fallback(k, &sheet.draft, info);
    let hint = match k.as_str() {
        "park"=>l.t("吸引居民、儿童和游民，保留原版到访与快乐度循环。水电垃圾污水由基底统一处理；地价请添加地价叶子。","Attract residents, children and homeless visitors. The base handles utilities and waste. Add a land value behavior to affect nearby land."),
        "commercial" | "office" if info.is_object() => l.t(
            "岗位从建筑总人数中分配。先扣除手填人数，留空的模块按档均分剩余人数，填 0 表示该档不分配。",
            "Jobs come from the building total. Manual counts are reserved first. Blank entries share the remainder of each tier. Enter 0 for none.",
        ),
        "commercial"=>l.t("顾客容量填 0 可关闭该档。未设置建筑劳工时，默认沿用模板岗位。","Enter 0 to disable a shopper tier. Without building staffing, template jobs apply."),
        "controlnet" if info.is_object() => l.t("控制网独立用工。各档留空时使用建筑对应人数，手填人数须与建筑一致。","The control network is the sole employer. Leave tiers blank or match the building counts."),
        "residence"=>l.t("采用科潘大厦的住宅配方，默认可容纳 1,100 名居民。","Uses the Copan residential recipe with a default capacity of 1,100 residents."),
        "office" => l.t(
            "各档岗位不能超过建筑信息中对应的劳工预算。",
            "Each tier is limited to the available workers in Building properties.",
        ),
        "tourism" => l.t(
            "至少保留一档观光名额。",
            "Keep a positive quota for at least one wealth tier.",
        ),
        "fusion-power" => l.t(
            "聚变发电自行管理电力。",
            "Fusion power manages its own electricity supply.",
        ),
        _ => l.t(
            "可选数值留空时沿用模板。",
            "Leave optional values empty to inherit template defaults.",
        ),
    };
    let mut group = row().flex_none().gap_3().flex_wrap().items_start();
    for (i, spec) in specs(k, &sheet.draft, l).into_iter().enumerate() {
        let key = spec.key;
        let v = get(&sheet.draft, key);
        if !matches!(k.as_str(), "tourism" | "office" | "fusion-power")
            && !matches!(spec.fmt, Format::Choice(_) | Format::Switch(_))
            && let Some((_, input, _)) = sheet.inputs.iter().find(|t| t.0 == key)
        {
            group = group.child(
                row()
                    .w_full()
                    .gap_2()
                    .flex_none()
                    .child(muted(p, spec.title).w(px(112.)).flex_none())
                    .when((key.starts_with("jobsW") || key.starts_with("allocation.")) && info.is_object() && val(input, cx).is_empty(), |d|
                        d.child(muted(p, l.t("自动分配", "Automatic"))))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .debug_selector(move || format!("leaf-field-{key}"))
                            .child(Input::new(input).w_full()),
                    ),
            );
            continue;
        }
        let mut cell = stack().gap_1().flex_none().child(muted(p, spec.title));
        match spec.fmt {
            Format::Choice(options) if key == "residenceProfile" => {
                use gpui_component::{
                    button::Button,
                    menu::{DropdownMenu, PopupMenuItem},
                };
                let current = v.as_str().unwrap_or("");
                let legacy = l.t("旧版住宅", "Legacy residence");
                let owner = cx.weak_entity();
                let selected = options.iter().position(|o| o.0 == current);
                let label = selected.map_or(legacy, |i| l.t(options[i].1, options[i].2));
                let show_legacy = current.is_empty();
                let picker = Button::new("asset-residence-profile").map(crate::ui::pressable)
                    .w_full()
                    .label(label)
                    .dropdown_caret(true)
                    .dropdown_menu(move |mut menu, _, _| {
                        if show_legacy {
                            menu = menu.item(PopupMenuItem::new(legacy).checked(true));
                        }
                        for (i, &(choice, zh, en)) in options.iter().enumerate() {
                            let owner = owner.clone();
                            menu = menu.item(
                                PopupMenuItem::new(l.t(zh, en))
                                    .checked(selected == Some(i))
                                    .on_click(move |_, w, cx| {
                                        let _ = owner.update(cx, |s, cx| {
                                            patch(s, key, json!(choice), w, cx)
                                        });
                                    }),
                            );
                        }
                        menu
                    });
                group = group.child(
                    row()
                        .w_full()
                        .gap_2()
                        .flex_none()
                        .child(muted(p, spec.title).w(px(112.)).flex_none())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .debug_selector(|| "asset-residence-profile".into())
                                .child(picker),
                        ),
                );
                continue;
            }
            Format::Choice(options) => {
                let mut buttons = row().gap_1().flex_wrap();
                for (j, &(choice, zh, en)) in options.iter().enumerate() {
                    buttons = buttons.child(ctl(
                        ("asset-leaf-choice", i * 32 + j),
                        l.t(zh, en),
                        v.as_str().unwrap_or("") == choice,
                        cx,
                        move |s, w, cx| patch(s, key, json!(choice), w, cx),
                    ));
                }
                cell = cell.w_full().child(buttons);
            }
            Format::Switch(default) => {
                cell =
                    cell.w_full().child(
                        Switch::new(("asset-leaf-switch", i))
                            .checked(v.as_bool().unwrap_or(default))
                            .on_click(cx.listener(move |s, on: &bool, w, cx| {
                                patch(s, key, json!(*on), w, cx)
                            })),
                    );
            }
            _ => {
                if let Some((_, input, _)) = sheet.inputs.iter().find(|t| t.0 == key) {
                    let fallback = display(get(&defaults, key));
                    cell = cell.w(relative(0.47)).child(
                        div()
                            .debug_selector(move || format!("leaf-field-{key}"))
                            .child(Input::new(input).w_full()),
                    );
                    if key.starts_with("allocation.") && val(input,cx).is_empty() {
                        cell = cell.child(muted(p,l.t("自动分配","Automatic")));
                    } else if v.is_null() && !fallback.is_empty() && !key.starts_with("allocation.") {
                        cell = cell
                            .child(muted(p, format!("{} · {fallback}", l.t("默认", "Default"))));
                    }
                }
            }
        }
        group = group.child(cell);
    }
    let mut body = scroll("asset-leaf-fields")
        .p_4()
        .gap_3()
        .child(muted(p, hint))
        .child(group);
    let mut footer = row()
        .flex_none()
        .border_t_1()
        .border_color(rgb(p.line))
        .justify_end()
        .gap_2()
        .p_3()
        .child(
            ctl(
                "asset-leaf-cancel",
                l.t("取消", "Cancel"),
                false,
                cx,
                |s, _, cx| dismiss(s, cx),
            )
            .debug_selector(|| "asset-leaf-cancel".into()),
        );
    match checked(sheet, data, cx, l) {
        Err(error) => {
            body = body.child(muted(p, error).text_color(rgb(p.danger)));
            footer = footer.child(
                muted(p, l.t("应用设置", "Apply settings"))
                    .px_3()
                    .opacity(0.6),
            );
        }
        Ok(_) => {
            footer = footer.child(
                ctl(
                    "asset-leaf-apply",
                    l.t("应用设置", "Apply settings"),
                    true,
                    cx,
                    |s, _, cx| apply(s, cx),
                )
                .debug_selector(|| "asset-leaf-apply".into()),
            )
        }
    }
    let header = row()
        .justify_between()
        .p_3()
        .flex_none()
        .border_b_1()
        .border_color(rgb(p.line))
        .child(heading(format!("{}{}", l.t("编辑", "Edit "), label(k, l))))
        .child(ctl("asset-leaf-close", "×", false, cx, |s, _, cx| {
            dismiss(s, cx)
        }));
    div()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .bg(rgba(0x00000061))
        .child(
            div()
                .id("asset-leaf-backdrop")
                .flex_1()
                .h_full()
                .on_click(cx.listener(|s, _: &ClickEvent, _, cx| dismiss(s, cx))),
        )
        .child(
            stack()
                .debug_selector(|| "asset-leaf-sheet".into())
                .bg(rgb(p.surface))
                .h_full()
                .w(px(420.))
                .max_w_full()
                .border_l_1()
                .border_color(rgb(p.line))
                .child(header)
                .child(body)
                .child(footer),
        )
}

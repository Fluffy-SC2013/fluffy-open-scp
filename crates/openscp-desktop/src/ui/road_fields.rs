//! RoadSeriesWorkbench / RoadProjectMenu edit their fields inline. Keep the
//! same Form as the project draft, including nullable cost and menu position.
use super::*;
use std::collections::{BTreeSet, HashMap};
#[derive(Default)]
pub(super) struct Editors {
    fields: HashMap<String, Entity<InputState>>,
    invalid: BTreeSet<String>,
    english: Option<bool>,
}
impl Editors {
    pub(super) fn error(&self, l: Locale) -> Option<&'static str> {
        self.invalid.iter().next().map(|k| match k.as_str() {
            "/width" => l.t("宽度必须大于零。", "Width must be positive."),
            "/menu/position" => l.t(
                "菜单位置必须是 32 位整数。",
                "Position must be a 32-bit integer.",
            ),
            _ => l.t("造价必须为非负数。", "Cost must be a non-negative number."),
        })
    }
}
fn parse(path: &str, raw: String) -> Option<Value> {
    let number = raw.trim();
    match path {
        "/unitCost" | "/menu/position" if number.is_empty() => Some(Value::Null),
        "/menu/position" => number.parse::<i32>().ok().map(Value::from),
        "/unitCost" | "/width" => number
            .parse::<f64>()
            .ok()
            .filter(|&v| (v as f32).is_finite() && (v > 0. || (v == 0. && path == "/unitCost")))
            .map(Value::from),
        _ => Some(Value::String(raw)),
    }
}
impl Studio {
    pub(in crate::ui::shell) fn mount_road(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self
            .shell
            .flow
            .special
            .as_mut()
            .filter(|d| d.kind == Kind::Road)
        else {
            return;
        };
        let mut paths: Vec<String> = match d.road.tab {
            Tab::Editor => [
                "/title",
                "/description",
                "/unitCost",
                "/menu/position",
                "/width",
                "/gamePackage",
                "/scriptsPackage",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            Tab::Info => [
                "/metadata/name",
                "/metadata/author",
                "/metadata/version",
                "/metadata/description",
                "/gamePackage",
                "/scriptsPackage",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            _ => return,
        };
        if d.road.tab == Tab::Info {
            for i in 0..array(&d.data["manifest"]["gallery"]).len() {
                for lang in ["zh-CN", "en-US"] {
                    paths.push(format!("/gallery/{i}/{lang}"));
                }
            }
        }
        let lang_changed = d.road.inputs.english.replace(self.language.0) != Some(self.language.0);
        if lang_changed {
            for key in ["/menu/position", "/unitCost"] {
                if let Some(input) = d.road.inputs.fields.get(key) {
                    let label = self
                        .language
                        .t("使用原版道路设置", "Use original road settings");
                    input.update(cx, |v, cx| v.set_placeholder(label, w, cx));
                }
            }
        }
        for key in paths {
            if d.road.inputs.fields.contains_key(&key) {
                continue;
            }
            let Some(value) = d.form.value.pointer(&key) else {
                continue;
            };
            let value = if value.is_number() {
                value.to_string()
            } else {
                text(value).to_owned()
            };
            let input = if key == "/description" {
                cx.new(|cx| InputState::new(w, cx).multi_line(true).default_value(value))
            } else {
                field(w, cx, value)
            };
            if matches!(key.as_str(), "/menu/position" | "/unitCost") {
                let label = self
                    .language
                    .t("使用原版道路设置", "Use original road settings");
                input.update(cx, |v, cx| v.set_placeholder(label, w, cx));
            }
            d.road.inputs.fields.insert(key.clone(), input.clone());
            cx.subscribe(
                &input,
                move |s, entity, event: &gpui_component::input::InputEvent, cx| {
                    if s.shell.working
                        || !matches!(event, gpui_component::input::InputEvent::Change)
                    {
                        return;
                    }
                    let Some(d) = &mut s.shell.flow.special else {
                        return;
                    };
                    if d.road.inputs.fields.get(&key) != Some(&entity) {
                        return;
                    }
                    let raw = val(&entity, cx);
                    match parse(&key, raw) {
                        Some(value) => {
                            d.road.inputs.invalid.remove(&key);
                            d.form.replace(&key, value);
                        }
                        None => {
                            d.road.inputs.invalid.insert(key.clone());
                        }
                    }
                    s.failed = d.road.inputs.error(s.language).map(str::to_string);
                    s.saved = false;
                    cx.notify();
                },
            )
            .detach();
        }
    }
}
impl Desk {
    pub(super) fn road_input(&self, path: &str, busy: bool) -> Div {
        let multiline = path == "/description";
        let mut line = div().min_w_0().h(px(if multiline { 74. } else { 28. }));
        if let Some(input) = self.road.inputs.fields.get(path) {
            let id = format!("road-field{path}");
            line = line
                .debug_selector(move || id.clone())
                .child(Input::new(input).h_full().disabled(busy));
        }
        line
    }
    pub(super) fn menu_fields(&self, p: Palette, busy: bool) -> Div {
        let l = p.language;
        let mut out = panel(p)
            .p_3()
            .bg(rgb(p.hover))
            .flex_none()
            .gap_2()
            .child(heading(l.t("游戏内道路菜单条目", "In-game road menu entry")).text_size(px(13.)))
            .child(muted(
                p,
                l.t(
                    "菜单分类沿用道路配方。",
                    "The road recipe determines the menu category.",
                ),
            ));
        for (path, label) in [
            ("/title", l.t("菜单名称", "Menu name")),
            ("/description", l.t("介绍", "Description")),
            ("/menu/position", l.t("菜单排序", "Menu order")),
            ("/unitCost", l.t("每米建造费用（§）", "Cost per metre (§)")),
        ] {
            out = out
                .child(div().child(label))
                .child(self.road_input(path, busy).flex_none());
        }
        out.child(muted(
            p,
            l.t(
                "留空沿用基础道路的造价，填 0 可免费建造。",
                "Leave blank to use the base road cost. Enter 0 for free construction.",
            ),
        ))
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn studio_road_nullable_cost_and_position() {
        use super::parse;
        assert_eq!(parse("/unitCost", "".into()), Some(serde_json::Value::Null));
        assert_eq!(
            parse("/unitCost", "12.5".into()),
            Some(serde_json::json!(12.5))
        );
        for bad in ["NaN", "-0.1", "1e200"] {
            assert!(parse("/unitCost", bad.into()).is_none());
        }
        assert!(parse("/menu/position", "-2147483648".into()).is_some());
        assert!(parse("/menu/position", "2147483648".into()).is_none());
        assert!(parse("/width", "0".into()).is_none());
    }
}

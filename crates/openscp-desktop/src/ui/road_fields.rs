//! RoadSeriesWorkbench / RoadProjectMenu edit their fields inline. Keep the
//! same Form as the project draft, including nullable cost and menu position.
use super::*;
use std::collections::{BTreeSet, HashMap};
#[derive(Default)]
pub(super) struct Editors {
    fields: HashMap<String, Entity<InputState>>,
    invalid: BTreeSet<String>,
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
            let input = if key == "/description" || key == "/metadata/description" {
                cx.new(|cx| InputState::new(w, cx).multi_line(true).default_value(value))
            } else {
                field(w, cx, value)
            };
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
        let multiline = matches!(path, "/description" | "/metadata/description");
        let mut line = div().min_w_0().h(px(if multiline { 76. } else { 32. }));
        if let Some(input) = self.road.inputs.fields.get(path) {
            let id = format!("road-field{path}");
            line = line
                .debug_selector(move || id.clone())
                .child(Input::new(input).h_full().disabled(busy));
        }
        line
    }
    pub(super) fn road_detail(&self, p: Palette, busy: bool, menu: bool) -> Div {
        let l = p.language;
        let mut out = scroll("road-fields").gap_2().child(heading(if menu {
            l.t("菜单条目", "Menu entry")
        } else {
            l.t("项目资料", "Project details")
        }));
        let fields = if menu {
            [
                ("/title", l.t("名称", "Name")),
                ("/description", l.t("描述", "Description")),
                ("/menu/position", l.t("菜单位置", "Menu position")),
                ("/unitCost", l.t("每米造价", "Cost per metre")),
            ]
        } else {
            [
                ("/metadata/name", l.t("名称", "Name")),
                ("/metadata/author", l.t("作者", "Author")),
                ("/metadata/version", l.t("版本", "Version")),
                ("/metadata/description", l.t("描述", "Description")),
            ]
        };
        for (path, label) in fields {
            out = out
                .child(muted(p, label))
                .child(self.road_input(path, busy).flex_none());
        }
        if menu {
            out = out.child(muted(
                p,
                l.t(
                    "菜单位置与造价留空时沿用原版道路。",
                    "Leave the position and cost empty to use the original road defaults.",
                ),
            ));
        } else {
            for (path, label) in [
                ("/gamePackage", l.t("游戏资源包", "Game package")),
                ("/scriptsPackage", l.t("脚本包", "Scripts package")),
            ] {
                out = out
                    .child(muted(p, label))
                    .child(self.road_input(path, busy).flex_none());
            }
        }
        stack().flex_1().min_h_0().child(out)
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

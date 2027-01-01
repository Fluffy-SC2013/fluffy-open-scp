//! PackageProjectForm.vue uses package graph counts and the registered resource lists.
//! A changed menu or path previews just that section before the next manifest save.
use super::*;

fn resources(manifest: &Value, data: &Value, saved: &Value) -> (Value, Vec<String>) {
    let scene = json!({"editor":{"workbench":{"menu":data["menu"],"paths":data["paths"]}}});
    let (mut deps, warnings) = service::asset_dependencies::derive(&scene);
    for (source, section) in [("menu", "statics"), ("paths", "resources")] {
        if data[source] == saved[source]
            && let Some(registered) = manifest["dependencies"].get(section)
        {
            deps[section] = registered.clone();
        }
    }
    (deps, warnings)
}

pub(super) fn view(
    mut card: Div,
    manifest: &Value,
    data: &Value,
    saved: &Value,
    p: Palette,
) -> Div {
    let l = p.language;
    let (deps, warnings) = resources(manifest, data, saved);
    let entries = array(&deps["resources"]["pathEntries"]);
    let files = array(&deps["statics"]);
    let paths = l.t("路径入口", "Path entries");
    let statics = l.t("静态资源", "Static assets");
    let mut summary = row().flex_wrap().gap_2();
    for (label, count) in [
        (
            l.t("项目节点", "Project nodes"),
            array(&manifest["nodes"]).len(),
        ),
        (
            l.t("内部依赖", "Internal dependencies"),
            array(&manifest["internal_dependencies"]).len(),
        ),
        (paths, entries.len()),
        (statics, files.len()),
    ] {
        summary = summary.child(
            stack()
                .gap_1()
                .flex_1()
                .min_w(px(120.))
                .bg(rgb(p.bg))
                .rounded(px(4.))
                .px_3()
                .py_2()
                .child(muted(p, label))
                .child(heading(count.to_string())),
        );
    }
    for warning in warnings {
        card = card.child(crate::ui::feedback::banner(p, &warning));
    }
    card = card
        .gap_2()
        .child(heading(l.t("工作台依赖", "Workbench dependencies")))
        .child(summary);
    let line = |label: &'static str, text: &str| {
        row()
            .flex_wrap()
            .gap_2()
            .py_1()
            .border_t_1()
            .border_color(rgb(p.line))
            .child(muted(p, label).w(px(136.)).flex_none())
            .child(div().min_w_0().flex_1().child(text.to_owned()))
    };
    if !entries.is_empty() {
        card = card.child(heading(paths).mt_2());
        for entry in entries.iter().filter_map(Value::as_str) {
            let kind = match entry.trim_start_matches("0x").to_ascii_uppercase().as_str() {
                "03106C2E" => l.t("普通车辆", "Vehicles"),
                "418A18B1" => l.t("人行道", "Pedestrians"),
                _ => l.t("路径入口", "Path entry"),
            };
            card = card.child(line(kind, entry));
        }
    }
    if !files.is_empty() {
        card = card.child(heading(statics).mt_2());
        for item in files {
            let role = match item["role"].as_str() {
                Some("menu-icon") => l.t("菜单图标", "Menu icon"),
                Some("menu-marquee") => l.t("菜单横幅", "Menu banner"),
                _ => l.t("静态文件", "Static file"),
            };
            if let Some(path) = item["path"].as_str().or_else(|| item.as_str()) {
                card = card.child(line(role, path));
            }
        }
    }
    if entries.is_empty() && files.is_empty() {
        card = card.child(muted(
            p,
            l.t(
                "暂无路径入口或静态资源。",
                "No path entries or static assets.",
            ),
        ));
    }
    card
}

#[cfg(test)]
mod tests {
    use super::{array, json, resources};
    #[test]
    fn studio_behavior_dependencies_keep_registered_assets_until_their_source_changes() {
        let manifest = json!({"dependencies":{"resources":{"pathEntries":["0x418A18B1"]},
        "statics":[{"path":"icon.png","role":"menu-icon"}]}});
        let saved = json!({"paths":[],"menu":{"enabled":true}});
        let (registered, _) = resources(&manifest, &saved, &saved);
        assert_eq!(registered["statics"], manifest["dependencies"]["statics"]);
        let draft = json!({"paths":[],"menu":{"enabled":false}});
        let (deps, _) = resources(&manifest, &draft, &saved);
        assert_eq!(deps["resources"], manifest["dependencies"]["resources"]);
        assert!(array(&deps["statics"]).is_empty());
    }
}

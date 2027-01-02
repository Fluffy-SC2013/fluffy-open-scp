//! ModAssetWorkbench.vue liveIssues, locateIssue and repairPerformance.
use super::*;
use crate::ui::shell::workbench::scene::{self, Issue};
use inspector::Unit;

fn anchors(data: &Value) -> Vec<(Unit, Value)> {
    let mut points = Vec::new();
    let mut next = 0;
    for (i, u) in array(&data["savedUnits"])
        .iter()
        .enumerate()
        .filter(|(_, u)| u["kind"] == "spawner")
    {
        let mut point = u.clone();
        let index = point["index"].as_u64().unwrap_or(next);
        point["index"] = json!(index);
        next = next.max(index.saturating_add(1));
        points.push((Unit::Saved(i), point));
    }
    for (i, u) in array(&data["pendingScene"]["units"])
        .iter()
        .enumerate()
        .filter(|(_, u)| u["kind"] == "spawner")
    {
        let mut point = u.clone();
        point["index"] = json!(next);
        point["spawnerId"] = u["id"].clone();
        next = next.saturating_add(1);
        points.push((Unit::Pending(i), point));
    }
    points
}
fn check(b: &Behaviors) -> Vec<Issue> {
    let data = &b.draft.data;
    let name = if b.assets.child {
        data["menu"]["label"].as_str().unwrap_or_default()
    } else {
        ""
    };
    let units = anchors(data)
        .into_iter()
        .map(|(_, v)| v)
        .collect::<Vec<_>>();
    let doc = json!({"lot":{"size":data["lotSize"]},"editor":{"workbench":{"streetFacingDegrees":data["streetFacingDegrees"],"logic":data["logic"]}},"units":units});
    scene::check(&doc, name, b.assets.stage.model_span())
}
fn locate(b: &mut Behaviors, issue: &Issue) {
    b.assets.editing_primary = !b.assets.child;
    b.assets.section = if issue.edge {
        Section::Model
    } else {
        Section::Scene
    };
    if !issue.edge {
        let key = anchors(&b.draft.data)
            .into_iter()
            .find(|(_, v)| issue.owner.is_none_or(|index| v["index"] == index))
            .map(|(unit, _)| unit);
        b.assets.inspector.select_only(key);
        b.assets.inspector.tab = 0;
    }
}
pub(in super::super) fn focus_after_load(s: &mut Studio, cx: &mut Context<Studio>) {
    let Some(issue) = s.shell.project.scene_focus.take() else {
        return;
    };
    let Some(b) = s.shell.flow.behavior.as_mut() else {
        return;
    };
    if !b.assets.child
        && !issue.name.is_empty()
        && let Some(id) = array(&b.draft.data["nearbyDraft"])
            .iter()
            .find(|u| u["name"] == issue.name)
            .and_then(|u| u["project"].as_str())
            .map(str::to_owned)
    {
        s.shell.project.scene_focus = Some(issue);
        s.open_asset_target(Some(id), Section::Scene, cx);
        return;
    }
    locate(b, &issue);
}
fn fix(data: &mut Value, issue: &Issue) {
    let points = anchors(data);
    for &(index, id) in &issue.rebind {
        if let Some((key, _)) = points.iter().find(|(_, v)| v["index"] == index) {
            parts::performance::set_id(data, *key, Some(id));
        }
    }
}
fn repair(s: &mut Studio, issue: Issue, w: &mut Window, cx: &mut Context<Studio>) {
    let l = s.language;
    let Some(project) = s.asset_project().map(str::to_owned) else {
        return;
    };
    let answer = w.prompt(
        PromptLevel::Warning,
        l.t(
            "将现有锚点绑定到此演出？",
            "Bind these anchors to this performance?",
        ),
        None,
        &[l.t("取消", "Cancel"), l.t("绑定", "Bind")],
        cx,
    );
    cx.spawn(async move |this, cx| {
        if let Ok(1) = answer.await {
            let _ = this.update(cx, |s, cx| {
                s.edit_behavior(cx, |b, _| {
                    if project == b.project
                        && !issue.rebind.is_empty()
                        && check(b)
                            .iter()
                            .any(|v| v.owner == issue.owner && v.rebind == issue.rebind)
                    {
                        b.mutate(|d| fix(&mut d.data, &issue));
                        locate(b, &issue);
                    }
                })
            });
        }
    })
    .detach();
}
pub(in super::super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let items = check(b);
    if items.is_empty() {
        return div();
    }
    scene::render(
        &items,
        p,
        cx,
        |s, issue, _, cx| s.edit_behavior(cx, |b, _| locate(b, &issue)),
        if b.assets.locked { None } else { Some(repair) },
    )
}

#[cfg(test)]
mod tests {
    use super::{anchors, fix, json, performance, scene};
    #[test]
    fn studio_issue_repairs_pending_and_saved_anchors() {
        let preset = performance::catalog()
            .iter()
            .find(|p| p["anchors"].as_array().unwrap().len() >= 2)
            .unwrap();
        let n = preset["anchors"].as_array().unwrap().len();
        let pending=(1..n).map(|i|json!({"kind":"spawner","id":{"instance":performance::hash(&format!("anchor{}",i+1))}})).collect::<Vec<_>>();
        let mut data = json!({"savedUnits":[{"kind":"decal"},{"kind":"spawner","index":9,"spawnerId":{"instance":performance::hash("anchor")},"performancePresets":[preset["id"]]}],"pendingScene":{"units":pending}});
        let doc = |data: &serde_json::Value| json!({"units":anchors(data).into_iter().map(|(_,v)|v).collect::<Vec<_>>()});
        let issue = scene::check(&doc(&data), "", None).remove(0);
        assert_eq!(issue.rebind.len(), n);
        fix(&mut data, &issue);
        assert!(scene::check(&doc(&data), "", None).is_empty());
        assert_eq!(data["savedUnits"][0], json!({"kind":"decal"}));
    }
}

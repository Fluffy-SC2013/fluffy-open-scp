//! sceneChecks.ts and SceneIssues.vue. The same checks inspect an in-progress
//! workbench scene and the saved project's main building and annexes.
use super::*;
use crate::ui::shell::flow::behavior::performance;
use serde_json::Value;
use std::{collections::HashSet, path::Path, sync::OnceLock};

#[derive(Clone)]
pub(in crate::ui::shell) struct Issue {
    pub name: String,
    pub owner: Option<usize>,
    pub edge: bool,
    pub rebind: Vec<(usize, u32)>,
    message: Message,
}
#[derive(Clone)]
enum Message {
    Edge {
        width: f64,
        depth: f64,
        x: f64,
        y: f64,
    },
    Anchors {
        have: usize,
        need: usize,
    },
    Unknown,
    Performance {
        preset: &'static Value,
        need: usize,
        have: usize,
    },
}
impl Issue {
    fn text(&self, l: Locale) -> String {
        let name = if self.name.is_empty() {
            l.t("主楼", "Main building")
        } else {
            &self.name
        };
        match self.message {
            Message::Edge { width, depth, x, y } => {
                let size = x.max(y).ceil();
                let (x, y) = ((x * 100.).round() / 100., (y * 100.).round() / 100.);
                if l.0 {
                    format!(
                        "Side frontage may expand the parcel for {name}. Choose the front or rear edge or increase both lot dimensions to at least {size} m. Lot {width} × {depth} m, model approximately {x} × {y} m."
                    )
                } else {
                    format!(
                        "{name} 选择侧边临街后，游戏可能扩大地块。请在地块设置中改选前后边，或将宽度和深度都调至至少 {size} 米。地块 {width} × {depth} 米，模型约 {x} × {y} 米。"
                    )
                }
            }
            Message::Anchors { have, need } => {
                if l.0 {
                    format!(
                        "{name} has {have} compatible spawner anchors and needs {need}. Add anchors or adjust their types in the scene."
                    )
                } else {
                    format!(
                        "{name} 的生成器锚点不足。需要 {need} 个兼容锚点，当前有 {have} 个。请在场景中补齐或调整锚点类型。"
                    )
                }
            }
            Message::Unknown => {
                if l.0 {
                    format!(
                        "{name} references an unavailable performance. In Edit, remove the obsolete anchor binding, select a performance from the library and save."
                    )
                } else {
                    format!(
                        "{name}绑定的演出不在当前演出库中。请在“编辑”中检查关联锚点，移除失效绑定并重新选择演出后保存。"
                    )
                }
            }
            Message::Performance { preset, need, have } => {
                let caption = performance::caption(preset, l);
                let show = caption
                    .rsplit_once(" · 0x")
                    .map_or(caption.as_str(), |v| v.0);
                let missing = need - have;
                if l.0 {
                    format!(
                        "{name} needs {need} named positions for the {show} performance. {have} match and {missing} are missing. Generic anchors do not count. In Performances, select the same preset and drag in an anchor to add missing positions. Check their placement and save."
                    )
                } else {
                    format!(
                        "{name}的“{show}”演出需要 {need} 个指定站位，已匹配 {have} 个，还缺 {missing} 个。普通锚点不能直接代替。可在“演出”中选择同一预设，拖入锚点补齐，检查位置后保存。"
                    )
                }
            }
        }
    }
}
fn generic(id: u32) -> bool {
    static GENERIC: OnceLock<HashSet<u32>> = OnceLock::new();
    GENERIC
        .get_or_init(|| {
            (1..=999)
                .map(|i| {
                    if i == 1 {
                        performance::hash("anchor")
                    } else {
                        performance::hash(&format!("anchor{i}"))
                    }
                })
                .collect()
        })
        .contains(&id)
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn as_id(p: &Value) -> Option<u32> {
    u32::try_from(p["spawnerId"]["instance"].as_u64()?).ok()
}
fn index(p: &Value) -> Option<usize> {
    usize::try_from(p["index"].as_u64()?).ok()
}
pub(in crate::ui::shell) fn check(doc: &Value, name: &str, span: Option<[f64; 2]>) -> Vec<Issue> {
    let wb = &doc["editor"]["workbench"];
    let make = |message| Issue {
        name: name.into(),
        edge: matches!(message, Message::Edge { .. }),
        message,
        owner: None,
        rebind: vec![],
    };
    let mut out = vec![];
    let lot = &doc["lot"]["size"];
    if matches!(wb["streetFacingDegrees"].as_f64(), Some(90. | 270.))
        && let (Some(width), Some(depth), Some([x, y])) = (lot[0].as_f64(), lot[1].as_f64(), span)
        && width != 0.
        && depth != 0.
        && x != 0.
        && y != 0.
        && x != y
        && width.min(depth) < x.max(y)
    {
        out.push(make(Message::Edge { width, depth, x, y }));
    }
    let points = array(&doc["units"])
        .iter()
        .filter(|v| v["kind"] == "spawner")
        .collect::<Vec<_>>();
    if points.is_empty() {
        return out;
    }
    let mut shows = vec![];
    for (i, p) in points.iter().enumerate() {
        for id in array(&p["performancePresets"])
            .iter()
            .filter_map(Value::as_str)
        {
            if !shows.iter().any(|&(key, _)| key == id) {
                shows.push((id, i));
            }
        }
    }
    let present = points
        .iter()
        .filter_map(|v| as_id(v))
        .collect::<HashSet<_>>();
    if !shows.is_empty() {
        for &(id, owner) in &shows {
            let mut issue = make(Message::Unknown);
            issue.owner = index(points[owner]);
            let Some(preset) = performance::catalog().iter().find(|v| v["id"] == id) else {
                out.push(issue);
                continue;
            };
            let mut ids = vec![];
            for anchor in array(&preset["anchors"]) {
                if let Some(id) = anchor["id"].as_u64().and_then(|x| u32::try_from(x).ok())
                    && !ids.contains(&id)
                {
                    ids.push(id)
                }
            }
            let need = ids.len();
            let have = ids.iter().filter(|id| present.contains(*id)).count();
            if have == need {
                continue;
            }
            issue.message = Message::Performance { preset, need, have };
            if shows.len() == 1
                && have == 0
                && points.len() == need
                && present.len() == need
                && present.iter().copied().all(generic)
                && points.iter().all(|p| index(p).is_some())
            {
                issue.rebind = std::iter::once(owner)
                    .chain((0..points.len()).filter(|i| *i != owner))
                    .zip(ids)
                    .map(|(i, id)| (index(points[i]).unwrap(), id))
                    .collect();
            }
            out.push(issue);
        }
        return out;
    }
    let params = &wb["logic"]["params"];
    let params = if let Some(map) = params.as_object() {
        map.values().collect::<Vec<_>>()
    } else {
        array(params).iter().collect()
    };
    if params.iter().any(|p| {
        ["tourism", "education", "school", "college", "university"]
            .iter()
            .any(|s| p["type"].as_str().unwrap_or("").contains(s))
    }) {
        return out;
    }
    let jobs = params.iter().any(|p| {
        ["w1", "w2", "w3"].iter().any(|&k| {
            p[k].as_f64()
                .or_else(|| p[k].as_str()?.parse().ok())
                .unwrap_or_default()
                > 0.
        })
    });
    let required: &[u32] = if jobs {
        &[0x8d4d2706, 0x8d4d2705, 0x8d4d2704, 0x8d4d2703]
    } else {
        &[0x3b8adfe0, 0x3b8adfe3]
    };
    let have = present
        .into_iter()
        .filter(|&id| id != 0 && (generic(id) || required.contains(&id)))
        .count();
    if have < required.len() {
        out.push(make(Message::Anchors {
            have,
            need: required.len(),
        }))
    }
    out
}
fn span(root: &Path, doc: &Value) -> Option<[f64; 2]> {
    let wb = &doc["editor"]["workbench"];
    if !matches!(wb["streetFacingDegrees"].as_f64(), Some(90. | 270.)) {
        return None;
    }
    let model = service::workflow::project_model(root, wb["assetPath"].as_str()?).ok()?;
    let mut lo = [f32::INFINITY; 2];
    let mut hi = [f32::NEG_INFINITY; 2];
    for (mesh, _) in model.meshes {
        for point in mesh.positions {
            for i in 0..2 {
                lo[i] = lo[i].min(point[i]);
                hi[i] = hi[i].max(point[i]);
            }
        }
    }
    let result = std::array::from_fn(|i| f64::from(hi[i]) - f64::from(lo[i]));
    result.iter().all(|v| v.is_finite()).then_some(result)
}
pub(super) async fn saved(a: &Services, project: &str, root: &str) -> Vec<Issue> {
    async fn read(a: &Services, project: &str) -> Option<Value> {
        let doc = code_read_text(
            &a.state,
            CodePathRequest {
                project: project.into(),
                relative_path: "asset.lot.json".into(),
            },
        )
        .await
        .ok()?;
        serde_json::from_str(&doc.content).ok()
    }
    let Some(main) = read(a, project).await else {
        return vec![];
    };
    let root = Path::new(root);
    let mut out = check(&main, "", span(root, &main));
    for annex in array(&main["editor"]["workbench"]["nearbyDraft"]) {
        let Some(id) = annex["project"]
            .as_str()
            .filter(|v| v.len() == 32 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        else {
            continue;
        };
        let path = format!("annexes/{id}");
        if let Some(doc) = read(a, &format!("{project}/{path}")).await {
            out.extend(check(
                &doc,
                annex["name"].as_str().unwrap_or(""),
                span(&root.join(path), &doc),
            ));
        }
    }
    out
}
type SelectIssue = fn(&mut Studio, Issue, &mut Window, &mut Context<Studio>);
pub(in crate::ui::shell) fn render(
    issues: &[Issue],
    p: Palette,
    cx: &Context<Studio>,
    locate: SelectIssue,
    repair: Option<SelectIssue>,
) -> Div {
    let l = p.language;
    let mut rows = stack().gap_1();
    for (i, issue) in issues.iter().enumerate() {
        let item = issue.clone();
        rows = rows.child(
            div()
                .id(("scene-issue", i))
                .cursor_pointer().map(crate::ui::pressable)
                .p_2()
                .text_color(rgb(if p.dark { 0xf6bf61 } else { 0x9a5009 }))
                .child(format!("{}   ", issue.text(l)))
                .child(div().underline().child(l.t("定位设置", "Go to settings")))
                .on_click(cx.listener(move |s, _, w, cx| locate(s, item.clone(), w, cx))),
        );
        let n = issue.rebind.len();
        if let Some(repair) = repair
            && n > 0
        {
            let item = issue.clone();
            rows = rows.child(
                div()
                    .id(("scene-repair", i))
                    .cursor_pointer().map(crate::ui::pressable)
                    .p_2()
                    .text_color(rgb(p.primary))
                    .child(if l.0 {
                        format!("Bind the {n} existing anchors to this performance")
                    } else {
                        format!("用现有锚点绑定演出（{n} 个）")
                    })
                    .on_click(cx.listener(move |s, _, w, cx| repair(s, item.clone(), w, cx))),
            );
        }
    }
    stack().flex_none().child(
        div()
            .id("scene-issues")
            .max_h(px(144.))
            .overflow_y_scroll()
            .child(rows),
    )
}

#[cfg(test)]
mod tests {
    use super::{Message, check, performance};
    use serde_json::json;
    #[test]
    fn studio_side_frontage_and_anchor_compatibility() {
        let mut doc = json!({"lot":{"size":[24,16]},"editor":{"workbench":{"streetFacingDegrees":90}},"units":[{"kind":"spawner","index":6,"spawnerId":{"instance":performance::hash("anchor")}}]});
        let issues = check(&doc, "Annex", Some([15., 24.]));
        assert!(issues[0].edge);
        assert!(matches!(
            issues[1].message,
            Message::Anchors { need: 2, have: 1 }
        ));
        doc["editor"]["workbench"]["logic"]["params"] = json!({"jobs":{"w1":"2"}});
        assert!(matches!(
            check(&doc, "", None)[0].message,
            Message::Anchors { need: 4, have: 1 }
        ));
        doc["editor"]["workbench"]["logic"]["params"] = json!({"school":{"type":"education"}});
        assert!(check(&doc, "", Some([24., 24.])).is_empty());
        doc["units"][0]["performancePresets"] = json!(["unknown"]);
        assert_eq!(check(&doc, "", None)[0].owner, Some(6));
    }
    #[test]
    fn studio_performance_rebind_preserves_named_anchors() {
        let preset = performance::catalog()
            .iter()
            .find(|p| p["anchors"].as_array().unwrap().len() >= 2)
            .unwrap();
        let ids = preset["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["id"].as_u64().unwrap())
            .collect::<std::collections::HashSet<_>>();
        let points=(0..ids.len()).map(|i| json!({"index":i,"kind":"spawner","spawnerId":{"instance":performance::hash(&format!("anchor{}",i+2))}})).collect::<Vec<_>>();
        let mut doc = json!({"units":points});
        doc["units"][1]["performancePresets"] = json!([preset["id"]]);
        let issues = check(&doc, "", None);
        assert_eq!(issues[0].rebind.len(), ids.len());
        assert_eq!(issues[0].rebind[0].0, 1);
        doc["units"][0]["spawnerId"]["instance"] = json!(1);
        assert!(check(&doc, "", None)[0].rebind.is_empty());
        for &(i, id) in &issues[0].rebind {
            doc["units"][i]["spawnerId"]["instance"] = json!(id);
        }
        assert!(check(&doc, "", None).is_empty());
    }
}

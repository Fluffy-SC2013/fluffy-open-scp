//! Wire format from logicGraph.ts. Existing identifiers, node metadata,
//! canvas positions and unedited parameters stay in the original objects.
use super::*;
use std::sync::OnceLock;
pub(super) const INFO: &str = "building-info";
pub(super) const CORE: &str = "behavior-core";
pub(super) const FLOORS: [&str; 7] = [
    "park",
    "office",
    "education",
    "residence",
    "commercial",
    "tourism",
    "hotel",
];
pub(super) const LEAVES: [&str; 12] = [
    "education",
    "tourism",
    "office",
    "commercial",
    "casino",
    "hotel",
    "fusion-power",
    "controlnet",
    "residence",
    "park",
    "tree",
    "landvalue",
];
fn policy() -> &'static Value {
    static POLICY: OnceLock<Value> = OnceLock::new();
    POLICY.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../../src/lib/asset-behavior-policy.json"
        ))
        .expect("asset behavior policy")
    })
}
pub(super) fn limit() -> usize {
    policy()["maxLeaves"].as_u64().unwrap() as usize
}
pub(super) fn label(k: &str, l: Locale) -> String {
    let title = match k {
        INFO => l.t("建筑信息", "Building information"),
        CORE => l.t("行为核心", "Behavior core"),
        "education" => l.t("教育", "Education"),
        "tourism" => l.t("观光", "Tourism"),
        "office" => l.t("办公", "Office"),
        "commercial" => l.t("商业", "Commercial"),
        "casino" => l.t("博彩", "Casino"),
        "hotel" => l.t("酒店", "Hotel"),
        "fusion-power" => l.t("聚变发电", "Fusion power"),
        "controlnet" => l.t("控制网", "ControlNet"),
        "residence" => l.t("住宅", "Residential"),
        "park" => l.t("公园", "Park"),
        "tree" => l.t("绿化", "Trees"),
        "landvalue" => l.t("地价", "Land value"),
        _ => k,
    };
    title.to_string()
}
pub(super) fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub(super) fn nodes(v: &Value) -> &[Value] {
    array(&v["logic"]["nodes"])
}
pub(super) fn id(v: &Value) -> &str {
    v["id"].as_str().unwrap_or_default()
}
pub(super) fn kind<'a>(v: &'a Value, n: &'a Value) -> &'a str {
    if n["kind"] == "behavior-leaf" {
        v["logic"]["params"][id(n)]["type"]
            .as_str()
            .unwrap_or("behavior-leaf")
    } else {
        n["kind"].as_str().unwrap_or_default()
    }
}
pub(super) fn recipes(v: &Value) -> Vec<&str> {
    array(&v["megaTower"]["floors"])
        .iter()
        .filter_map(|f| f["kind"].as_str())
        .collect()
}
// MegaTowerBehaviorForm.vue selects recipes for a single Unit. The exception
// for a two-leaf office/retail composition takes priority over the pair table.
pub(super) fn conflict(types: &[&str]) -> bool {
    if types.contains(&"commercial") && types.contains(&"office") {
        return types.len() != 2;
    }
    types.len() > limit()
        || types.iter().enumerate().any(|(i, &a)| {
            types[i + 1..].iter().any(|&b| {
                a == b
                    || array(&policy()["incompatible"]).iter().any(|row| {
                        let row = array(row);
                        (row[0] == a && row[1..].iter().any(|x| x == b))
                            || (row[0] == b && row[1..].iter().any(|x| x == a))
                    })
            })
        })
}
pub(super) fn switch_recipe(v: &mut Value, k: &str, on: bool) {
    if !FLOORS.contains(&k) {
        return;
    }
    if on {
        let mut list = recipes(v);
        list.push(k);
        if conflict(&list) {
            return;
        }
    }
    let floors = &mut v["megaTower"]["floors"];
    if floors.is_null() {
        *floors = json!([])
    }
    if let Some(list) = floors.as_array_mut() {
        if on {
            list.push(json!({"kind":k}))
        } else {
            list.retain(|e| e["kind"] != k)
        }
    }
}
/// Logic graphs use independent component units. The ordinary single-unit
/// incompatibility table is deliberately not applied here.
pub(super) fn issue(v: &Value, k: &str, l: Locale) -> Option<&'static str> {
    if nodes(v).iter().any(|n| kind(v, n) == k) {
        return Some(l.t("已添加", "Already added"));
    }
    if matches!(k, INFO | CORE) {
        return None;
    }
    let leaves: Vec<_> = nodes(v)
        .iter()
        .filter(|n| n["kind"] == "behavior-leaf")
        .map(|n| kind(v, n))
        .collect();
    let shares = |k: &str| matches!(k, "tree" | "landvalue");
    if leaves.len() >= limit() {
        Some(l.t("已达行为上限", "Behavior limit reached"))
    } else if (k == "fusion-power" && !leaves.is_empty()) || leaves.contains(&"fusion-power") {
        Some(l.t("聚变发电须独立使用", "Fusion power must stand alone"))
    } else if k == "controlnet" && leaves.iter().any(|t| !shares(t))
        || leaves.contains(&"controlnet") && !shares(k)
    {
        Some(l.t(
            "控制网仅支持绿化和地价",
            "Only trees and land value can share ControlNet",
        ))
    } else if k == "casino" && leaves != ["tourism"] || k != "tourism" && leaves.contains(&"casino")
    {
        Some(l.t("博彩须与观光单独组合", "Casino requires tourism alone"))
    } else {
        None
    }
}
pub(super) fn defaults(k: &str) -> Value {
    match k {
        INFO => json!({"workers":25,"w1":null,"w2":null,"w3":null,"schedule":[6,6,7,7,6,6,7,6]}),
        CORE => {
            json!({"power":{"mode":"inherit","rate":72,"amount":null},"water":{"mode":"inherit","rate":null,"amount":null},"garbage":{"mode":"inherit","rate":null,"amount":null}})
        }
        "education" => {
            json!({"type":k,"capacity":250,"walkPath":true,"servicePath":true,"pedestrianPath":false,"presentationPackage":"","presentationUnit":"","boardInstance":"","signatureBundles":"","removeBundles":"","titleOverride":""})
        }
        "tourism" => json!({"type":k,"tourismProfile":"native-tourism-v1"}),
        "commercial" => json!({"type":k,"commercialProfile":"ground-mall-mixed-v1"}),
        "residence" => json!({"type":k,"residenceProfile":"ground-residence-w1-v1"}),
        "park" => json!({"type":k,"residentCapacity":90,"childrenCapacity":80,"visitBudget":960}),
        "tree" => json!({"type":k,"enabled":true}),
        "landvalue" => json!({"type":k,"landValueProfile":"copan-land-value-v1"}),
        "fusion-power" => json!({"type":k,"requiresControlNet":true}),
        _ => json!({"type":k}),
    }
}
fn link_for(v: &Value, node: &Value) -> Option<(String, &'static str)> {
    match node["kind"].as_str()? {
        INFO => Some(("asset".into(), "info")),
        CORE => Some(("asset".into(), "behavior")),
        "behavior-leaf" => Some((
            id(nodes(v).iter().find(|n| n["kind"] == CORE)?).into(),
            "leaf",
        )),
        _ => None,
    }
}
pub(super) fn attached(v: &Value, node: &Value) -> bool {
    if node["kind"] == "behavior-leaf" {
        return array(&v["logic"]["edges"]).iter().any(|edge| {
            edge["source"] == id(node)
                && edge["targetHandle"] == "leaf"
                && nodes(v).iter().any(|core| core["kind"] == CORE && edge["target"] == id(core))
        });
    }
    link_for(v, node).is_some_and(|(target, handle)| {
        array(&v["logic"]["edges"]).iter().any(|e| {
            e["source"] == id(node) && e["target"] == target && e["targetHandle"] == handle
        })
    })
}
pub(super) fn connect(v: &mut Value, source: &str) {
    let Some(node) = nodes(v).iter().find(|n| id(n) == source) else {
        return;
    };
    if attached(v, node) {
        return;
    }
    let Some((target, handle)) = link_for(v, node) else {
        return;
    };
    let edges = &mut v["logic"]["edges"];
    if edges.is_null() {
        *edges = json!([])
    }
    if let Some(list) = edges.as_array_mut() {
        list.retain(|e| e["source"] != source);
        list.push(json!({"id":format!("e-{source}-{target}-{handle}"),"source":source,"target":target,"targetHandle":handle}));
    }
}
pub(super) fn add(v: &mut Value, k: &str, l: Locale) -> Option<String> {
    if issue(v, k, l).is_some() {
        return None;
    }
    let (prefix, node_kind, pos) = match k {
        INFO => ("info".to_string(), INFO, [350, -160]),
        CORE => ("core".to_string(), CORE, [350, 140]),
        _ if LEAVES.contains(&k) => {
            if let Some(node) = nodes(v).iter().find(|n| n["kind"] == CORE) {
                let core = id(node).to_string();
                connect(v, &core);
            } else {
                add(v, CORE, l)?;
            }
            let mut y = -160;
            while nodes(v).iter().any(|n| n["position"] == json!([680, y])) {
                y += 200
            }
            (format!("leaf-{k}"), "behavior-leaf", [680, y])
        }
        _ => return None,
    };
    let next = nodes(v)
        .iter()
        .map(id)
        .chain(
            v["logic"]["params"]
                .as_object()
                .into_iter()
                .flat_map(|m| m.keys().map(String::as_str)),
        )
        .filter_map(|n| {
            n.strip_prefix(&prefix)?
                .strip_prefix('-')?
                .parse::<u64>()
                .ok()
        })
        .max()
        .unwrap_or(0)
        .checked_add(1)?;
    let id = format!("{prefix}-{next}");
    let list = &mut v["logic"]["nodes"];
    if list.is_null() {
        *list = json!([])
    }
    list.as_array_mut()?
        .push(json!({"id":id,"kind":node_kind,"position":pos}));
    v["logic"]["params"][&id] = defaults(k);
    connect(v, &id);
    Some(id)
}
pub(super) fn can_remove(v: &Value, node: &Value) -> bool {
    node["kind"] != CORE
        || !array(&v["logic"]["edges"])
            .iter()
            .any(|e| e["target"] == id(node) && e["targetHandle"] == "leaf")
}
pub(super) fn remove(v: &mut Value, key: &str) {
    if !nodes(v).iter().any(|n| id(n) == key && can_remove(v, n)) {
        return;
    }
    let g = &mut v["logic"];
    if let Some(list) = g["nodes"].as_array_mut() {
        list.retain(|n| id(n) != key)
    }
    if let Some(list) = g["edges"].as_array_mut() {
        list.retain(|e| e["source"] != key && e["target"] != key)
    }
    if let Some(map) = g["params"].as_object_mut() {
        map.remove(key);
    }
}
/// Mirrors useBehaviorConflicts.check. Only siblings on the same core
/// compete for bins. The service accounts for component-specific scopes.
pub(super) fn bins(v: &Value, annex: bool) -> Vec<String> {
    if !v["megaTower"].is_null() {
        return vec![];
    }
    let mut issues = std::collections::BTreeSet::new();
    for core in nodes(v).iter().filter(|n| n["kind"] == CORE) {
        let group: Vec<_> = array(&v["logic"]["edges"])
            .iter()
            .filter(|e| e["target"] == id(core) && e["targetHandle"] == "leaf")
            .filter_map(|e| {
                let source = e["source"].as_str()?;
                let params = &v["logic"]["params"][source];
                Some(json!({"id":source,"type":params["type"].as_str()?,"params":params}))
            })
            .collect();
        if group.len() < 2 || group.len() > limit() {
            continue;
        }
        for leaf in &group {
            let key = id(leaf);
            match service::asset_build_m1::commands::check_workbench_behavior_bins(
                &group,
                key,
                &v["logic"],
                annex,
            ) {
                Err(e) => {
                    issues.insert(e);
                    break;
                }
                Ok(report) => {
                    for c in array(&report["conflicts"]) {
                        let other = c["otherId"].as_str().unwrap_or_default();
                        if key <= other {
                            issues.insert(format!(
                                "{key} · {other} · {} · {} / {}",
                                c["name"]
                                    .as_str()
                                    .or_else(|| c["bin"].as_str())
                                    .unwrap_or_default(),
                                c["addedBundle"],
                                c["otherBundle"]
                            ));
                        }
                    }
                    for bundle in array(&report["unknownBundles"]) {
                        issues.insert(format!("? · {bundle}"));
                    }
                }
            }
        }
    }
    issues.into_iter().collect()
}


pub(super) fn tier_total(info: &Value) -> Option<i64> {
    ["w1", "w2", "w3"].into_iter().try_fold(0i64, |sum, key| {
        sum.checked_add(info[key].as_i64().filter(|v| *v >= 0)?)
    })
}

pub(super) fn normalize_workers(data: &mut Value) {
    if let Some(key) = nodes(data).iter().find(|n| n["kind"] == INFO).map(|n| id(n).to_owned()) {
        let info = &mut data["logic"]["params"][key];
        if let Some(total) = tier_total(info) {
            info["workers"] = json!(total);
        }
    }
}

//! Compatibility checks for saved logicGraph.ts documents. Production
//! behavior edits go through PackageProjectForm's automatic links.
use super::*;
#[cfg(all(test, feature = "overview-tests"))]
#[path = "behavior_wiring_tests.rs"]
mod tests_ui;
const MIN: f32 = 0.3;
const MAX: f32 = 1.4;
fn position(n: &Value) -> Vec2 {
    let get = |i: usize| {
        n["position"][i]
            .as_f64()
            .map(|x| x as f32)
            .filter(|v| v.is_finite())
            .unwrap_or_default()
    };
    Vec2::new(get(0), get(1))
}
fn relocate(v: &mut Value, key: &str, at: Vec2) {
    if at.is_finite()
        && let Some(node) = v["logic"]["nodes"]
            .as_array_mut()
            .and_then(|ns| ns.iter_mut().find(|node| id(node) == key))
    {
        node["position"] = json!(at.to_array());
    }
}
fn attach(v: &mut Value, key: &str, target: &str, port: &str, l: Locale) -> Result<(), String> {
    let source = nodes(v).iter().find(|n| id(n) == key).ok_or_else(|| {
        l.t("找不到连接的节点。", "The source node is missing.")
            .to_owned()
    })?;
    if source["kind"] == "behavior-leaf" {
        if port != "leaf"
            || !nodes(v)
                .iter()
                .any(|n| id(n) == target && n["kind"] == CORE)
        {
            return Err(l
                .t(
                    "行为节点只能连接到行为核心的行为端口。",
                    "Connect a behavior to the leaf input of a behavior core.",
                )
                .into());
        }
        let k = kind(v, source);
        let mut others = v.clone();
        if let Some(ns) = others["logic"]["nodes"].as_array_mut() {
            ns.retain(|n| id(n) != key);
        }
        if let Some(reason) = issue(&others, k, l) {
            return Err(reason.to_owned());
        }
    } else if target != "asset"
        || !matches!(
            (source["kind"].as_str(), port),
            (Some(INFO), "info") | (Some(CORE), "behavior")
        )
    {
        return Err(l
            .t(
                "请选择建筑单元上对应的建筑信息或行为端口。",
                "Choose the matching information or behavior port on the unit.",
            )
            .into());
    }
    let edges = &mut v["logic"]["edges"];
    if edges.is_null() {
        *edges = json!([]);
    }
    let list = edges.as_array_mut().ok_or_else(|| {
        l.t("行为图连线格式无效。", "Invalid behavior graph edges.")
            .to_owned()
    })?;
    if list.iter().filter(|e| e["source"] == key).count() == 1
        && list
            .iter()
            .any(|e| e["source"] == key && e["target"] == target && e["targetHandle"] == port)
    {
        return Ok(());
    }
    list.retain(|e| e["source"] != key);
    list.push(json!({"id":format!("e-{key}-{target}-{port}"),"source":key,"target":target,"targetHandle":port}));
    Ok(())
}
fn duplicate(d: &mut Draft, source: &str) {
    let Some(node) = nodes(&d.data).iter().find(|n| id(n) == source) else {
        return;
    };
    let params = d.data["logic"]["params"][source].clone();
    if !params.is_object() {
        return;
    }
    let p = position(node) + Vec2::splat(40.);
    let Some(key) = (1..).map(|i| format!("{source}-copy-{i}")).find(|k| {
        !nodes(&d.data).iter().any(|n| id(n) == *k) && d.data["logic"]["params"].get(k).is_none()
    }) else {
        return;
    };
    let new_node = json!({"id":key,"kind":node["kind"],"position":p.to_array()});
    d.data["logic"]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(new_node);
    d.data["logic"]["params"][&key] = params;
    d.selected = key;
}
fn create_at(d: &mut Draft, kind: &str, at: Vec2, l: Locale) {
    let missing_core = !nodes(&d.data).iter().any(|n| n["kind"] == CORE);
    if let Some(key) = add(&mut d.data, kind, l) {
        if missing_core
            && LEAVES.contains(&kind)
            && let Some(core) = nodes(&d.data)
                .iter()
                .find(|n| n["kind"] == CORE)
                .map(|n| id(n).to_owned())
        {
            relocate(&mut d.data, &core, at - Vec2::new(360., 0.));
        }
        relocate(&mut d.data, &key, at);
        d.selected = key;
    }
}
#[derive(Clone, Copy)]
struct Transform {
    offset: Vec2,
    scale: f32,
}
impl Transform {
    fn screen(self, world: Vec2) -> Vec2 {
        self.offset + world * self.scale
    }
    fn world(self, p: Vec2) -> Vec2 {
        (p - self.offset) / self.scale
    }
    fn zoom(self, anchor: Vec2, factor: f32) -> Self {
        let scale = (self.scale * factor).clamp(MIN, MAX);
        Self {
            offset: anchor - self.world(anchor) * scale,
            scale,
        }
    }
}
#[cfg(test)]
mod port_rules {
    use super::{Draft, Locale, Transform, Vec2, attach, create_at, duplicate, json, relocate};
    #[test]
    fn studio_behavior_canvas_positions_and_port_contract() {
        let mut d = Draft::new(json!({}));
        let l = Locale(false);
        create_at(&mut d, "park", Vec2::new(720., 250.), l);
        assert_eq!(d.data["logic"]["nodes"][0]["position"], json!([360., 250.]));
        assert_eq!(d.data["logic"]["nodes"][1]["position"], json!([720., 250.]));
        d.data["logic"]["nodes"][1]["custom"] = json!(44);
        let before = d.data.clone();
        for (source, target, handle) in [
            ("core-1", "asset", "info"),
            ("leaf-park-1", "asset", "behavior"),
            ("leaf-park-1", "core-1", "info"),
            ("bad", "core-1", "leaf"),
        ] {
            assert!(attach(&mut d.data, source, target, handle, l).is_err());
            assert_eq!(d.data, before);
        }
        duplicate(&mut d, "core-1");
        let other = d.selected.clone();
        assert_eq!(d.data["logic"]["edges"], before["logic"]["edges"]);
        attach(&mut d.data, "leaf-park-1", &other, "leaf", l).unwrap();
        let links = d.data["logic"]["edges"].as_array().unwrap();
        assert_eq!(links.len(), 2);
        assert_eq!(links[1]["target"], other);
        assert!(super::attached(&d.data, &d.data["logic"]["nodes"][1]));
        relocate(&mut d.data, "leaf-park-1", Vec2::new(65., -80.));
        assert_eq!(d.data["logic"]["nodes"][1]["custom"], 44);
        let view = Transform {
            offset: Vec2::new(40., -90.),
            scale: 0.7,
        };
        let at = Vec2::new(200., 220.);
        for factor in [0.1, 1., 10.] {
            let next = view.zoom(at, factor);
            assert!((0.3..=1.4).contains(&next.scale));
            assert!(next.screen(view.world(at)).distance(at) < 0.001);
        }
    }
}

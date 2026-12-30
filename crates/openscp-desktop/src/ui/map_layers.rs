//! Resource layer stack from mapGeneration.ts and MapResourceLayers.vue.
use super::*;

pub(in crate::ui) const KINDS: [(&str, &str, &str, u32); 8] = [
    ("forest", "森林", "Forest", 0x1d52be3e),
    ("waterTable", "地下水", "Water table", 0x0f92dc56),
    ("coal", "煤炭", "Coal", 0xd779c976),
    ("ore", "矿石", "Ore", 0xd74af22b),
    ("oil", "石油", "Oil", 0x76d10ff2),
    ("soil", "土壤", "Soil", 0x28f896a4),
    ("radiation", "辐射", "Radiation", 0x1d716f2e),
    (
        "groundPollution",
        "土地污染",
        "Ground pollution",
        0xf69df1c6,
    ),
];
pub(super) fn list(d: &Value) -> &[Value] {
    d["resourceLayers"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}
fn layer(id: &str, kind: &str, seed: u32) -> Value {
    json!({"id":id,"kind":kind,"enabled":true,"seed":seed,"frequency":6.0,"noise":sc_map::procedural::NoiseSettings::default(),"coverage":0.65,"density":1.0,"blend":"replace"})
}
fn seed(d: &Value) -> u32 {
    d["generation"]["seed"].as_u64().unwrap_or_default() as u32
}
pub(in crate::ui) fn preset(seed: u32) -> Value {
    let mut layers = vec![];
    for (id, kind, offset, freq, algorithm, octaves, warp, coverage, density, mask) in [
        (
            "wm-water",
            "waterTable",
            11,
            3.5,
            "fbm",
            5,
            0.35,
            0.85,
            1.0,
            "alluvial",
        ),
        (
            "wm-soil", "soil", 23, 4., "fbm", 5, 0.3, 0.8, 0.9, "alluvial",
        ),
        (
            "wm-forest",
            "forest",
            37,
            6.5,
            "fbm",
            6,
            0.45,
            0.72,
            0.95,
            "humid_slope",
        ),
        (
            "wm-coal",
            "coal",
            53,
            5.5,
            "ridged",
            5,
            0.4,
            0.55,
            1.,
            "convex_ridge",
        ),
        (
            "wm-ore",
            "ore",
            71,
            6.,
            "ridged",
            6,
            0.45,
            0.5,
            1.,
            "convex_ridge",
        ),
        (
            "wm-oil",
            "oil",
            89,
            3.2,
            "cellular",
            5,
            0.25,
            0.45,
            1.,
            "sedimentary_basin",
        ),
    ] {
        let mut v = layer(id, kind, seed.wrapping_add(offset));
        v["frequency"] = json!(freq);
        v["noise"]["algorithm"] = json!(algorithm);
        v["noise"]["octaves"] = json!(octaves);
        v["noise"]["warp"] = json!(warp);
        v["coverage"] = json!(coverage);
        v["density"] = json!(density);
        v["terrainMask"] = json!(mask);
        layers.push(v)
    }
    Value::Array(layers)
}
pub(in crate::ui) fn add(d: &mut Value, kind: &str) -> usize {
    let old = list(d);
    if old.len() >= 16 {
        return 15;
    }
    let n = old.len();
    let id = (1..)
        .map(|i| format!("generator-{i}"))
        .find(|v| old.iter().all(|m| m["id"] != v.as_str()))
        .unwrap();
    let next = layer(&id, kind, seed(d).wrapping_add(n as u32 + 1));
    if old.is_empty() {
        d["resourceLayers"] = json!([]);
    }
    d["resourceLayers"].as_array_mut().unwrap().push(next);
    n
}
pub(super) fn fields(d: &Value, i: usize) -> Value {
    let Some(layer) = list(d).get(i) else {
        return json!({});
    };
    let mut f = layer.clone();
    for k in ["id", "kind", "blend", "terrainMask"] {
        f.as_object_mut().unwrap().remove(k);
    }
    f["noise"].as_object_mut().unwrap().remove("algorithm");
    f
}
pub(super) fn update(d: &mut Value, i: usize, f: &Value) {
    if i >= list(d).len() {
        return;
    }
    let layer = &mut d["resourceLayers"][i];
    let algorithm = layer["noise"]["algorithm"].clone();
    for (key, value) in f.as_object().unwrap() {
        layer[key] = value.clone();
    }
    layer["noise"]["algorithm"] = algorithm;
}
pub(super) fn controls(a: &Layout, i: usize, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let layers = list(&a.draft);
    let mut out = scroll("map-layer-settings")
        .gap_2()
        .child(heading(l.t("添加资源图层", "Add resource layer")));
    if layers.len() < 16 {
        let mut row = row().flex_wrap().flex_none();
        for (kind, zh, en, _) in KINDS {
            row = row.child(ctl(kind, l.t(zh, en), false, cx, move |s, _, cx| {
                s.mutate_map(cx, |a| a.tab = Tab::Resources(add(&mut a.draft, kind)))
            }));
        }
        out = out.child(row);
    }
    out = out.child(
        ctl(
            "map-layer-preset",
            l.t("应用地貌预设（替换图层）", "Apply preset (replace layers)"),
            false,
            cx,
            |s, _, cx| {
                s.mutate_map(cx, |a| {
                    a.draft["resourceLayers"] = preset(seed(&a.draft));
                    a.tab = Tab::Resources(0);
                })
            },
        )
        .debug_selector(|| "studio-map-layer-preset".into()),
    );
    for (j, layer) in layers.iter().enumerate() {
        let name = KINDS
            .iter()
            .find(|v| layer["kind"] == v.0)
            .map(|v| l.t(v.1, v.2))
            .unwrap_or("—");
        out = out.child(
            item(("map-layer", j), i == j, cx, move |s, _, cx| {
                s.city_tab(Tab::Resources(j), false, cx)
            })
            .child(format!("{} · {name}", j + 1))
            .child(muted(
                p,
                layer["id"].as_str().unwrap_or_default().to_owned(),
            )),
        );
    }
    if let Some(selected) = layers.get(i) {
        let mut edit = row().flex_none();
        for (key, delta, title) in [
            ("layer-up", -1isize, l.t("上移", "Up")),
            ("layer-down", 1, l.t("下移", "Down")),
            ("layer-remove", 0, l.t("移除", "Remove")),
        ] {
            if let Some(dst) = i.checked_add_signed(delta).filter(|n| *n < layers.len()) {
                edit = edit.child(ctl(key, title, false, cx, move |s, _, cx| {
                    s.mutate_map(cx, |a| {
                        let rows = a.draft["resourceLayers"].as_array_mut().unwrap();
                        if delta == 0 {
                            rows.remove(i);
                            a.tab = Tab::Resources(0);
                        } else {
                            rows.swap(i, dst);
                            a.tab = Tab::Resources(dst);
                        }
                    })
                }));
            }
        }
        out = out.child(edit);
        for (title, field, options) in [
            (
                l.t("混合方式", "Blending"),
                "blend",
                &[
                    ("replace", "替换", "Replace"),
                    ("max", "最大值", "Maximum"),
                    ("add", "相加", "Add"),
                ][..],
            ),
            (
                l.t("地貌遮罩", "Terrain mask"),
                "terrainMask",
                &[
                    ("none", "无", "None"),
                    ("alluvial", "冲积", "Alluvial"),
                    ("convex_ridge", "凸脊", "Convex ridge"),
                    ("humid_slope", "湿润坡地", "Humid slopes"),
                    ("sedimentary_basin", "沉积盆地", "Sedimentary basin"),
                ][..],
            ),
            (
                l.t("噪声算法", "Noise algorithm"),
                "algorithm",
                &config::ALGORITHMS[..],
            ),
        ] {
            let mut choices = row().flex_none().flex_wrap();
            let current = if field == "algorithm" {
                &selected["noise"][field]
            } else {
                &selected[field]
            };
            for &(v, zh, en) in options {
                choices = choices.child(ctl(
                    v,
                    l.t(zh, en),
                    current == v || (v == "none" && current.is_null()),
                    cx,
                    move |s, _, cx| {
                        s.mutate_map(cx, |a| {
                            let row = &mut a.draft["resourceLayers"][i];
                            if field == "algorithm" {
                                row["noise"][field] = json!(v)
                            } else if v == "none" {
                                row.as_object_mut().unwrap().remove(field);
                            } else {
                                row[field] = json!(v)
                            }
                        })
                    },
                ));
            }
            out = out.child(muted(p, title)).child(choices);
        }
    } else {
        out = out.child(muted(
            p,
            l.t(
                "尚未添加资源生成图层。",
                "No resource layers have been added.",
            ),
        ));
    }
    stack().flex_1().child(out)
}

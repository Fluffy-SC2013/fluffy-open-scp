//! Configuration evidence for the project overview. Reads saved inputs only.
use super::*;
use serde_json::Value;
use std::collections::HashMap;
pub(super) fn label(k: &str, l: Locale) -> (String, &'static str) {
    let (title,hint)=match k{
"filterSource"=>(l.t("滤镜源文件","Filter source"),l.t("在编辑页读取原版滤镜并保存源文件。","Load the original filters in Edit and save the source file.")),
"addFilter"=>(l.t("添加自定义滤镜","Add a custom filter"),l.t("在编辑页添加滤镜，并填写中英文名称。","Add a filter in Edit and enter its Chinese and English names.")),
"filterBase"=>(l.t("选择基底滤镜","Choose a base filter"),l.t("为每个自定义滤镜选择原版基底。","Select a stock base for each custom filter.")),
"filterParameters"=>(l.t("调整参数","Adjust parameters"),l.t("调整色彩与强度，预览后保存；也可保留默认参数。","Adjust color and strength, preview, then save. Defaults are valid too.")),
"cameraSource"=>(l.t("选择相机源","Choose a camera source"),l.t("在编辑页读取目标游戏的相机配置。","Read camera settings from the target game in Edit.")),
"cameraParameters"=>(l.t("调整相机参数","Adjust camera parameters"),l.t("调整缩放、角度或运动强度并保存。","Adjust zoom, angles or motion strength, then save.")),
"assetModel"=>(l.t("导入模型","Import a model"),l.t("在编辑页导入建筑模型，检查方向与尺寸。","Import the building model in Edit and check its orientation and size.")),
"assetAppearance"=>(l.t("检查外观","Review appearance"),l.t("检查材质与贴图，按需调整并保存。","Check materials and textures; adjust and save as needed.")),
"assetBehavior"=>(l.t("配置行为","Configure behavior"),l.t("按需添加行为配方与自定义信息面板。","Add behavior recipes and custom information panels as needed.")),
"mapTerrain"=>(l.t("配置地形","Configure terrain"),l.t("导入高度图或生成地形，区域范围使用 8K。","Import a heightmap or generate terrain in an 8K region.")),
"mapCities"=>(l.t("配置 CityBox","Configure CityBox"),l.t("单城地块固定占满 8K 区域，可编辑城市名称。","The single CityBox fills the 8K region. Edit the city names here.")),
"mapRoads"=>(l.t("配置区域连接","Connect the region"),l.t("绘制高速公路，未连接的端点自动延伸或裁切至区域边界。","Draw a highway. Open ends extend or clip to the region boundary.")),
"mapImages"=>(l.t("上传地图图片","Upload map images"),l.t("在地图项目配置中按用途上传封面等图片。","Upload covers and other images by purpose in map project settings.")),
"mapSource"=>(l.t("选择地图源","Choose a map source"),l.t("在编辑页选择已有地图及要修改的城市。","Select an existing map and the city to edit.")),
"mapResources"=>(l.t("编辑资源分布","Edit resource distribution"),l.t("选择资源层，绘制分布并保存。","Choose a resource layer, paint its distribution, then save.")),
"roadRecipe"=>(l.t("选择道路配方","Choose a road recipe"),l.t("在编辑页选择已支持的道路基底配方。","Select a supported base road recipe in Edit.")),
"roadSection"=>(l.t("调整道路断面","Adjust the cross section"),l.t("按需编辑断面和路灯，也可沿用配方默认值。","Edit the cross section and streetlights, or keep the recipe defaults.")),
"roadMenu"=>(l.t("配置道路菜单","Configure the road menu"),l.t("按需调整菜单顺序、图标与成本。","Adjust menu order, icons and costs as needed.")),
"publication"=>(l.t("配置发布信息","Configure publication"),l.t("位于“发布与安装”页；按需填写版本、封面与介绍。构建必填项见配置检测。","In Publish & install, optionally set the version, cover and description. See Build configuration for required fields.")),
"name"=>(l.t("项目名称","Name"),""),"author"=>(l.t("作者","Author"),""),"version"=>(l.t("版本","Version"),""),"description"=>(l.t("描述","Description"),""),
"ground"=>(l.t("地块地面","Lot ground"),l.t("在地面绘制中应用自绘地面，或从 Lot 库选择原版地块并保存。","Apply custom ground or select a stock Lot, then save.")),
"scripts"=>(l.t("城市模拟脚本","City simulation scripts"),""),
"render"=>(l.t("着色器库与渲染脚本","Shader library and RenderScript"),""),
"language"=>(l.t("地图语言","Map language"),""),
"thumb"=>(l.t("地图选择封面","Map selection cover"),""),
"loadingBackdrop"=>(l.t("加载界面封面","Loading screen cover"),""),
"browseSellSheet"=>(l.t("存档封面","Saved game cover"),""),
_=>return (k.to_owned(),"")
 };
    (title.to_owned(), hint)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Ready,
    Missing,
    Unknown,
    Invalid,
}
use State::*;
impl From<bool> for State {
    fn from(b: bool) -> State {
        if b { Ready } else { Missing }
    }
}
#[derive(Debug)]
pub(super) struct Check {
    pub key: &'static str,
    pub state: State,
    pub optional: bool,
    pub detail: String,
}
#[derive(Default)]
pub(super) struct Evidence {
    pub checks: Vec<Check>,
    pub errors: Vec<String>,
    pub distribution: Option<service::distribution::DistributionStatus>,
    pub capture: bool,
}
pub(super) fn kind(m: &Value) -> String {
    if m["build"]["kind"] == "road" {
        return "road".into();
    }
    m.get("mod_type")
        .or_else(|| m.get("modType"))
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| {
            if matches!(
                m["workflow"].as_str(),
                Some("map" | "whole-region" | "generated")
            ) {
                "map".into()
            } else if m.is_object() {
                "assets".into()
            } else {
                String::new()
            }
        })
}
fn schema<'a>(m: &'a Value, k: &str) -> Option<&'a str> {
    Some(match k {
        "assets" => "asset.lot.json",
        "picture_filter" => "schemas/picture_filter/filters.json",
        "camera" => "schemas/camera/camera.json",
        "road" => m["build"]["schema"]
            .as_str()
            .unwrap_or("schemas/road/schema.json"),
        "map_resources" => "schemas/map_resources/schema.json",
        "map" => m["map_editor"]["schema"].as_str()?,
        _ => return None,
    })
}
pub(super) async fn read(
    a: &Services,
    project: &str,
    m: &Value,
    files: &[CodeTreeNode],
    truncated: bool,
) -> Evidence {
    let k = kind(m);
    let mut e = Evidence {
        capture: !matches!(
            k.as_str(),
            "road" | "camera" | "picture_filter" | "numeric_tuning"
        ),
        ..Default::default()
    };
    let mut doc = Value::Null;
    let mut bad = false;
    if let Some(path) = schema(m, &k) {
        match code_read_text(
            &a.state,
            CodePathRequest {
                project: project.to_owned(),
                relative_path: path.to_owned(),
            },
        )
        .await
        {
            Ok(text) => match serde_json::from_str::<Value>(&text.content) {
                Ok(v) if v.is_object() => doc = v,
                result => {
                    bad = true;
                    e.errors.push(format!(
                        "{path} · {}",
                        result
                            .err()
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "JSON".into())
                    ));
                }
            },
            Err(err) if err.code == "not_found" => {}
            Err(err) => {
                bad = true;
                e.errors.push(format!("{path} · {}", error_text(err)))
            }
        }
    }
    let mut env = Value::Null;
    if let Some(action) = match k.as_str() {
        "map" => Some("map-editor-check-saved"),
        "assets" => Some("asset-editor-check-ground"),
        _ => None,
    } {
        match code_flow(
            &a.state,
            FlowRequest {
                project: project.into(),
                action: action.into(),
                payload: Value::Null,
            },
        )
        .await
        {
            Ok(value) => env = value,
            Err(err) => {
                if k == "assets" {
                    env = serde_json::json!({"required":true});
                }
                e.errors.push(error_text(err));
            }
        }
    }
    if let Some(err) = env["draftError"].as_str() {
        bad = true;
        e.errors.push(err.to_owned())
    }
    e.checks = check(m, &doc, &env, files, truncated, bad);
    match service::distribution::distribution_status(&a.state, project.into()).await {
        Ok(v) => e.distribution = Some(v),
        Err(err) => e.errors.push(error_text(err)),
    }
    e
}
fn filled(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}
fn items(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn key(path: &str) -> String {
    path.replace('\\', "/")
        .trim_start_matches("./")
        .to_lowercase()
}
// projectAuthoringSteps.ts compares JS numbers. Map drafts serialize metre
// values as floats, while older hand-authored schemas can use integers.
// Keep the exact 8K bounds and the Vue width/height ?? size fallback.
fn city_box_ready(doc: &Value) -> bool {
    let [city] = items(&doc["cities"]) else {
        return false;
    };
    let dimension = |key: &str| {
        city.get(key)
            .filter(|value| !value.is_null())
            .unwrap_or(&city["size"])
            .as_f64()
    };
    doc["sideMeters"].as_f64() == Some(8192.0)
        && dimension("width") == Some(8192.0)
        && dimension("height") == Some(8192.0)
        && city["x"].as_f64() == Some(0.0)
        && city["y"].as_f64() == Some(0.0)
}
fn check(
    m: &Value,
    d: &Value,
    env: &Value,
    files: &[CodeTreeNode],
    truncated: bool,
    bad: bool,
) -> Vec<Check> {
    let kind = kind(m);
    let mut checks = vec![];
    let mut add = |key, state, optional, detail| {
        checks.push(Check {
            key,
            state,
            optional,
            detail,
        })
    };
    let k = kind.as_str();
    if matches!(k, "assets" | "map") {
        for field in ["name", "version", "author", "description"] {
            add(
                field,
                filled(&m[field]).into(),
                field == "description" && k == "map",
                String::new(),
            )
        }
    }
    let verified = |value: bool| if bad { Unknown } else { value.into() };
    let file_index: HashMap<_, _> = files
        .iter()
        .filter(|f| f.kind != "folder")
        .map(|f| (key(&f.relative_path), f.size))
        .collect();
    let file = |v: &Value| match v.as_str().filter(|s| !s.trim().is_empty()) {
        None => Missing,
        Some(path) => match file_index.get(&key(path)) {
            Some(Some(0)) => Invalid,
            Some(Some(_)) => Ready,
            None if !truncated => Invalid,
            _ => Unknown,
        },
    };
    let source = &d["source"];
    match k {
        "assets" => {
            let wb = &d["editor"]["workbench"];
            let native =
                wb["source"] == "native" && filled(&wb["packagePath"]) && !wb["tgi"].is_null();
            let primary = wb.get("assetPath").unwrap_or(&wb["nativeLotm"]);
            let mut models = vec![primary];
            models.extend(items(&wb["lodModels"]));
            let verify = |refs: Vec<&Value>| {
                let mut failed = vec![];
                let mut result = Ready;
                for f in refs {
                    let state = file(f);
                    if state != Ready {
                        failed.push(f.as_str().unwrap_or_default());
                        if result != Invalid {
                            result = if state == Unknown { Unknown } else { Invalid }
                        }
                    }
                }
                (result, failed.join(" · "))
            };
            let (model, detail) = if bad {
                (Unknown, String::new())
            } else if wb["modelRemoved"] == true || (!native && !filled(primary)) {
                (Missing, String::new())
            } else if native {
                (Ready, String::new())
            } else {
                verify(models)
            };
            add("assetModel", model, false, detail);
            let slots: Vec<_> = [
                "params",
                "materialParams",
                "slot1",
                "slot2",
                "slot3",
                "slot4",
                "slot5",
            ]
            .into_iter()
            .map(|n| &wb["materialSlots"][n])
            .filter(|v| filled(v))
            .collect();
            let (appearance, detail) = if model != Ready {
                (Unknown, String::new())
            } else if native || wb["nativeBlender"] == true {
                (Ready, String::new())
            } else if slots.is_empty() {
                (Unknown, String::new())
            } else {
                verify(slots)
            };
            add(
                "assetAppearance",
                appearance,
                model == Ready && appearance == Unknown,
                detail,
            );
            if env["required"] == true {
                add(
                    "ground",
                    env["configured"].as_bool().map_or(Unknown, State::from),
                    false,
                    String::new(),
                )
            }
            add(
                "assetBehavior",
                verified(
                    items(&wb["logic"]["nodes"])
                        .iter()
                        .any(|n| n["kind"] == "behavior-leaf")
                        || !items(&d["semantics"]["behaviors"]).is_empty(),
                ),
                true,
                String::new(),
            );
        }
        "map" => {
            let gen_mode = d["generation"]["mode"].as_str();
            let terrain = if matches!(gen_mode, Some("grayscale" | "baked")) {
                env["terrainAsset"].as_bool().map_or(Unknown, verified)
            } else {
                verified(matches!(gen_mode, Some("noise" | "coastal")))
            };
            add("mapTerrain", terrain, false, String::new());
            add(
                "mapCities",
                verified(city_box_ready(d)),
                false,
                String::new(),
            );
            let highway = items(&d["routes"])
                .iter()
                .any(|r| r["kind"] == "highway" && items(&r["vertices"]).len() >= 2);
            let route = env["routeError"].as_str().unwrap_or_default();
            add(
                "mapRoads",
                if !route.is_empty() {
                    Invalid
                } else if highway && env.is_null() {
                    Unknown
                } else {
                    verified(highway)
                },
                false,
                route.into(),
            );
            let known = |b: bool| if env.is_null() { Unknown } else { b.into() };
            let lang = env["language"].as_str().unwrap_or_default();
            add(
                "language",
                if !lang.is_empty() && !matches!(lang, "zh-CN" | "en-US" | "zh-TW") {
                    Invalid
                } else {
                    known(!lang.is_empty())
                },
                false,
                lang.into(),
            );
            for loc in ["zh-CN", "en-US", "zh-TW"] {
                if loc == "zh-TW" && lang != loc {
                    continue;
                }
                let labels = items(&env["labels"][loc]);
                add(
                    loc,
                    known(labels.len() == 4 && labels.iter().all(filled)),
                    false,
                    String::new(),
                )
            }
            for (field, filename) in [
                ("app", "SimCity_App.package"),
                ("game", "SimCity_Game.package"),
                ("terrain", "SimCity_RegionTerrain0.package"),
                ("ep1", "SimCityDataEP1.package"),
                ("locale", "Locale/…/Data.package"),
            ] {
                add(
                    filename,
                    known(filled(&env["sources"][field])),
                    false,
                    String::new(),
                )
            }
            add(
                "scripts",
                env["scripts"].as_bool().map_or(Unknown, State::from),
                false,
                String::new(),
            );
            add(
                "render",
                match env["render"].as_str() {
                    None => Unknown,
                    Some("") => Ready,
                    _ => Invalid,
                },
                false,
                env["render"].as_str().unwrap_or_default().into(),
            );
            for image in ["thumb", "loadingBackdrop", "browseSellSheet"] {
                add(
                    image,
                    match env["images"][image].as_bool() {
                        Some(true) => Ready,
                        Some(false) => Invalid,
                        None => known(false),
                    },
                    true,
                    String::new(),
                )
            }
        }
        "camera" => {
            add(
                "cameraSource",
                if bad { Unknown } else { file(source) },
                false,
                source.as_str().unwrap_or_default().into(),
            );
            add(
                "cameraParameters",
                verified(!items(&d["edits"]).is_empty() || d["motionStrength"].is_number()),
                false,
                String::new(),
            )
        }
        "map_resources" => {
            add(
                "mapSource",
                verified(
                    filled(&source["egbFile"])
                        || filled(&source["packagePath"]) && filled(&source["group"]),
                ),
                false,
                String::new(),
            );
            add(
                "mapResources",
                verified(!items(&d["strokes"]).is_empty()),
                false,
                String::new(),
            )
        }
        "road" => {
            let roads: Vec<_> = if d["assets"].is_array() {
                items(&d["assets"]).iter().map(|a| &a["schema"]).collect()
            } else {
                vec![d]
            };
            add(
                "roadRecipe",
                if bad {
                    Unknown
                } else if d.is_null() || roads.is_empty() {
                    Missing
                } else if roads.iter().all(|r| filled(&r["recipe"])) {
                    Ready
                } else {
                    Invalid
                },
                false,
                String::new(),
            );
            add(
                "roadSection",
                verified(
                    roads
                        .iter()
                        .any(|r| !items(&r["section"]).is_empty() || r["composition"].is_object()),
                ),
                true,
                String::new(),
            );
            add(
                "roadMenu",
                verified(
                    roads
                        .iter()
                        .any(|r| r["menu"].as_object().is_some_and(|o| !o.is_empty())),
                ),
                true,
                String::new(),
            )
        }
        "picture_filter" => {
            let names = |n: &Value| {
                ["zh", "en"].into_iter().all(|lang| {
                    n[lang].as_str().is_some_and(|v| {
                        !v.trim().is_empty()
                            && v.chars().count() <= 80
                            && !v.chars().any(|c| c.is_control() || "<>&~^[]".contains(c))
                    })
                })
            };
            let mut state = file(&source["bundle"]);
            let original = items(&d["originalNames"]);
            if state == Ready
                && (original.len() != 21
                    || !original.iter().all(names)
                    || ["names", "keys", "textures"]
                        .iter()
                        .any(|field| items(&source[field]).len() != 21))
            {
                state = Invalid
            }
            add(
                "filterSource",
                if bad { Unknown } else { state },
                false,
                source["bundle"].as_str().unwrap_or_default().into(),
            );
            let entries = items(&d["entries"]);
            let mut ids = std::collections::HashSet::new();
            let valid = |b: bool| {
                if bad {
                    Unknown
                } else if entries.is_empty() {
                    Missing
                } else if b {
                    Ready
                } else {
                    Invalid
                }
            };
            add(
                "addFilter",
                valid(
                    entries.len() <= 64
                        && entries.iter().all(|entry| {
                            names(&entry["names"])
                                && entry["id"].as_str().is_some_and(|id| {
                                    (1..=64).contains(&id.len())
                                        && id
                                            .bytes()
                                            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                                        && ids.insert(id)
                                })
                        }),
                ),
                entries.is_empty(),
                String::new(),
            );
            add(
                "filterBase",
                valid(
                    entries
                        .iter()
                        .all(|entry| entry["base"].as_u64().is_some_and(|n| n < 18)),
                ),
                entries.is_empty(),
                String::new(),
            );
            let ranges = [
                ("exposure", -2., 2.),
                ("contrast", 0., 2.),
                ("saturation", 0., 2.),
                ("temperature", -1., 1.),
                ("tint", -1., 1.),
                ("gamma", 0.5, 2.),
                ("strength", 0., 1.),
            ];
            let mut invalid = vec![];
            for (i, entry) in entries.iter().enumerate() {
                for (field, min, max) in ranges {
                    if !entry["parameters"][field]
                        .as_f64()
                        .is_some_and(|x| (min..=max).contains(&x))
                    {
                        invalid.push(format!("#{} · {field}", i + 1))
                    }
                }
            }
            add(
                "filterParameters",
                valid(invalid.is_empty()),
                entries.is_empty(),
                invalid.join(" · "),
            )
        }
        _ => {}
    }
    add(
        "publication",
        (filled(&m["description"])
            || filled(&m["distribution"]["version"])
            || filled(&m["presentation"]["avatar"]))
        .into(),
        true,
        String::new(),
    );
    checks
}

#[cfg(test)]
mod tests {
    use super::{CodeTreeNode, State, check, kind};
    use serde_json::json;
    #[test]
    fn studio_saved_files_are_checked_by_path_and_size() {
        let scene = json!({"editor":{"workbench":{"assetPath":"./Model.glb","lodModels":["models/second.glb"],"materialSlots":{"slot5":"interior.png"}}}});
        let file = |p: &str, n| CodeTreeNode {
            name: p.into(),
            relative_path: p.into(),
            kind: "file",
            size: Some(n),
            children: vec![],
        };
        let mut files = vec![file("model.glb", 45), file("interior.png", 0)];
        let manifest = json!({"mod_type":"assets"});
        let at = |key: &str, truncated, files: &[CodeTreeNode]| {
            check(&manifest, &scene, &json!({}), files, truncated, false)
                .into_iter()
                .find(|c| c.key == key)
                .unwrap()
                .state
        };
        assert_eq!(at("assetModel", true, &files), State::Unknown);
        assert_eq!(at("assetModel", false, &files), State::Invalid);
        files.push(file("models\\second.glb", 50));
        assert_eq!(at("assetModel", false, &files), State::Ready);
        assert_eq!(at("assetAppearance", false, &files), State::Invalid);
        files[1].size = Some(500);
        assert_eq!(at("assetAppearance", false, &files), State::Ready);
    }
    #[test]
    fn studio_saved_manifest_alias_and_map_requirements() {
        assert_eq!(
            kind(&json!({"build":{"kind":"road"},"mod_type":"assets"})),
            "road"
        );
        assert_eq!(kind(&json!({"modType":"CAMERA"})), "camera");
        let doc = json!({"sideMeters":8192,"cities":[{"x":0,"y":0,"size":8192}],"generation":{"mode":"baked"},"routes":[{"kind":"highway","vertices":[[0,0],[1,1]]}]});
        let checks = check(
            &json!({"mod_type":"map"}),
            &doc,
            &json!({"terrainAsset":false,"routeError":"broken","images":{"thumb":true,"loadingBackdrop":false}}),
            &[],
            false,
            false,
        );
        for (key, value) in [
            ("mapCities", State::Ready),
            ("mapTerrain", State::Missing),
            ("mapRoads", State::Invalid),
            ("thumb", State::Ready),
            ("loadingBackdrop", State::Invalid),
            ("browseSellSheet", State::Missing),
        ] {
            assert_eq!(checks.iter().find(|v| v.key == key).unwrap().state, value)
        }
    }
    fn city_state(
        manifest: &serde_json::Value,
        doc: &serde_json::Value,
        unreadable: bool,
    ) -> State {
        let row = check(manifest, doc, &json!({}), &[], false, unreadable)
            .into_iter()
            .find(|v| v.key == "mapCities")
            .expect("CityBox step");
        assert!(!row.optional);
        row.state
    }
    #[test]
    fn studio_citybox_matches_saved_map_numbers_and_rejects_missing_bounds() {
        let manifest = json!({"mod_type":"map"});
        let saved: serde_json::Value = serde_json::from_str(
            r#"{"sideMeters":8192.0,"cities":[{"uid":"1026","nameEn":"Lan Zhou","size":8192.0,"x":0.0,"y":0.0}]}"#
        ).unwrap();
        assert_eq!(city_state(&manifest, &saved, false), State::Ready);
        assert_eq!(city_state(&manifest, &saved, true), State::Unknown);
        for city in [
            json!({"x":0,"y":0,"size":8192}),
            json!({"x":-0.0,"y":0,"width":8192,"height":8192.0}),
            json!({"x":0,"y":0.0,"width":null,"height":8192,"size":8192.0}),
        ] {
            assert_eq!(
                city_state(
                    &manifest,
                    &json!({"sideMeters":8192,"cities":[city]}),
                    false
                ),
                State::Ready
            );
        }
        for city in [
            json!({"x":0,"y":0}),
            json!({"x":0,"size":8192}),
            json!({"x":0.1,"y":0,"size":8192}),
            json!({"x":0,"y":-1,"size":8192}),
            json!({"x":"0","y":0,"size":8192}),
            json!({"x":0,"y":0,"size":"8192"}),
            json!({"x":0,"y":0,"size":8192,"width":4096}),
            json!({"x":0,"y":0,"size":8192,"height":8191.99}),
            json!({"x":0,"y":0,"size":8192,"height":"8192"}),
        ] {
            assert_eq!(
                city_state(
                    &manifest,
                    &json!({"sideMeters":8192.0,"cities":[city]}),
                    false
                ),
                State::Missing,
                "{city}"
            );
        }
        let city = &saved["cities"][0];
        for doc in [
            json!({}),
            json!({"sideMeters":8192,"cities":[]}),
            json!({"sideMeters":8192,"cities":[city,city]}),
            json!({"sideMeters":4096.0,"cities":[city]}),
            json!({"sideMeters":"8192","cities":[city]}),
        ] {
            assert_eq!(city_state(&manifest, &doc, false), State::Missing, "{doc}");
        }
    }
    #[test]
    #[ignore = "requires OPENSCP_CITYBOX_PROJECT pointing to a saved 8K single-city project"]
    fn studio_citybox_saved_project_readonly() {
        let root = std::path::PathBuf::from(
            std::env::var_os("OPENSCP_CITYBOX_PROJECT").expect("OPENSCP_CITYBOX_PROJECT"),
        )
        .canonicalize()
        .unwrap();
        let read = |path: &std::path::Path| -> serde_json::Value {
            let file = root.join(path).canonicalize().unwrap();
            assert!(file.starts_with(&root));
            serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
        };
        let manifest = read(std::path::Path::new("package.json"));
        let kind = kind(&manifest);
        assert_eq!(kind, "map");
        let schema = super::schema(&manifest, &kind).expect("map_editor.schema");
        let draft = read(std::path::Path::new(schema));
        assert_eq!(
            city_state(&manifest, &draft, false),
            State::Ready,
            "{schema}"
        );
    }
    #[test]
    fn studio_filter_invalid_parameters_do_not_show_ready() {
        let doc = json!({"entries":[{"id":"1","names":{"zh":"镜头","en":"Lens"},"base":18,"parameters":{"exposure":12.}}]});
        let checks = check(
            &json!({"mod_type":"picture_filter"}),
            &doc,
            &json!({}),
            &[],
            false,
            false,
        );
        assert_eq!(checks[1].state, State::Ready);
        assert_eq!(checks[2].state, State::Invalid);
        assert_eq!(checks[3].state, State::Invalid);
        assert!(checks[3].detail.contains("exposure"));
    }
}

//! Schema adapter for the frozen, fully assembled Half Coast recipe.
use super::Schema;
use sc_properties::region_authoring::{CoastalRegionSpec, RegionLocale, RetailSources};
use serde_json::Value;
use std::{collections::BTreeMap, path::PathBuf};

pub(super) fn input_paths(config: &Value) -> Result<BTreeMap<String, PathBuf>, String> {
    if config["recipe"] != sc_map::half_coast::RECIPE {
        return Err("Unknown map recipe version".into());
    }
    let mut paths = BTreeMap::new();
    for field in ["terrain", "ep1", "app", "game", "locale"] {
        let path = config["sources"][field]
            .as_str()
            .filter(|p| !p.is_empty())
            .ok_or_else(|| format!("Missing map source {field}"))?;
        paths.insert(field.into(), PathBuf::from(path));
    }
    for field in ["launcher", "panel"] {
        let path = config["shared_sources"][field]
            .as_str()
            .filter(|p| !p.is_empty())
            .ok_or_else(|| format!("Missing effective shared UI source {field}"))?;
        paths.insert(format!("shared_{field}"), PathBuf::from(path));
    }
    Ok(paths)
}
fn language(config: &Value) -> Result<RegionLocale, String> {
    match config["language"].as_str() {
        Some("en-US") => Ok(RegionLocale::EnUs),
        Some("zh-CN") => Ok(RegionLocale::ZhCn),
        Some("zh-TW") => Ok(RegionLocale::ZhTw),
        _ => Err("Unsupported map language".into()),
    }
}
pub(super) fn validate(config: &Value) -> Result<(), String> {
    language(config)?;
    if config["forest"] != true || config["artwork"] != "generated-isometric-v1" {
        return Err("Verified map recipe requires its forest and artwork contracts".into());
    }
    for key in config
        .as_object()
        .ok_or("Expected map recipe config object")?
        .keys()
    {
        if ![
            "recipe",
            "seed",
            "language",
            "sources",
            "shared_sources",
            "labels",
            "forest",
            "artwork",
        ]
        .contains(&key.as_str())
        {
            return Err(format!("Unsupported map recipe field {key}"));
        }
    }
    for lang in ["en-US", "zh-CN", config["language"].as_str().unwrap()] {
        let labels = config["labels"][lang]
            .as_array()
            .ok_or_else(|| format!("Missing map labels for {lang}"))?;
        if labels.len() != 4
            || labels
                .iter()
                .any(|v| v.as_str().is_none_or(|text| text.trim().is_empty()))
        {
            return Err(format!("Expected four nonempty map labels for {lang}"));
        }
    }
    if config["seed"]
        .as_u64()
        .filter(|v| *v <= u32::MAX as u64)
        .is_none()
    {
        return Err("Invalid map seed".into());
    }
    for (_, path) in input_paths(config)? {
        if !path.is_file() {
            return Err(format!("Missing map source {}", path.display()));
        }
    }
    Ok(())
}
pub(super) fn build(schema: &Schema) -> Result<sc_map::half_coast::Build, String> {
    validate(&schema.config)?;
    let paths = input_paths(&schema.config)?;
    let open = |key: &str| dbpf::Package::open(&paths[key]).map_err(|e| e.to_string());
    let terrain = open("terrain")?;
    let ep1 = open("ep1")?;
    let app = open("app")?;
    let game = open("game")?;
    let locale = open("locale")?;
    let built = sc_map::half_coast::build(
        &RetailSources {
            terrain: &terrain,
            ep1: &ep1,
            app: &app,
            game: &game,
            locale: &locale,
            language: language(&schema.config)?,
        },
        CoastalRegionSpec {
            seed: schema.config["seed"].as_u64().unwrap() as u32,
        },
    )?;
    let labels: Vec<String> = schema.config["labels"][schema.config["language"].as_str().unwrap()]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    let built = sc_map::half_coast::with_labels(
        built,
        &labels.try_into().map_err(|_| "Invalid map label count")?,
    )?;
    sc_map::half_coast::with_shared_ui(built, &open("shared_launcher")?, &open("shared_panel")?)
}

pub(super) fn default_config() -> Value {
    serde_json::json!({"recipe":sc_map::half_coast::RECIPE,"seed":523,"language":"en-US","sources":{"terrain":"","ep1":"","app":"","game":"","locale":""},"shared_sources":{"launcher":"","panel":""},"forest":true,"artwork":"generated-isometric-v1","labels":{
        "en-US":["Half Coast","An eight-kilometre coast with one city.","East Shore","A highway crosses the eastern half."],
        "zh-CN":["半海湾","八公里见方的海岸，设有一座城市。","东岸","一条高速公路贯穿东半部陆地。"],
        "zh-TW":["半海灣","八公里見方的海岸，設有一座城市。","東岸","一條高速公路貫穿東半部陸地。"]
    }})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mod_flow::{digest, initialize, save_node};
    #[test]
    fn recipe_preserves_bilingual_labels_and_rejects_contract_bypasses() {
        let mut config = default_config();
        assert_eq!(config["labels"]["zh-CN"].as_array().unwrap().len(), 4);
        assert_eq!(config["labels"]["en-US"].as_array().unwrap().len(), 4);
        config["forest"] = serde_json::json!(false);
        assert!(validate(&config).unwrap_err().contains("forest"));
        config["forest"] = serde_json::json!(true);
        config["unknown"] = serde_json::json!(1);
        assert!(validate(&config).unwrap_err().contains("Unsupported"));
    }
    #[test]
    #[ignore = "requires OPENSCP_HALF_COAST_SOURCE_DIR and OPENSCP_HALF_COAST_REFERENCE; read-only installed data"]
    fn saved_project_reproduces_latest_half_coast() {
        let source =
            PathBuf::from(std::env::var_os("OPENSCP_HALF_COAST_SOURCE_DIR").expect("source"));
        let reference =
            std::fs::read(std::env::var_os("OPENSCP_HALF_COAST_REFERENCE").expect("reference"))
                .unwrap();
        // Verify reference identity BEFORE any comparison with a new build.
        assert_eq!(digest(&reference), sc_map::half_coast::GOLDEN_SHA256);
        let root = PathBuf::from(
            std::env::var_os("OPENSCP_HALF_COAST_PROJECT").expect("explicit new project output"),
        );
        std::fs::create_dir(&root).unwrap();
        let state = initialize(
            &root,
            "Half Coast reproduction",
            "OpenSCP",
            "Verified forest and transport sample",
            "map",
            "half-coast",
        )
        .unwrap();
        let mut schema = state
            .schemas
            .iter()
            .find(|s| s.kind == "map-recipe")
            .unwrap()
            .clone();
        for (key, file) in [
            ("terrain", "SimCity_RegionTerrain0.package"),
            ("ep1", "SimCityDataEP1.package"),
            ("app", "SimCity_App.package"),
            ("game", "SimCity_Game.package"),
            ("locale", "Locale/en-us/Data.package"),
        ] {
            schema.config["sources"][key] = serde_json::json!(source.join(file));
        }
        schema.config["shared_sources"]["launcher"] =
            serde_json::json!(source.join("000_LauncherTweak.package"));
        schema.config["shared_sources"]["panel"] =
            serde_json::json!(source.join("openscp-panel-runtime-v1.package"));
        schema.config["language"] = serde_json::json!("zh-TW");
        let state = save_node(&root, &state.revision, schema.clone()).unwrap();
        assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);
        assert_eq!(
            state.manifest["map"]["generation"][0]["config"]["seed"],
            523
        );
        let ticket = crate::mod_flow::map_project::project_schema(&root)
            .unwrap()
            .unwrap();
        let (tx, _rx) = std::sync::mpsc::channel();
        let result = crate::mod_flow::map_project::build_saved(&root, &ticket, tx).unwrap();
        let actual = std::fs::read(&result.path).unwrap();
        assert_eq!(digest(&actual), digest(&reference));
        assert_eq!(actual, reference);
        for (name, instance) in [
            ("000_LauncherTweak.package", 0x696447ea),
            ("openscp-panel-runtime-v1.package", 0x7ccc548c),
        ] {
            let package = dbpf::Package::open(source.join(name)).unwrap();
            let id = dbpf::ResourceId {
                type_id: 0x67771f5c,
                group: 0x40464200,
                instance,
            };
            let expected = package.read(package.entry(id).unwrap()).unwrap();
            let sidecar = result.path.parent().unwrap().join(format!(
                "shared-ui/{instance:08X}-{}.js",
                &digest(&expected)[..16]
            ));
            assert_eq!(
                std::fs::read(sidecar).unwrap(),
                expected,
                "Existing shared runtime must be preserved"
            );
        }
        let expected = dbpf::memory::entries(&reference).unwrap();
        let built = dbpf::memory::entries(&actual).unwrap();
        assert_eq!(expected, built);
        assert_eq!(built.len(), 714);
        assert_eq!(
            built.iter().filter(|e| e.id.type_id == 0x03e421ed).count(),
            341
        );
        println!(
            "Actions saved-project SHA256 {}: 714/714 resources and full package bytes equal; artifact {}",
            result.sha256,
            result.path.display()
        );
        // Existing project, language switch, and a different seed use the same recipe.
        schema.config["seed"] = serde_json::json!(524);
        schema.config["language"] = serde_json::json!("en-US");
        let state = save_node(&root, &state.revision, schema).unwrap();
        assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(
            crate::mod_flow::map_project::build_saved(&root, &ticket, tx)
                .unwrap_err()
                .contains("changed")
        );
        assert!(
            rx.iter()
                .last()
                .unwrap()
                .detail
                .as_str()
                .unwrap()
                .contains("changed")
        );
        let ticket = crate::mod_flow::map_project::project_schema(&root)
            .unwrap()
            .unwrap();
        let (tx, _rx) = std::sync::mpsc::channel();
        let changed = crate::mod_flow::map_project::build_saved(&root, &ticket, tx).unwrap();
        assert_ne!(changed.sha256, result.sha256);
        assert_eq!(changed.resource_count, 714);
        let rows = dbpf::memory::entries(&std::fs::read(changed.path).unwrap()).unwrap();
        let locale = rows
            .iter()
            .find(|e| e.id.type_id == 0x0a98eaf0 && e.id.instance == 0x477a301c)
            .unwrap();
        assert!(String::from_utf8_lossy(&locale.data).contains("Half Coast"));
        println!(
            "Existing-project seed 524 / en-US build also passed; stale saved ticket rejected"
        );
    }
}

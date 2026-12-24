//! Locate authoring inputs without requiring knowledge of package names.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub(super) fn discover(payload: &Value) -> Result<Value, String> {
    let selected = payload["directory"].as_str().filter(|s| !s.trim().is_empty());
    let root = selected.map(PathBuf::from).or_else(super::map_sources::installation);
    let root = root.map(|path| if path.join("SimCityData").is_dir() { path.join("SimCityData") } else { path });
    let mut sources = serde_json::Map::new();
    let mut shared = serde_json::Map::new();
    let mut missing = Vec::new();
    let mut choose = |group: &str, key: &str, candidates: Vec<PathBuf>| {
        let existing = payload[group][key].as_str().filter(|s| !s.is_empty()).map(PathBuf::from);
        let found = if selected.is_none() { existing.filter(|p| p.is_file()) } else { None }
            .or_else(|| candidates.into_iter().find(|p| p.is_file()));
        if found.is_none() && group == "sources" { missing.push(key.to_string()); }
        found.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    };
    for (key, filename) in [("app", "SimCity_App.package"), ("ep1", "SimCityDataEP1.package"),
        ("game", "SimCity_Game.package"), ("terrain", "SimCity_RegionTerrain0.package")] {
        sources.insert(key.into(), json!(choose("sources", key, root.iter().map(|r| r.join(filename)).collect())));
    }
    let mut locales = Vec::new();
    if let Some(root) = &root {
        let language = payload["language"].as_str().unwrap_or("en-US").to_ascii_lowercase();
        for directory in [root.join("Locale"), root.parent().unwrap_or(Path::new("")).join("SimCity/Locale"), root.parent().unwrap_or(Path::new("")).join("Locale")] {
            for lang in [&language[..], "en-us", "zh-tw", "zh-cn"] { locales.push(directory.join(lang).join("Data.package")); }
            if let Ok(entries) = std::fs::read_dir(&directory) {
                let mut other = entries.flatten().map(|e| e.path().join("Data.package")).collect::<Vec<_>>();
                other.sort(); locales.extend(other);
            }
        }
    }
    sources.insert("locale".into(), json!(choose("sources", "locale", locales)));
    for (key, filename, fallback) in [("launcher", "000_LauncherTweak.package", "SimCity_App.package"),
        ("panel", "openscp-panel-runtime-v1.package", "SimCity_Game.package")] {
        let candidates = root.iter().flat_map(|r| [r.join(filename), r.join(fallback)]).collect();
        shared.insert(key.into(), json!(choose("shared_sources", key, candidates)));
    }
    Ok(json!({"directory": root.map(|r| r.to_string_lossy().into_owned()).unwrap_or_default(),
        "sources":sources,"shared_sources":shared,"missing":missing,"ready":missing.is_empty()}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn community_guidance_map_source_discovery_handles_root_single_locale_and_optional_ui() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("tmp/community-guidance-20261206").join(format!("map-discovery-{}",std::process::id()));
        let data = root.join("SimCityData");
        std::fs::create_dir_all(data.join("Locale/fr-fr")).unwrap();
        for name in ["SimCity_App.package","SimCityDataEP1.package","SimCity_Game.package","SimCity_RegionTerrain0.package","Locale/fr-fr/Data.package"] {
            std::fs::write(data.join(name), b"fixture").unwrap();
        }
        let result = discover(&json!({"directory":root})).unwrap();
        assert_eq!(result["ready"],true);
        assert_eq!(result["directory"],data.to_string_lossy().as_ref());
        assert_eq!(result["shared_sources"]["launcher"],result["sources"]["app"]);
        std::fs::remove_file(data.join("SimCityDataEP1.package")).unwrap();
        let missing=discover(&json!({"directory":data})).unwrap();
        assert_eq!(missing["missing"],json!(["ep1"]));
        assert_eq!(missing["ready"],false);
    }
}

// Read only the saved inputs. Opening the editor here would initialize a blank
// project and write a new revision merely by visiting the overview.
pub(super) fn check_saved(root: &Path) -> Result<Value, String> {
    let manifest = super::read_json(&root.join("package.json"))?;
    if manifest["mod_type"] != "map" {
        return Err("mapEditor.notMap".into());
    }
    let recipe_path = manifest["nodes"].as_array().into_iter().flatten()
        .find(|node| node["kind"] == "map-recipe")
        .and_then(|node| node["schema"].as_str());
    let config = match recipe_path {
        Some(path) => super::read_json(&super::safe_path(root, path)?)?["config"].clone(),
        None => Value::Null,
    };
    let sources = discover(&config)?["sources"].clone();
    let scripts = sources["game"].as_str().filter(|s| !s.is_empty())
        .map(|game| super::map_8k::city_scripts(Path::new(game)).is_ok());
    // Run the same in-memory render resource checks as the 8K writer.
    let render = sources["app"].as_str().filter(|s| !s.is_empty()).map(|app| {
        dbpf::Package::open(Path::new(app)).map_err(|e| e.to_string())
            .and_then(|package| sc_map::runtime_targets::surface_entries(&package, 8192))
            .err().unwrap_or_default()
    });
    let exists = |value: &Value| value.as_str().filter(|s| !s.is_empty())
        .map(|path| super::safe_path(root, path).is_ok_and(|file| file.is_file()));
    let mut images = serde_json::Map::new();
    for key in ["thumb", "loadingBackdrop", "browseSellSheet"] {
        images.insert(key.to_string(), json!(exists(&config["images"][key])));
    }
    let mut terrain_asset = None;
    let mut route_error = None;
    let mut draft_error = None;
    if manifest.get("map_editor").is_some() {
        match super::map_editor::load(root, &manifest, 523) {
            Ok(mut draft) => {
                if matches!(draft.generation.mode.as_str(), "grayscale" | "baked") {
                    terrain_asset = exists(&json!(draft.generation.asset));
                }
                route_error = super::map_recipe::snap_route_ends(&mut draft).err();
            }
            Err(error) => draft_error = Some(error),
        }
    }
    Ok(json!({
        "sources":sources, "scripts":scripts, "render":render, "images":images,
        "labels":config["labels"], "language":config["language"],
        "terrainAsset":terrain_asset, "routeError":route_error, "draftError":draft_error
    }))
}

#[test]
fn overview_check_does_not_initialize_a_new_map() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
        .join("tmp/map-errors-20261224").join(format!("check-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("package.json");
    let data = br#"{"mod_type":"map","name":"New"}"#;
    std::fs::write(&file, data).unwrap();
    let result = check_saved(&root).unwrap();
    assert!(result["language"].is_null());
    assert_eq!(std::fs::read(&file).unwrap(), data);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    std::fs::remove_dir_all(root).unwrap();
}

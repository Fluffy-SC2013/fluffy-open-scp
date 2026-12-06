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

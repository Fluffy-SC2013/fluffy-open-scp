//! Read-only original road appearance lookup for authored editor splines.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub(super) fn load(payload: &Value) -> Result<Value, String> {
    let directory = Path::new(payload["directory"].as_str().unwrap_or(""));
    let path = |key: &str, filename: &str| -> PathBuf {
        payload["sources"][key].as_str().filter(|p| !p.is_empty())
            .map(PathBuf::from).unwrap_or_else(|| directory.join(filename))
    };
    let game_path = path("game", "SimCity_Game.package");
    let game = dbpf::Package::open(&game_path).map_err(|_| "mapEditor.roadAssetsMissing")?;
    let parent = game_path.parent().unwrap_or(directory);
    let graphics = dbpf::Package::open(parent.join("SimCity_Graphics.package")).ok();
    let app = dbpf::Package::open(path("app", "SimCity_App.package")).ok();
    let ep1 = dbpf::Package::open(path("ep1", "SimCityDataEP1.package")).ok();
    let textures: Vec<_> = [graphics.as_ref(), app.as_ref(), ep1.as_ref()].into_iter().flatten().collect();
    let roads = sc_properties::map_assets::road_assets(&game, &textures, &[0x017a430a, 0x7b7a0394]);
    if roads.textures.is_empty() { return Err("mapEditor.roadAssetsMissing".into()); }
    Ok(json!({"roadAssets":roads}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires OPENSCP_MAP_APPEARANCE_SOURCE with original packages"]
    fn original_highway_and_rail_appearances_resolve() {
        let directory = std::env::var("OPENSCP_MAP_APPEARANCE_SOURCE").unwrap();
        let result = load(&json!({"directory":directory})).unwrap();
        let assets = &result["roadAssets"];
        for id in [0x017a430au32, 0x7b7a0394] {
            let key = id.to_string();
            assert!(assets["ribbons"][&key].as_array().is_some_and(|v|!v.is_empty()) || assets["sweeps"][&key].as_array().is_some_and(|v|!v.is_empty()));
        }
        assert!(!assets["textures"].as_object().unwrap().is_empty());
        if let Ok(path) = std::env::var("OPENSCP_MAP_APPEARANCE_CAPTURE") {
            std::fs::write(path,serde_json::to_vec(&result).unwrap()).unwrap();
        }
    }
}

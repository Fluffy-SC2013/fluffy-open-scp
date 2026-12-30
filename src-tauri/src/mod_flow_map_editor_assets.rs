//! Read-only original appearance lookup for the authored editor scene. Roads,
//! terrain detail faces, forest models and shore foam come from the packages the
//! package viewer reads, so both viewers show the same ground and trees.
use base64::Engine;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

type TerrainFaces = HashMap<String, Vec<u8>>;

/// The viewer blends every face family; a half-resolved scene would hide the cause.
fn complete(
    roads: &sc_properties::map_assets::RoadAssets,
    terrain: &TerrainFaces,
    forest: &[sc_properties::map_assets::MapModel],
) -> bool {
    !roads.textures.is_empty() && terrain.len() == 4 && !forest.is_empty()
}

/// Serialises the whole appearance; any missing family becomes one named error.
fn appearance(
    roads: sc_properties::map_assets::RoadAssets,
    terrain: TerrainFaces,
    forest: Vec<sc_properties::map_assets::MapModel>,
    foam: Option<Vec<u8>>,
) -> Result<Value, String> {
    if !complete(&roads, &terrain, &forest) {
        return Err("mapEditor.roadAssetsMissing".into());
    }
    let encode = |png: Vec<u8>| base64::engine::general_purpose::STANDARD.encode(png);
    let terrain_textures = terrain
        .into_iter()
        .map(|(slot, png)| (slot, encode(png)))
        .collect::<BTreeMap<_, _>>();
    Ok(json!({
        "roadAssets": roads,
        "terrainTextures": terrain_textures,
        "forestModels": forest,
        "waterFoamPngBase64": foam.map(encode),
    }))
}

pub(super) fn load(payload: &Value) -> Result<Value, String> {
    let biome = payload["biome"]
        .as_str()
        .map(sc_map::authored_environment::Biome::parse)
        .transpose()?
        .unwrap_or_default();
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
    let mut roads = sc_properties::map_assets::road_assets(
        &game,
        &textures,
        &[
            sc_map::interchange::CITY_ROAD,
            0x017a_430a,
            0x4cb8_f48e,
            0xf77c_acd0,
            0x7b7a_0394,
            0x6f14_0e38,
            0x5509_dda9,
            0xc24e_2ff4,
        ],
    );
    sc_properties::map_assets::append_road_instances(&mut roads, &game, &textures, &[
        sc_properties::region_state::StateUnit {
            id: sc_map::interchange::UNIT, graphics_group: 0, graphics_state: 0,
            scale: 1., rotation: [1.,0.,0.,0.,1.,0.,0.,0.,1.], position: [0.;3],
        }
    ]);
    let interchange = roads.instances.pop();
    let terrain = match (app.as_ref(), biome) {
        (Some(app_pkg), sc_map::authored_environment::Biome::Temperate) => {
            sc_properties::region_3d::terrain_detail_pngs(app_pkg)
        }
        (Some(app_pkg), custom) => {
            sc_properties::region_3d::terrain_cubemap_pngs(app_pkg, custom.diffuse_cubemap())
                .unwrap_or_else(|| sc_properties::region_3d::terrain_detail_pngs(app_pkg))
        }
        (None, _) => TerrainFaces::new(),
    };
    let forest = graphics
        .as_ref()
        .map(|gfx| sc_properties::map_assets::forest_models_for_ids(gfx, &biome.tree_model_ids()))
        .unwrap_or_default();
    let foam = app.as_ref().and_then(crate::map_panel::water_foam_png);
    let mut result = appearance(roads, terrain, forest, foam)?;
    result["roadAssets"]["interchange"] = json!(interchange);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn model(id: u32) -> sc_properties::map_assets::MapModel {
        sc_properties::map_assets::MapModel {
            id,
            positions: vec![],
            normals: vec![],
            uvs: vec![],
            indices: vec![],
            diffuse_png_base64: String::new(),
        }
    }
    fn faces() -> TerrainFaces {
        ["dirt", "grass", "cliff", "sand"].map(|slot| (slot.to_string(), vec![1u8])).into_iter().collect()
    }
    fn roads(with_texture: bool) -> sc_properties::map_assets::RoadAssets {
        let mut roads = sc_properties::map_assets::RoadAssets::default();
        if with_texture { roads.textures.insert(0x017a430a, "png".into()); }
        roads
    }
    #[test]
    fn partial_appearance_is_rejected_as_a_whole() {
        let whole = appearance(roads(true), faces(), vec![model(1)], Some(vec![2u8])).unwrap();
        assert_eq!(whole["terrainTextures"]["grass"], "AQ==");
        assert_eq!(whole["forestModels"][0]["id"], 1);
        assert_eq!(whole["waterFoamPngBase64"], "Ag==");
        assert_eq!(whole["roadAssets"]["textures"][0x017a430a.to_string()], "png");
        // Missing families are reported, never silently drawn as flat fallbacks.
        assert_eq!(appearance(roads(true), faces(), vec![], None).unwrap_err(), "mapEditor.roadAssetsMissing");
        let mut partial = faces();
        partial.remove("sand");
        assert!(appearance(roads(true), partial, vec![model(1)], None).is_err());
        assert!(appearance(roads(false), faces(), vec![model(1)], None).is_err());
    }
    #[test]
    #[ignore = "requires OPENSCP_MAP_APPEARANCE_SOURCE with original packages"]
    fn original_highway_and_rail_appearances_resolve() {
        let directory = std::env::var("OPENSCP_MAP_APPEARANCE_SOURCE").unwrap();
        let result = load(&json!({"directory":directory})).unwrap();
        let assets = &result["roadAssets"];
        assert_eq!(assets["interchange"]["property"], sc_map::interchange::UNIT);
        assert!(assets["instances"].as_array().unwrap().is_empty());
        for id in [
            sc_map::interchange::CITY_ROAD,
            0x017a430au32,
            0x4cb8f48e,
            0xf77cacd0,
            0x7b7a0394,
            0x6f140e38,
            0x5509dda9,
            0xc24e2ff4,
        ] {
            let key = id.to_string();
            assert!(assets["ribbons"][&key].as_array().is_some_and(|v|!v.is_empty()) || assets["sweeps"][&key].as_array().is_some_and(|v|!v.is_empty()));
        }
        assert!(!assets["textures"].as_object().unwrap().is_empty());
        // The same ground faces, trees and shore foam the package viewer draws.
        let faces = result["terrainTextures"].as_object().unwrap();
        assert_eq!(faces.keys().collect::<Vec<_>>(), ["cliff", "dirt", "grass", "sand"]);
        assert!(faces.values().all(|png| png.as_str().is_some_and(|s| s.len() > 1000)));
        assert!(result["forestModels"].as_array().is_some_and(|models| models.iter().all(|model| model["indices"].as_array().is_some_and(|i| !i.is_empty()))));
        assert!(result["waterFoamPngBase64"].as_str().is_some());
        for (biome, expected_first_tree) in [
            ("coastal", 0x4df4_3690u64),
            ("tropical", 0xef33_fbce),
            ("desert", 0x395b_dbf2),
            ("delta", 0x4df4_3690),
            ("tundra", 0x4df4_3690),
        ] {
            let custom = load(&json!({"directory":directory,"biome":biome})).unwrap();
            let custom_faces = custom["terrainTextures"].as_object().unwrap();
            assert_eq!(custom_faces.keys().collect::<Vec<_>>(), ["cliff", "dirt", "grass", "sand"]);
            assert_ne!(custom_faces["grass"], faces["grass"], "biome {biome} grass face must differ from temperate");
            let trees = custom["forestModels"].as_array().unwrap();
            assert_eq!(trees.len(), 4);
            assert_eq!(trees[0]["id"].as_u64(), Some(expected_first_tree));
            assert!(trees.iter().all(|m| m["indices"].as_array().is_some_and(|i| !i.is_empty())));
        }
        assert_eq!(load(&json!({"directory":directory,"biome":"unknown"})).unwrap_err(), "mapEditor.invalidBiome");
        if let Ok(path) = std::env::var("OPENSCP_MAP_APPEARANCE_CAPTURE") {
            std::fs::write(path,serde_json::to_vec(&result).unwrap()).unwrap();
        }
    }
}

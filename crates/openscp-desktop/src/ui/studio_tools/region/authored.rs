//! Original assets for authored maps, matching mod_flow_map_editor_assets::load.
//! The editor owns the current height grid, resource fields and route geometry.
//! Keep those live inputs out of the appearance cache.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use openscp_app::map_panel::{Region3DDto, water_foam_png};
use openscp_project::MapProject;
use sc_map::authored_environment::Biome;
use sc_properties::{
    map_assets::{MapModel, forest_models_for_ids},
    region_3d::{
        Region3DPlot, RegionWaterParams, region_water_params, terrain_cubemap_pngs,
        terrain_detail_pngs,
    },
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

/// mod_flow_map_editor::preview coordinates, using the full editable field
/// instead of the downsampled preview. No file access on the initial frame.
pub(crate) fn bare(map: &MapProject) -> Region3DDto {
    let biome = Biome::parse(map.biome()).unwrap_or_default();
    let origin = -(map.meters() as f32) * 0.5;
    let water_z = map.water() as f32;
    let plots = map
        .city_boxes()
        .zip(map.city_ids())
        .zip(map.city_names())
        .zip(map.city_names_en())
        .map(|((([x, y, _, _], uid), zh), en)| Region3DPlot {
            info: None,
            x,
            y,
            z: water_z + 24.,
            uid: uid.to_owned(),
            name: Some(zh.to_owned()),
            name_en: Some(en.to_owned()),
            kind: "city".into(),
        })
        .collect();
    Region3DDto {
        height_png_base64: String::new(),
        ground_png_base64: String::new(),
        terrain_textures: HashMap::new(),
        forest_models: vec![],
        water_params: None,
        water_foam_png_base64: None,
        static_layers: None,
        static_status: "missing".into(),
        static_error: None,
        road_assets: None,
        size: map.side() as u32,
        meters_per_pixel: 8.,
        origin_world: (origin, origin),
        water_z,
        height_div: map.raw_per_meter() as f32,
        height_bias: -1024.,
        desert: biome.is_desert(),
        biome: biome.as_str(),
        display_name: None,
        display_name_en: None,
        plots,
        brushes: vec![],
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Source {
    path: PathBuf,
    bytes: u64,
    modified: SystemTime,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sources {
    game: Vec<Source>,
    ep1: Vec<Source>,
    app: Vec<Source>,
    graphics: Vec<Source>,
    terrain: Vec<Source>,
    biome: Biome,
}
impl Sources {
    pub(crate) fn for_map(map: &MapProject, game_data: Option<&Path>) -> Self {
        let source = |key| map.map_preview_source(key);
        let dirs = [
            source("game").and_then(Path::parent),
            source("app").and_then(Path::parent),
            source("terrain").and_then(Path::parent),
            game_data,
        ];
        let inputs = |key, name: &str| {
            let mut sources = Vec::<Source>::new();
            for path in source(key)
                .map(Path::to_owned)
                .into_iter()
                .chain(dirs.iter().flatten().map(|dir| dir.join(name)))
            {
                if sources.iter().any(|s| s.path == path) {
                    continue;
                }
                if let Ok(meta) = path.metadata()
                    && meta.is_file()
                    && let Ok(modified) = meta.modified()
                {
                    sources.push(Source {
                        path,
                        bytes: meta.len(),
                        modified,
                    });
                }
            }
            sources
        };
        Self {
            game: inputs("game", "SimCity_Game.package"),
            ep1: inputs("ep1", "SimCityDataEP1.package"),
            app: inputs("app", "SimCity_App.package"),
            graphics: inputs("graphics", "SimCity_Graphics.package"),
            terrain: inputs("terrain", "SimCity_RegionTerrain0.package"),
            biome: Biome::parse(map.biome()).unwrap_or_default(),
        }
    }
}
impl Sources {
    /// Load the editor's kit once per package revision, off the UI thread.
    /// The instance here is a template. No junction exists until placed.
    pub(crate) fn roads(&self) -> std::sync::Arc<sc_properties::map_assets::RoadAssets> {
        use sc_map::transport::*;
        use sc_properties::{map_assets::*, region_state::StateUnit};
        use std::sync::Arc;
        static RECENT: Mutex<Option<(Sources, Arc<RoadAssets>)>> = Mutex::new(None);
        if let Ok(cache) = RECENT.lock()
            && let Some((key, art)) = cache.as_ref()
            && key == self
        {
            return art.clone();
        }
        let open = |choices: &[Source]| {
            choices
                .iter()
                .find_map(|s| dbpf::Package::open(&s.path).ok())
        };
        let Some(game) = open(&self.game) else {
            return Arc::default();
        };
        let packages = [open(&self.graphics), open(&self.app), open(&self.ep1)];
        let textures: Vec<_> = packages.iter().flatten().collect();
        let mut art = road_assets(
            &game,
            &textures,
            &[
                sc_map::great_works::ACCESS,
                sc_map::interchange::CITY_ROAD,
                HIGHWAY_GROUND,
                HIGHWAY_BRIDGE,
                HIGHWAY_TUNNEL,
                RAIL_GROUND,
                RAIL_BRIDGE,
                RAIL_TRESTLE,
                RAIL_TUNNEL,
            ],
        );
        append_road_instances(
            &mut art,
            &game,
            &textures,
            &[StateUnit {
                id: sc_map::interchange::UNIT,
                graphics_group: 0,
                graphics_state: 0,
                scale: 1.,
                rotation: [1., 0., 0., 0., 1., 0., 0., 0., 1.],
                position: [0.; 3],
            }],
        );
        let art = Arc::new(art);
        if !art.textures.is_empty()
            && let Ok(mut cache) = RECENT.lock()
        {
            *cache = Some((self.clone(), art.clone()));
        }
        art
    }
}
#[derive(Clone, Default)]
struct Appearance {
    faces: HashMap<String, String>,
    trees: Vec<MapModel>,
    foam: Option<String>,
    water: Option<RegionWaterParams>,
}
impl Appearance {
    fn read(sources: &Sources) -> Self {
        let mut view = Self::default();
        let biome = sources.biome;
        for source in &sources.app {
            let Ok(app) = dbpf::Package::open(&source.path) else {
                continue;
            };
            if view.faces.len() != 4 {
                let faces = match biome {
                    Biome::Temperate => terrain_detail_pngs(&app),
                    Biome::Tundra => {
                        terrain_cubemap_pngs(&app, biome.diffuse_cubemap()).unwrap_or_default()
                    }
                    custom => terrain_cubemap_pngs(&app, custom.diffuse_cubemap())
                        .unwrap_or_else(|| terrain_detail_pngs(&app)),
                };
                if faces.len() > view.faces.len() {
                    view.faces = faces
                        .into_iter()
                        .map(|(name, png)| (name, STANDARD.encode(png)))
                        .collect();
                }
            }
            if view.foam.is_none() {
                view.foam = water_foam_png(&app).map(|png| STANDARD.encode(png));
            }
            if view.foam.is_some() && view.faces.len() == 4 {
                break;
            }
        }
        let ids = biome.tree_model_ids();
        for source in &sources.graphics {
            let Ok(gfx) = dbpf::Package::open(&source.path) else {
                continue;
            };
            let trees = forest_models_for_ids(&gfx, &ids);
            if trees.len() > view.trees.len() {
                view.trees = trees;
            }
            if view.trees.len() == ids.len() {
                break;
            }
        }
        // region_authoring/retail.rs::terrain_entries and multi_city.rs both
        // copy water PROP from this donor. Read only that resource, not F0.
        const DONOR_REGION: u32 = 0xc2a9_c48f;
        view.water = sources.terrain.iter().find_map(|source| {
            let pkg = dbpf::Package::open(&source.path).ok()?;
            region_water_params(&pkg, DONOR_REGION)
        });
        view
    }
}

pub(crate) fn assets(map: &MapProject) -> Region3DDto {
    assets_with_game_data(map, None)
}
pub(crate) fn assets_with_game_data(map: &MapProject, game_data: Option<&Path>) -> Region3DDto {
    static RECENT: Mutex<Option<(Sources, Appearance)>> = Mutex::new(None);
    let mut dto = bare(map);
    let sources = Sources::for_map(map, game_data);
    let cached = RECENT.lock().ok().and_then(|cache| {
        cache
            .as_ref()
            .filter(|(key, _)| key == &sources)
            .map(|(_, a)| a.clone())
    });
    let view = cached.unwrap_or_else(|| {
        let view = Appearance::read(&sources);
        if view.trees.len() == 4
            && view.faces.len() == 4
            && view.foam.is_some()
            && let Ok(mut cache) = RECENT.lock()
        {
            *cache = Some((sources, view.clone()));
        }
        view
    });
    if view.trees.is_empty() || view.faces.len() != 4 {
        dto.static_error = Some("mapEditor.roadAssetsMissing".into());
    }
    dto.forest_models = view.trees;
    dto.terrain_textures = view.faces;
    dto.water_foam_png_base64 = view.foam;
    dto.water_params = view.water;
    dto
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    #[ignore = "requires OPENSCP_MAP_EDITOR_REPRO pointing at a read-only authored map and source packages"]
    fn studio_map_authored_assets_read_only_original_packages() {
        let root =
            PathBuf::from(std::env::var_os("OPENSCP_MAP_EDITOR_REPRO").expect("map project"));
        let manifest = std::fs::read(root.join("package.json")).unwrap();
        let (map, heights) = MapProject::open(&root).unwrap();
        let initial = bare(&map);
        assert_eq!(initial.size as usize * initial.size as usize, heights.len());
        assert!(
            initial.forest_models.is_empty()
                && initial.terrain_textures.is_empty()
                && initial.water_foam_png_base64.is_none()
        );
        let start = Instant::now();
        let dto = assets(&map);
        let first = start.elapsed();
        let start = Instant::now();
        let next = assets_with_game_data(&map, None);
        let elapsed = start.elapsed();
        let biome = Biome::parse(map.biome()).unwrap();
        let ids = dto
            .forest_models
            .iter()
            .map(|tree| tree.id)
            .collect::<Vec<_>>();
        eprintln!(
            "authored {} {}x{} grid={} m sea={} div={} origin={:?} trees={:X?} faces={} water={:?} first={:?} cached={:?}",
            dto.biome,
            dto.size,
            dto.size,
            dto.meters_per_pixel,
            dto.water_z,
            dto.height_div,
            dto.origin_world,
            ids,
            dto.terrain_textures.len(),
            dto.water_params,
            first,
            elapsed
        );
        assert_eq!(dto.height_div, map.raw_per_meter() as f32);
        assert_eq!(dto.height_bias, -1024.);
        assert_eq!(dto.size as f32 * dto.meters_per_pixel, map.meters() as f32);
        assert_eq!(
            dto.origin_world,
            (-(map.meters() as f32) / 2., -(map.meters() as f32) / 2.)
        );
        assert_eq!(dto.water_z, map.water() as f32);
        assert_eq!(dto.plots.len(), map.city_boxes().count());
        assert_eq!(dto.biome, biome.as_str());
        assert_eq!(dto.desert, biome.is_desert());
        assert_eq!(ids, biome.tree_model_ids());
        assert!(dto.forest_models.iter().all(|m| !m.indices.is_empty()
            && !m.positions.is_empty()
            && !m.diffuse_png_base64.is_empty()));
        let png = |s: &str| {
            image::load_from_memory(&STANDARD.decode(s).unwrap())
                .unwrap()
                .width()
        };
        for key in ["grass", "dirt", "sand", "cliff"] {
            assert!(png(&dto.terrain_textures[key]) > 1);
        }
        assert!(png(dto.water_foam_png_base64.as_deref().unwrap()) > 1);
        assert!(dto.water_params.is_some());
        assert!(dto.ground_png_base64.is_empty() && dto.height_png_base64.is_empty());
        assert!(dto.static_error.is_none() && dto.road_assets.is_none());
        assert_eq!(next.terrain_textures, dto.terrain_textures);
        assert_eq!(
            next.forest_models[0].positions,
            dto.forest_models[0].positions
        );
        assert_eq!(manifest, std::fs::read(root.join("package.json")).unwrap());
    }
}

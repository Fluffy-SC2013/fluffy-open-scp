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
        let filename=match field {
            "terrain"=>"SimCity_RegionTerrain0.package", "ep1"=>"SimCityDataEP1.package",
            "app"=>"SimCity_App.package", "game"=>"SimCity_Game.package", _=>"Locale/en-us/Data.package",
        };
        paths.insert(field.into(), super::map_sources::resolve(config["sources"][field].as_str(),filename)?);
    }
    for field in ["launcher", "panel"] {
        let filename=if field=="launcher" {"000_LauncherTweak.package"} else {"openscp-panel-runtime-v1.package"};
        paths.insert(format!("shared_{field}"), super::map_sources::resolve(config["shared_sources"][field].as_str(),filename)?);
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
            "images",
        ]
        .contains(&key.as_str())
        {
            return Err(format!("Unsupported map recipe field {key}"));
        }
    }
    if let Some(images) = config.get("images") {
        let object = images.as_object().ok_or("Invalid map images")?;
        for (key, value) in object {
            if !["loadingBackdrop", "browseSellSheet", "thumb"].contains(&key.as_str()) {
                return Err(format!("Unsupported map image {key}"));
            }
            if !value.as_str().is_some_and(|path| !path.trim().is_empty()) {
                return Err(format!("Invalid map image path {key}"));
            }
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
    shared_ui(built,&paths)
}

fn shared_ui(built:sc_map::half_coast::Build, paths:&BTreeMap<String,PathBuf>)
    -> Result<sc_map::half_coast::Build,String> {
    let generated:Vec<_>=built.ui.iter().map(|r|(r.id,r.data.clone())).collect();
    let launcher=dbpf::Package::open(&paths["shared_launcher"]).map_err(|e|e.to_string())?;
    let panel=dbpf::Package::open(&paths["shared_panel"]).map_err(|e|e.to_string())?;
    let mut merged=sc_map::half_coast::with_shared_ui(built,&launcher,&panel)?;
    // Stock sources have no previous map card or single-city trade callback
    // patches to preserve. Keep the complete generated registry in that case.
    for ((key,stock),row) in [("shared_launcher","SimCity_App.package"),("shared_panel","SimCity_Game.package")].into_iter().zip(&mut merged.ui) {
        if paths[key].file_name().is_some_and(|name|name==stock) {
            row.data=generated.iter().find(|(id,_)|*id==row.id).ok_or("Incomplete generated map UI")?.1.clone();
        }
    }
    Ok(merged)
}

pub(super) fn project_identity(schema:&Schema, manifest:&Value, built:sc_map::half_coast::Build)
    -> Result<sc_map::half_coast::Build,String> {
    let Some(identity)=manifest.get("map_identity") else {return Ok(built)};
    let paths=input_paths(&schema.config)?;
    let open=|key:&str|dbpf::Package::open(&paths[key]).map_err(|e|e.to_string());
    sc_map::identity::isolate(built,
        identity["template"].as_str().ok_or("mapEditor.invalidMapIdentity")?,
        identity["region"].as_str().ok_or("mapEditor.invalidMapIdentity")?,
        &open("shared_launcher")?, &open("shared_panel")?)
}

/// Persist once at new-project initialization; moving/renaming a saved project
/// never changes its region, terrain, bootstrap or localization namespace.
pub(super) fn new_identity(manifest:&Value)->Value {
    let seed=serde_json::json!([manifest["created_at"],manifest["name"],manifest["author"]]).to_string();
    let digest=super::digest(seed.as_bytes());
    let mut number=(u32::from_str_radix(&digest[..8],16).unwrap()&0x7fffffff)|0x10000000;
    if number==1840525230 {number+=1;}
    serde_json::json!({"template":format!("OpenSCPMap{}",&digest[..16]),"region":number.to_string()})
}

#[cfg(test)]mod identity_tests {
    #[test]fn new_projects_get_stable_distinct_namespaces_without_rekeying_existing_projects(){
        let a=serde_json::json!({"name":"Map A","author":"Author","created_at":1});
        let b=serde_json::json!({"name":"Map B","author":"Author","created_at":1});
        assert_eq!(super::new_identity(&a),super::new_identity(&a));
        assert_ne!(super::new_identity(&a),super::new_identity(&b));
        assert_ne!(super::new_identity(&a)["region"],"1840525230");
    }
}

/// Build from the saved draft: authored terrain, resources, lanes and city box,
/// on the verified stock scaffolding. The recipe material only supplies the
/// source packages and labels.
pub(super) fn build_draft(
    schema: &Schema,
    root: &std::path::Path,
) -> Result<sc_map::half_coast::Build, String> {
    validate(&schema.config)?;
    let draft = super::map_editor::draft(root)?;
    super::map_editor::ensure_buildable(&draft)?;
    // An untouched material draft builds exactly as before; only real edits compile.
    if draft == super::map_editor::defaults(draft.generation.seed) {
        return build(schema);
    }
    let paths = input_paths(&schema.config)?;
    let open = |key: &str| dbpf::Package::open(&paths[key]).map_err(|e| e.to_string());
    let terrain = open("terrain")?;
    let ep1 = open("ep1")?;
    let app = open("app")?;
    let game = open("game")?;
    let locale = open("locale")?;
    let sources = RetailSources {
        terrain: &terrain,
        ep1: &ep1,
        app: &app,
        game: &game,
        locale: &locale,
        language: language(&schema.config)?,
    };
    let mut heights = super::map_editor_terrain::height_field(root, &draft)?;
    super::map_editor_terrain::apply_coastal_freeboard(&draft, &mut heights)?;
    let mut draft = draft;
    let mut compiled_routes = super::map_ground_routes::compile(&draft, &heights)?;
    super::map_ground_routes::roadbed_compiled(&draft, &mut compiled_routes, &mut heights);
    let mut routes = super::map_ground_routes::transport_routes(&draft, &compiled_routes, &heights)?;
    draft.routes = compiled_routes.into_iter().map(|c| c.route).collect();
    let mut compiled = super::map_editor_terrain::terrain_from_field(&draft, heights)?;
    compiled.highway = super::map_editor_terrain::highway(&draft)?;
    let resources = super::map_editor_terrain::resources(&draft, &compiled)?;
    routes.sort_by_key(|r| !sc_map::transport::is_highway_entry(r.entry_id));
    sc_map::shore_junction::join_shore(&mut routes);
    let city = super::map_editor_terrain::connected_city(&draft)?;
    if city.plot_meters == 4096. && city.plot_meters_height == 4096. {
        sc_map::native_8k::extend_highways(&mut routes, &city.markers)?;
    }
    let maps: std::collections::BTreeMap<u32, Vec<i32>> = resources
        .into_iter()
        .map(|(kind, values)| (resource_map_id(kind), values))
        .collect();
    let (width, _height) = super::map_editor_terrain::dims(&draft)?;
    let base = sc_properties::region_authoring::build_region_with_resources(
        &sources,
        &compiled,
        draft.generation.seed,
        Some(&maps),
        width,
        super::map_editor_terrain::eco_side(&draft)?,
    )?;
    // Retail road tangents are shared per vertex (C1). The per-segment chord tangents would make
    // every joint a kink, and the road-mask shader's curvature compensation then carves pits.
    let route_paths = sc_map::transport::encode_paths_smooth(&routes)?;
    // Region edge markers: cloned from the donor's plain slot-0 unit and written under the
    // stock marker entry, so every border highway end is region-linked on first load.
    let mut extra: Vec<(u32, u32, u32, [f32; 3])> = city
        .markers
        .iter()
        .map(|p| (0xE9708DA6, 0, 0x22DD0345, *p))
        .collect();
    if city.plot_meters == 4096. && city.plot_meters_height == 4096. {
        use sc_properties::region_state::highway_traffic::{CONNECTION, STARTER};
        extra.extend(city.markers.iter().map(|p| (STARTER, 13, STARTER, *p)));
        extra.extend(city.markers.iter().map(|p| (CONNECTION, 9, CONNECTION, *p)));
    }
    let built = sc_map::half_coast::overlay_with_paths_and_units(
        &sources,
        &base,
        &routes,
        &route_paths,
        &city.starters,
        &extra,
        city.plot_meters as f32,
        city.plot_meters_height as f32,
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
    let mut built = built;
    if city.plot_meters == 4096. && city.plot_meters_height == 4096. {
        built.map = sc_map::half_coast::bind_offline_city_rules(&built.map)?;
    }
    let biome = sc_map::authored_environment::Biome::parse(&draft.biome)?;
    built.map=sc_map::half_coast::authored_region_highways_smooth(&built.map,&routes)?;
    built.map=sc_map::authored_environment::sea_level(&built.map,draft.sea_level as f32)?;
    built.map=sc_map::authored_environment::apply_biome(&built.map,biome)?;
    built.map=sc_map::authored_forest_bounds::apply(&built.map)?;
    let city_meters = (city.plot_meters.max(city.plot_meters_height) * 2.0).round() as u32;
    if matches!(city_meters, 4096 | 8192) {
        built.map = sc_map::runtime_targets::with_surface_targets(&built.map, &app, city_meters)?;
    }
    let mut uploads=std::collections::BTreeMap::new();
    for (key, slot) in [
        ("loadingBackdrop", sc_map::authored_artwork::LOADING_BACKDROP_SLOT),
        ("browseSellSheet", sc_map::authored_artwork::BROWSE_SHELL_SLOT),
        ("thumb", sc_map::authored_artwork::THUMB_SLOT),
    ] {
        let Some(relative)=schema.config["images"][key].as_str().filter(|path|!path.is_empty()) else {continue};
        let path=super::safe_path(root,relative)?;
        let bytes=std::fs::read(&path).map_err(|e|format!("Missing map image {key}: {e}"))?;
        uploads.insert(slot.to_string(),sc_map::authored_artwork::normalize_png(&bytes)?);
    }
    let preview=sc_map::authored_artwork::png_for_biome(&compiled.heights,width,draft.sea_level,super::map_editor_terrain::raw_per_meter(&draft),biome)?;
    uploads.insert(sc_map::authored_artwork::ISOMETRIC_SLOT.into(),
        sc_map::artwork_routes::overlay(&preview,&routes,draft.side_meters)?);
    built.map=sc_map::authored_artwork::replace_for_biome(&built.map,&compiled.heights,width,draft.sea_level,super::map_editor_terrain::raw_per_meter(&draft),&uploads,biome)?;
    shared_ui(built,&paths)
}

/// Editor resource kind → the native map instance the package carries.
fn resource_map_id(kind: &str) -> u32 {
    match kind {
        "forest" => 0x1d52_be3e,
        "waterTable" => 0x0f92_dc56,
        "coal" => 0xd779_c976,
        "ore" => 0xd74a_f22b,
        "oil" => 0x76d1_0ff2,
        "soil" => 0x28f8_96a4,
        "windSpeed" => 0x5b9d_b0f3,
        "radiation" => 0x1d71_6f2e,
        _ => 0xf69d_f1c6,
    }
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

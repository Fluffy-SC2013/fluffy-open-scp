//! All saved map generators compile a native city from the same editor draft.
use super::Schema;
use sc_properties::region_authoring::{RegionLocale, RetailSources};
use serde_json::Value;
use std::{collections::BTreeMap, path::PathBuf};

pub(super) fn input_paths(config: &Value) -> Result<BTreeMap<String, PathBuf>, String> {
    if config["recipe"] != sc_map::half_coast::RECIPE {
        return Err("Unknown map recipe version".into());
    }
    let found = super::map_discovery::discover(config)?;
    let mut paths = BTreeMap::new();
    for (group, fields, prefix) in [
        ("sources", &["terrain", "ep1", "app", "game", "locale"][..], ""),
        ("shared_sources", &["launcher", "panel"][..], "shared_"),
    ] {
        for field in fields {
            let value = found[group][*field].as_str().filter(|v| !v.is_empty())
                .ok_or_else(|| format!("Missing map build dependency {field}"))?;
            paths.insert(format!("{prefix}{field}"), PathBuf::from(value));
        }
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

/// Work on the loaded build copy before smoothing, roadbeds, exits and
/// bootstrap generation. Keep interior junctions and authored elevations exact.
fn snap_route_ends(draft: &mut super::map_editor::Draft) -> Result<(), String> {
    let half = (draft.side_meters / 2.) as f32;
    for route in &mut draft.routes {
        let points = &mut route.vertices;
        if points.len() < 2 {
            continue;
        }
        for first in [true, false] {
            let i = if first { 0 } else { points.len() - 1 };
            let [x, y, z] = points[i];
            if x.abs() < half && y.abs() < half {
                continue;
            }
            let snapped = [x.clamp(-half, half).trunc(), y.clamp(-half, half).trunc(), z];
            if points[i] == snapped {
                continue;
            }
            points[i] = snapped;
            // A stroke drawn past an existing border point must not create
            // a zero-length segment. Keep the endpoint's height.
            loop {
                let neighbor = if first { 1 } else { points.len() - 2 };
                if points[neighbor][..2] != snapped[..2] {
                    break;
                }
                if points.len() == 2 {
                    return Err(format!("map.routes.zeroLength: {}", route.id));
                }
                points.remove(neighbor);
            }
        }
    }
    Ok(())
}

/// Build from the saved draft: authored terrain, resources, lanes and city box,
/// on the verified stock scaffolding. The recipe material only supplies the
/// source packages and labels.
pub(super) fn build_draft(
    schema: &Schema,
    manifest: &Value,
    generated: Option<&Value>,
    root: &std::path::Path,
) -> Result<sc_map::half_coast::Build, String> {
    validate(&schema.config)?;
    let mut draft = super::map_editor::load(root, manifest, schema.config["seed"].as_u64().unwrap() as u32)?;
    if let Some(config) = generated {
        // The height-only generator had no authored routes. Do not import the
        // example coastline into an unrelated noise or grayscale terrain.
        draft.routes.retain(|r| r.kind == "highway");
        let water = config["water_level_meters"].as_f64().ok_or("Missing water level")?;
        // Its unused default of zero would submerge the entire legacy preset.
        if water != 0. || config["base_meters"].as_f64().unwrap_or_default()
            + config["amplitude_meters"].as_f64().unwrap_or_default() >= 0. {
            draft.sea_level = water;
        }
    }
    super::map_editor::ensure_buildable(&draft)?;
    snap_route_ends(&mut draft)?;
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
    let mut heights = match generated {
        Some(config) => super::map_8k::import_height(root, config, super::map_editor_terrain::dims(&draft)?.0)?,
        None => super::map_editor_terrain::height_field(root, &draft)?,
    };
    let expanded = super::map_editor::is_expanded_8k(&draft);
    if expanded && generated.is_some_and(|c| c["input_mode"] == "grayscale") {
        let side = super::map_editor_terrain::dims(&draft)?.0;
        sc_map::gray_coast::condition(&mut heights, side, draft.side_meters, draft.sea_level, 32., 100);
    }
    super::map_editor_terrain::apply_coastal_freeboard(&draft, &mut heights)?;
    let mut compiled_routes = super::map_ground_routes::compile(&draft, &heights)?;
    super::map_ground_routes::roadbed_compiled(&draft, &mut compiled_routes, &mut heights);
    if expanded {
        sc_map::native_8k::release::finish_water(&mut heights, draft.sea_level)?;
    }
    let mut routes = super::map_ground_routes::transport_routes(&draft, &compiled_routes, &heights)?;
    let exits = super::map_exits::build(&draft, &compiled_routes, &heights, &mut routes)?;
    let add_exits = |built: &mut sc_map::half_coast::Build| -> Result<(), String> {
        if exits.is_empty() {return Ok(())}
        let cities = draft.cities.iter().map(|c| Ok((c.uid.parse::<u32>().map_err(|_|"mapEditor.invalidCity")?, [c.x as f32,c.y as f32],c.extent().0 as f32))).collect::<Result<Vec<_>,String>>()?;
        built.map = sc_map::interchange::install(&built.map,&ep1,&exits,&cities,draft.side_meters as f32)?;
        Ok(())
    };
    draft.routes = compiled_routes.into_iter().map(|c| c.route).collect();
    let (width, _height) = super::map_editor_terrain::dims(&draft)?;
    let labels: [String; 4] = schema.config["labels"][schema.config["language"].as_str().unwrap()]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "Invalid map label count".to_string())?;
    let biome = sc_map::authored_environment::Biome::parse(&draft.biome)?;

    if !super::map_editor::is_expanded_8k(&draft) {
        routes.sort_by_key(|r| !sc_map::transport::is_highway_entry(r.entry_id));
        super::map_shore::append(&draft, &heights, &mut routes)?;
        if draft.auto_shore == Some(true) {
            super::map_shore::split_junctions(&mut routes);
            super::map_shore::guard_curves(&draft, &heights, &mut routes);
        }
        let region_maps: std::collections::BTreeMap<u32, Vec<i32>> =
            super::map_editor_terrain::region_resources(&draft, &heights)?
                .into_iter()
                .map(|(kind, values)| (resource_map_id(kind), values))
                .collect();
        let mut city_specs = Vec::with_capacity(draft.cities.len());
        for c in &draft.cities {
            let uid = c.uid.parse::<u32>().map_err(|_| "mapEditor.invalidCity".to_string())?;
            let (cw, ch) = c.extent();
            let wind_angle_deg = draft
                .strokes
                .iter()
                .rev()
                .find(|s| {
                    s.kind == "wind"
                        && (s.x - c.x).abs() <= cw / 2.
                        && (s.y - c.y).abs() <= ch / 2.
                })
                .map(|s| s.strength);
            city_specs.push(sc_map::multi_city::CitySpec {
                uid,
                x: c.x as f32,
                y: c.y as f32,
                name_zh: c.name_zh.clone(),
                name_en: c.name_en.clone(),
                wind_angle_deg,
            });
        }
        let forest_mask = resource_mask(&region_maps, 0x1d52_be3e, width);
        let soil_mask = resource_mask(&region_maps, 0x28f8_96a4, width);
        let artwork_cities = artwork_cities(&draft);
        let raw_per_meter = super::map_editor_terrain::raw_per_meter(&draft);
        let assets = artwork_assets(&paths, biome);
        let artwork_field = sc_map::vanilla_artwork::ArtworkField {
            heights: &heights,
            side: width,
            side_meters: draft.side_meters as f32,
            sea_level: draft.sea_level as f32,
            raw_per_meter: raw_per_meter as f32,
            biome,
            forest: forest_mask.as_deref(),
            soil: soil_mask.as_deref(),
            routes: &routes,
            cities: &artwork_cities,
        };
        let region_png = sc_map::vanilla_artwork::render_region_png(&artwork_field, &assets)?;
        let mut city_zooms = Vec::with_capacity(artwork_cities.len());
        for (index, city) in city_specs.iter().enumerate() {
            city_zooms.push((
                city.uid,
                sc_map::vanilla_artwork::render_city_zoom_png(&artwork_field, index, &assets)?,
            ));
        }
        let region_spec = sc_map::multi_city::RegionSpec {
            side_meters: draft.side_meters.round() as u32,
            sea_level: draft.sea_level as f32,
            raw_per_meter,
            air: draft.air,
            heights: &heights,
            resources: &region_maps,
            routes: &routes,
            region_labels: labels,
            cities: &city_specs,
            city_zooms: &city_zooms,
        };
        let mut built = sc_map::multi_city::build(&sources, &region_spec)?;
        built.map = sc_map::authored_environment::sea_level(&built.map, draft.sea_level as f32)?;
        built.map = sc_map::authored_environment::apply_biome(&built.map, biome)?;
        built.map = sc_map::authored_forest_bounds::apply(&built.map)?;
        let mut uploads = std::collections::BTreeMap::new();
        for (key, slot) in [
            ("loadingBackdrop", sc_map::authored_artwork::LOADING_BACKDROP_SLOT),
            ("browseSellSheet", sc_map::authored_artwork::BROWSE_SHELL_SLOT),
            ("thumb", sc_map::authored_artwork::THUMB_SLOT),
        ] {
            let Some(relative) = schema.config["images"][key].as_str().filter(|p| !p.is_empty()) else {
                continue;
            };
            let path = super::safe_path(root, relative)?;
            let bytes = std::fs::read(&path).map_err(|e| format!("Missing map image {key}: {e}"))?;
            uploads.insert(slot.to_string(), sc_map::authored_artwork::normalize_png(&bytes)?);
        }
        uploads.insert(sc_map::authored_artwork::ISOMETRIC_SLOT.into(), region_png);
        built.map = sc_map::authored_artwork::replace_for_biome(
            &built.map,
            &heights,
            width,
            draft.sea_level,
            super::map_editor_terrain::raw_per_meter(&draft),
            &uploads,
            biome,
        )?;
        add_exits(&mut built)?;
        return shared_ui(built, &paths);
    }

    let mut compiled = super::map_editor_terrain::terrain_from_field(&draft, heights)?;
    compiled.highway = super::map_editor_terrain::highway(&draft)?;
    let resources = super::map_editor_terrain::resources(&draft, &compiled)?;
    routes.sort_by_key(|r| !sc_map::transport::is_highway_entry(r.entry_id));
    super::map_shore::append(&draft, &compiled.heights, &mut routes)?;
    if draft.auto_shore == Some(true) {
        super::map_shore::split_junctions(&mut routes);
        super::map_shore::guard_curves(&draft, &compiled.heights, &mut routes);
    }
    let city = super::map_editor_terrain::connected_city(&draft)?;
    sc_map::native_8k::validate_highway_ends(&routes, &city.markers)?;
    let maps: std::collections::BTreeMap<u32, Vec<i32>> = resources
        .into_iter()
        .map(|(kind, values)| (resource_map_id(kind), values))
        .collect();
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
    use sc_properties::region_state::highway_traffic::{CONNECTION, STARTER};
    extra.extend(city.markers.iter().map(|p| (STARTER, 13, STARTER, *p)));
    extra.extend(city.markers.iter().map(|p| (CONNECTION, 9, CONNECTION, *p)));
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
    let built = sc_map::half_coast::with_labels(built, &labels)?;
    let mut built = built;
    let (_, revision) = super::map_8k::city_scripts(&paths["game"])?;
    built.map = sc_map::half_coast::bind_city_revision(&built.map, revision)?;
    built.map=sc_map::half_coast::authored_region_highways_smooth(&built.map,&routes)?;
    built.map=sc_map::authored_environment::sea_level(&built.map,draft.sea_level as f32)?;
    built.map=sc_map::authored_environment::apply_biome(&built.map,biome)?;
    built.map=sc_map::authored_forest_bounds::apply(&built.map)?;
    built.map = sc_map::runtime_targets::with_surface_targets(&built.map, &app, 8192)?;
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
    let forest_mask=resource_mask(&maps,0x1d52_be3e,width);
    let soil_mask=resource_mask(&maps,0x28f8_96a4,width);
    let artwork_cities=artwork_cities(&draft);
    let raw_per_meter=super::map_editor_terrain::raw_per_meter(&draft);
    let assets=artwork_assets(&paths,biome);
    let artwork_field=sc_map::vanilla_artwork::ArtworkField{
        heights:&compiled.heights,
        side:width,
        side_meters:draft.side_meters as f32,
        sea_level:draft.sea_level as f32,
        raw_per_meter:raw_per_meter as f32,
        biome,
        forest:forest_mask.as_deref(),
        soil:soil_mask.as_deref(),
        routes:&routes,
        cities:&artwork_cities,
    };
    let region_png=sc_map::vanilla_artwork::render_region_png(&artwork_field,&assets)?;
    uploads.insert(sc_map::authored_artwork::ISOMETRIC_SLOT.into(),region_png);
    built.map=sc_map::authored_artwork::replace_for_biome(&built.map,&compiled.heights,width,draft.sea_level,raw_per_meter,&uploads,biome)?;
    if manifest.get("map_identity").is_some() {
        let uid=draft.cities.first().map(|city|city.uid.clone()).ok_or("mapEditor.invalidCity")?;
        let zoom_png=sc_map::vanilla_artwork::render_city_zoom_png(&artwork_field,0,&assets)?;
        built.map=append_artwork_png(&built.map,&format!("OpenSCPHalfCoast_{uid}_Zoom"),zoom_png)?;
    }
    add_exits(&mut built)?;
    shared_ui(built,&paths)
}

/// Resize an authored 16 m/cell resource field (full range 0..=65534) onto the
/// 8 m/cell artwork grid and normalise it to 0..=255. `None` means the map has
/// no authored value for that layer, so the renderer keeps its biome fallback.
fn resource_mask(resources: &BTreeMap<u32, Vec<i32>>, id: u32, side: usize) -> Option<Vec<u8>> {
    let values = resources.get(&id)?;
    let eco = (values.len() as f64).sqrt().round() as usize;
    if eco == 0 || eco * eco != values.len() || side == 0 {
        return None;
    }
    let mut out = vec![0u8; side * side];
    let mut any = false;
    for y in 0..side {
        let sy = (y * eco / side).min(eco - 1);
        for x in 0..side {
            let sx = (x * eco / side).min(eco - 1);
            let value = values[sy * eco + sx].clamp(0, 65_534) as u64;
            let byte = ((value * 255 + 32_767) / 65_534) as u8;
            any |= byte != 0;
            out[y * side + x] = byte;
        }
    }
    any.then_some(out)
}

/// City plots in the renderer's metre space. Extents come from the editor's
/// authoritative plot boxes (2048 m retail cities, 8192 m expanded city).
fn artwork_cities(draft: &super::map_editor::Draft) -> Vec<sc_map::vanilla_artwork::ArtworkCity> {
    draft
        .cities
        .iter()
        .map(|city| {
            let (width, height) = city.extent();
            sc_map::vanilla_artwork::ArtworkCity {
                uid: city.uid.clone(),
                x: city.x as f32,
                y: city.y as f32,
                width_meters: width as f32,
                height_meters: height as f32,
            }
        })
        .collect()
}

/// Best-effort native terrain/foam/forest appearance. Missing game assets keep
/// the procedural fallback instead of failing an otherwise valid build.
fn artwork_assets(
    paths: &BTreeMap<String, PathBuf>,
    biome: sc_map::authored_environment::Biome,
) -> sc_map::vanilla_artwork::ArtworkAssets {
    paths
        .get("app")
        .or_else(|| paths.get("game"))
        .and_then(|path| path.parent())
        .and_then(|dir| sc_map::vanilla_artwork::load_native_assets_from_game_dir(dir, biome).ok())
        .unwrap_or_default()
}

/// Add one generated artwork PNG (identity-remapped later by [`crate::identity`]).
fn append_artwork_png(map: &[u8], name: &str, png: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut rows = dbpf::memory::entries(map).map_err(|e| e.to_string())?;
    let id = dbpf::ResourceId {
        type_id: 0x2f7d_0004,
        group: 0,
        instance: sc_properties::region_3d::fnv1_lower(name),
    };
    if rows.iter().any(|row| row.id == id) {
        return Err(format!("Duplicate generated artwork row {name}"));
    }
    rows.push(dbpf::OverlayEntry::new(id, png));
    dbpf::write_uncompressed_overlay(&rows).map_err(|e| e.to_string())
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
    fn border_endpoints_are_clamped_before_route_compilation() {
        let mut draft = super::super::map_editor::defaults(523);
        draft.routes.truncate(1);
        for (input, expected) in [
            ([4096.01, -1023.93], [4096., -1023.]),
            ([-1e20, 55.8], [-4096., 55.]),
            ([27.7, 9000.], [27., 4096.]),
            ([-3.9, -4096.], [-3., -4096.]),
            ([5500., -8300.], [4096., -4096.]),
            ([4095.75, 11.8], [4095.75, 11.8]),
        ] {
            let middle = [5.25, 10.75, 1.5];
            draft.routes[0].vertices = vec![
                [input[0], input[1], 12.75], middle, [-input[0], -input[1], 5.5],
            ];
            snap_route_ends(&mut draft).unwrap();
            assert_eq!(draft.routes[0].vertices, [
                [expected[0], expected[1], 12.75], middle, [-expected[0], -expected[1], 5.5],
            ]);
        }
        draft.routes[0].vertices = vec![[0., 0., 1.], [4096., 0., 2.], [5000., 0., 3.]];
        snap_route_ends(&mut draft).unwrap();
        assert_eq!(draft.routes[0].vertices, [[0., 0., 1.], [4096., 0., 3.]]);
        draft.routes[0].vertices = vec![[4096., 0., 1.], [5100., 0., 2.]];
        assert!(snap_route_ends(&mut draft).unwrap_err().contains("map.routes.zeroLength"));
    }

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
    fn build_emits_generated_vanilla_region_and_city_zoom_artwork() {
        let Some(source) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
            return;
        };
        let source = PathBuf::from(source);
        if !source.join("SimCity_RegionTerrain0.package").is_file() {
            return;
        }
        let root = std::env::temp_dir().join(format!("openscp-vanilla-art-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        initialize(&root, "Vanilla artwork", "OpenSCP", "Generated art", "map", "half-coast").unwrap();
        let initial = super::super::map_editor::open(&root).unwrap();
        let mut recipe = initial["recipe"].clone();
        for (key, file) in [
            ("terrain", "SimCity_RegionTerrain0.package"),
            ("ep1", "SimCityDataEP1.package"),
            ("app", "SimCity_App.package"),
            ("game", "SimCity_Game.package"),
            ("locale", "Locale/en-us/Data.package"),
        ] {
            recipe["sources"][key] = serde_json::json!(source.join(file));
        }
        recipe["shared_sources"]["launcher"] = serde_json::json!(source.join("SimCity_App.package"));
        recipe["shared_sources"]["panel"] = serde_json::json!(source.join("SimCity_Game.package"));
        recipe["language"] = serde_json::json!("en-US");
        let mut draft: super::super::map_editor::Draft =
            serde_json::from_value(initial["draft"].clone()).unwrap();
        // Two 2048 m cities exercise the retail multi-city path (not the legacy 8k box).
        draft.side_meters = 8192.0;
        draft.cities = serde_json::from_value(serde_json::json!([
            {"uid":"1026","x":-2048.0,"y":0.0,"size":2048.0,"width":null,"height":null,"nameZh":"西岸","nameEn":"West Shore"},
            {"uid":"1027","x":2048.0,"y":0.0,"size":2048.0,"width":null,"height":null,"nameZh":"东岸","nameEn":"East Shore"}
        ]))
        .unwrap();
        super::super::map_editor::save(
            &root,
            &serde_json::json!({"revision": initial["revision"], "draft": draft, "recipe": recipe}),
        )
        .unwrap();
        let ticket = crate::mod_flow::map_project::project_schema(&root).unwrap().unwrap();
        let (tx, _rx) = std::sync::mpsc::channel();
        let result = crate::mod_flow::map_project::build_saved(&root, &ticket, tx).unwrap();
        let actual = std::fs::read(&result.path).unwrap();
        let rows = dbpf::memory::entries(&actual).unwrap();
        let manifest = crate::mod_flow::inspect(&root).unwrap().manifest;
        let template = manifest["map_identity"]["template"]
            .as_str()
            .unwrap_or("OpenSCPHalfCoast");
        let iso_key = sc_properties::region_3d::fnv1_lower(&format!("{template}_IsometricMap"));
        let iso = rows
            .iter()
            .find(|row| row.id.type_id == 0x2f7d_0004 && row.id.instance == iso_key)
            .expect("generated region IsometricMap row missing");
        let iso_image = image::load_from_memory(&iso.data).unwrap();
        assert_eq!((iso_image.width(), iso_image.height()), (1280, 720));
        // The authored highway/rail must survive into the built region preview.
        let iso_rgba = iso_image.to_rgba8();
        let (mut yellow, mut white) = (0usize, 0usize);
        for pixel in iso_rgba.pixels() {
            if pixel[3] > 200 {
                if pixel[0] > 230 && pixel[1] > 190 && pixel[2] < 80 {
                    yellow += 1;
                } else if pixel[0] > 235 && pixel[1] > 235 && pixel[2] > 235 {
                    white += 1;
                }
            }
        }
        assert!(yellow > 150, "generated IsometricMap must draw the authored highway in yellow (got {yellow} px)");
        assert!(white > 40, "generated IsometricMap must draw the authored rail/local line in white (got {white} px)");
        let mut zoom_pngs = Vec::new();
        for row in rows.iter().filter(|row| row.id.type_id == 0x2f7d_0004) {
            let image = image::load_from_memory(&row.data).unwrap();
            if (image.width(), image.height()) == (350, 245) {
                zoom_pngs.push(row.id.instance);
            }
        }
        assert_eq!(zoom_pngs.len(), 2, "one generated 350x245 Zoom per city expected");
        for uid in [1026u32, 1027] {
            let key = sc_properties::region_3d::fnv1_lower(&format!("{template}_{uid}_Zoom"));
            assert!(zoom_pngs.contains(&key), "missing Zoom row for {uid} under {template}");
            let named = rows.iter().any(|row| {
                row.id.type_id == 0x2f7d_0004
                    && row.id.instance
                        == sc_properties::region_3d::fnv1_lower(&format!("OpenSCPHalfCoast_{uid}_Zoom"))
            });
            if manifest.get("map_identity").is_some() {
                assert!(!named, "old template Zoom name must be remapped for {uid}");
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    #[ignore = "requires OPENSCP_HALF_COAST_SOURCE_DIR and OPENSCP_HALF_COAST_REFERENCE; read-only installed data"]
    fn saved_project_migrates_half_coast_to_native_processor() {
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
        assert_eq!(digest(&actual), result.sha256);
        assert_ne!(actual, reference);
        let ledger = super::super::read_json(&result.path.parent().unwrap().join("build.json")).unwrap();
        assert_eq!(ledger["native8k"]["contract"], sc_map::native_8k::CONTRACT);
        assert_eq!(ledger["native8k"]["highwayConnectionControllers"], 2);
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
            let row = ledger["shared_ui"].as_array().unwrap().iter()
                .find(|r| r["tgi"].as_str().unwrap().ends_with(&format!(":{instance:08X}"))).unwrap();
            let sidecar = std::fs::read(root.join(row["path"].as_str().unwrap())).unwrap();
            assert_eq!(digest(&sidecar), row["sha256"]);
            // The native processor regenerates the map card. Everything around it is frozen.
            let surrounding = |bytes: &[u8]| {
                let text = std::str::from_utf8(bytes).unwrap();
                let marker = "OpenSCPHalfCoast:{Enabled:1,";
                assert_eq!(text.matches(marker).count(), 1);
                let start = text.find(marker).unwrap();
                let end = text.find("CapeTrinity:{Enabled:1,regionName:").unwrap();
                assert!(start < end);
                format!("{}{}", &text[..start], &text[end..])
            };
            assert_eq!(surrounding(&sidecar), surrounding(&expected));
        }
        let built = dbpf::memory::entries(&actual).unwrap();
        assert_eq!(built.len(), 740);
        assert_eq!(built.len(), result.resource_count as usize);
        assert_eq!(built.iter().filter(|e| e.id.type_id == 0x03e421ed).count(), 341);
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
        assert_eq!(changed.resource_count, result.resource_count);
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

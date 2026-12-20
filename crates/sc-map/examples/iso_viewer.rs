//! Export the real map viewer inputs for a local, offline region comparison.
#![forbid(unsafe_code)]
use sc_map::{authored_environment::Biome, interchange, transport, vanilla_artwork};
use sc_properties::{map_assets, region_3d, region_bootstrap};
use std::{collections::BTreeSet, env, fs, path::PathBuf};

/// Load the same installed region layers as MapViewer3D, without launching Tauri.
/// Keep the derived game data in the ignored experiment directory.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(env::var_os("OPENSCP_SIMCITY_DATA").ok_or("Set OPENSCP_SIMCITY_DATA")?);
    let group = env::args()
        .nth(1)
        .map(|id| u32::from_str_radix(&id, 16))
        .transpose()?
        .unwrap_or(0xc2a9_c48f);
    let name = region_3d::template_name_for_group(group).ok_or("Unknown region group")?;
    let output = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/iso")
        .join(format!("{group:08x}"));
    fs::create_dir_all(&output)?;
    let open = |name: &str| dbpf::Package::open(dir.join(name));
    let terrain = [
        "SimCity_RegionTerrain0.package",
        "SimCity_RegionTerrain1.package",
    ]
    .into_iter()
    .filter_map(|name| open(name).ok())
    // Plot metadata can be present in both packs. Select the pack containing elevation tiles.
    .find(|pkg| {
        pkg.entries()
            .iter()
            .any(|e| e.id.type_id == 0x03e4_21f0 && e.id.group == group)
    })
    .ok_or("Missing region terrain")?;
    let ep = open("SimCityDataEP1.package")?;
    let game = open("SimCity_Game.package")?;
    let app = open("SimCity_App.package")?;
    let gfx = open("SimCity_Graphics.package")?;
    let field = region_3d::region_3d(&terrain, group, Some(&ep), Some(&game), None)?;
    let cubemap = region_3d::region_terrain_cubemap(&terrain, group);
    let biome = Biome::ALL
        .into_iter()
        .find(|b| Some(b.diffuse_cubemap()) == cubemap)
        .unwrap_or(if field.desert {
            Biome::Desert
        } else {
            Biome::Temperate
        });
    let assets = vanilla_artwork::load_native_assets_from_game_dir(&dir, biome)?;
    let layers = region_bootstrap::load(&terrain, &ep, group)?;
    // The launcher looks up both overview and plot artwork by lowercase FNV-1.
    // Keep references separate from the renderer inputs and generated outputs.
    let packages = [&ep, &app, &game, &gfx, &terrain];
    let reference = |key: &str, path: PathBuf| -> Result<bool, Box<dyn std::error::Error>> {
        let instance = region_3d::fnv1_lower(key);
        for package in packages {
            if let Some(entry) = package.entries().iter().find(|e| {
                e.id.instance == instance && e.id.type_id == 0x2f7d_0004 && e.id.group == 0
            }) {
                let png = package.read(entry)?;
                let image = image::load_from_memory(&png)?;
                println!("{key} reference {}x{}", image.width(), image.height());
                fs::write(path, png)?;
                return Ok(true);
            }
        }
        Ok(false)
    };
    if !reference(&format!("{name}_IsometricMap"), output.join("vanilla.png"))? {
        return Err(format!("Missing {name} reference").into());
    }
    let refs = output.join("vanilla-cities");
    fs::create_dir_all(&refs)?;
    for city in &layers.cities {
        let site = city.site.parse::<u32>()?;
        let key = format!("{name}_{site}_Zoom");
        if !reference(&key, refs.join(format!("{key}.png")))? {
            eprintln!("No reference for {key}");
        }
    }
    let textures = [&gfx, &app, &ep];
    let ids = layers
        .sources
        .iter()
        .flat_map(|s| s.curves.iter().map(|c| c.entry_id))
        .collect::<BTreeSet<_>>();
    let mut roads = map_assets::road_assets(&game, &textures, &ids.into_iter().collect::<Vec<_>>());
    map_assets::append_road_instances(&mut roads, &game, &textures, &layers.regional_units);
    let mut legend = Vec::new();
    for source in &layers.sources {
        for curve in &source.curves {
            append_curve(&mut legend, curve, source.origin);
        }
    }
    for unit in &layers.regional_units {
        for curve in map_assets::junction_curves(&game, unit) {
            append_curve(&mut legend, &curve, [0.0; 2]);
        }
    }
    let models = region_3d::region_tree_model_ids(&terrain, group)
        .map(|ids| map_assets::forest_models_for_ids(&gfx, &ids))
        .filter(|m| !m.is_empty())
        .unwrap_or(assets.forest_models);
    fs::write(output.join("height.png"), field.height_png)?;
    fs::write(output.join("ground.png"), field.ground_png)?;
    fs::write(
        output.join("foam.png"),
        assets.water_foam.ok_or("Missing foam")?,
    )?;
    let faces = region_3d::region_terrain_detail_pngs(&terrain, group, &app);
    for name in ["grass", "dirt", "cliff", "sand"] {
        fs::write(
            output.join(format!("{name}.png")),
            faces.get(name).ok_or("Missing terrain texture")?,
        )?;
    }
    println!(
        "{} cells, {} tree species, {} legend segments",
        field.size,
        models.len(),
        legend.len()
    );
    let data = serde_json::json!({
        "size":field.size,"originWorld":field.origin_world,"metersPerPixel":field.meters_per_pixel,
        "heightDiv":field.height_div,"heightBias":field.height_bias,"waterZ":field.water_z,
        "biome":biome.as_str(),"waterParams":region_3d::region_water_params(&terrain,group),
        "forestModels":models,"staticLayers":layers,"roadAssets":roads,"legend":legend
    });
    serde_json::to_writer(fs::File::create(output.join("viewer.json"))?, &data)?;
    Ok(())
}

/// Translate city-local control points to the region frame, retaining the retail
/// road portal and static junction entries observed at the eastern highway bend.
fn append_curve(
    out: &mut Vec<serde_json::Value>,
    curve: &sc_properties::region_state::StateCurve,
    origin: [f32; 2],
) {
    let rail = transport::is_rail_entry(curve.entry_id);
    if rail
        || interchange::regional(curve.entry_id)
        || matches!(curve.entry_id, 0x5203_387d | 0x173e_62c1)
    {
        let points = curve.controls.map(|p| [p[0] + origin[0], p[1] + origin[1]]);
        out.push(serde_json::json!({"rail":rail,"points":points}));
    }
}

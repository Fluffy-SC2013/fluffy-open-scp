use super::{Schema, map_recipe::input_paths};
use sc_map::native_8k;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub(super) fn scripts_path(config: &Value) -> Result<PathBuf, String> {
    Ok(city_scripts(&input_paths(config)?["game"])?.0)
}

/// Stock installations may contain many historical revisions. Only consider
/// complete city scripts from the installation supplying the game resources.
pub(super) fn city_scripts(game: &Path) -> Result<(PathBuf, u32), String> {
    let dir = game.parent().and_then(Path::parent)
        .ok_or("mapEditor.missingCityScripts")?.join("SimCityUserData/EcoGame");
    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|_| "mapEditor.missingCityScripts")?.flatten() {
        let path = entry.path();
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("package"))
            || !entry.file_type().is_ok_and(|ty| ty.is_file()) {
            continue;
        }
        let Ok(package) = dbpf::Package::open(&path) else { continue };
        if let Ok(version) = sc_map::native_scripts::city_revision(
            &package, sc_map::half_coast::CITY_SCRIPT,
        ) {
            candidates.push((version, path));
        }
    }
    candidates.sort();
    let (version, path) = candidates.pop().ok_or("mapEditor.missingCityScripts")?;
    for (_, other) in candidates.iter().rev().take_while(|(v, _)| *v == version) {
        if super::file_digest(other)? != super::file_digest(&path)? {
            return Err("mapEditor.ambiguousCityScripts".into());
        }
    }
    Ok((path, version))
}

// The previous generator exposed unimplemented topology and brush settings.
// Never discard user-authored data while adapting its saved graph.
pub(super) fn validate_import(node: &Schema) -> Result<(), String> {
    if node.kind == "map-source" {
        return Ok(());
    }
    if !matches!(
        node.config["action"].as_str(),
        Some("configure" | "preserve")
    ) {
        return Err(format!("Invalid saved map action for {}", node.kind));
    }
    for key in ["enabled_city_ids", "enabled_great_work_ids", "brush_asset"] {
        if node.config[key].as_str().is_some_and(|s| !s.is_empty()) {
            return Err(format!("Unsupported saved topology or brush: {key}"));
        }
    }
    Ok(())
}

pub(super) fn recipe(node: &Schema, schemas: &[Schema]) -> Schema {
    if node.kind == "map-recipe" {
        return node.clone();
    }
    let mut recipe = node.clone();
    recipe.kind = "map-recipe".into();
    recipe.config = super::map_recipe::default_config();
    recipe.config["seed"] = node.config["seed"].clone();
    if let Some(meta) = schemas.iter().find(|s| s.kind == "map-metadata") {
        for (language, suffix) in [("zh-CN", "zh_cn"), ("en-US", "en_us")] {
            for (index, field) in ["region_name", "region_description"].iter().enumerate() {
                let key = format!("{field}_{suffix}");
                if let Some(value) = meta.config[&key].as_str().filter(|s| !s.trim().is_empty()) {
                    recipe.config["labels"][language][index] = value.into();
                }
            }
        }
        for (old, role) in [
            ("selection_image", "browseSellSheet"),
            ("loading_image", "loadingBackdrop"),
            ("thumbnail_image", "thumb"),
        ] {
            if let Some(path) = meta.config[old].as_str().filter(|s| !s.is_empty()) {
                recipe.config["images"][role] = path.into();
            }
        }
    }
    recipe
}

/// Import the old fBm/grayscale inputs onto the editor grid. All downstream
/// terrain, transport, initialization, identity and publication steps are shared.
pub(super) fn import_height(root: &Path, c: &Value, side: usize) -> Result<Vec<u16>, String> {
    let gray = if c["input_mode"] == "grayscale" {
        let path = super::safe_path(
            root,
            c["grayscale_asset"]
                .as_str()
                .ok_or("Missing grayscale image")?,
        )?;
        let image = image::open(path).map_err(|e| e.to_string())?.into_luma16();
        Some(
            image::imageops::resize(
                &image,
                side as u32,
                side as u32,
                image::imageops::FilterType::Triangle,
            )
            .into_raw(),
        )
    } else {
        None
    };
    let number = |name: &str| c[name].as_f64().ok_or_else(|| format!("Missing {name}"));
    let (base, amplitude, wavelength) = (
        number("base_meters")?,
        number("amplitude_meters")?,
        number("wavelength_meters")?,
    );
    let (seed, octaves) = (number("seed")? as u32, number("octaves")? as u32);
    let (lacunarity, persistence) = (number("lacunarity")?, number("persistence")?);
    Ok((0..side * side)
        .map(|i| {
            let value = match &gray {
                Some(pixels) => f64::from(pixels[i]) / 65535. * 2. - 1.,
                None => super::fbm(
                    (i % side) as f64 * 8. / wavelength,
                    (i / side) as f64 * 8. / wavelength,
                    seed,
                    octaves,
                    lacunarity,
                    persistence,
                ),
            };
            ((base + amplitude * value + 1024.) * 32.)
                .round()
                .clamp(0., 65535.) as u16
        })
        .collect())
}

pub(super) fn finalize(
    root: &Path,
    schema: &Schema,
    manifest: &Value,
    built: &mut sc_map::half_coast::Build,
) -> Result<native_8k::Receipt, String> {
    let path = super::safe_path(
        root,
        &format!(".build/{}/native-8k.dbpf", super::digest(&built.map)),
    )?;
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    if !path.exists() {
        crate::atomic_fs::write_atomic(&path, &built.map, false).map_err(|e| e.to_string())?;
    }
    if std::fs::read(&path).map_err(|e| e.to_string())? != built.map {
        return Err("8K intermediate hash mismatch".into());
    }
    let open = |p: &Path| dbpf::Package::open(p).map_err(|e| e.to_string());
    let source = open(&path)?;
    let cities = sc_map::runtime_contract::inspect(&source)?;
    native_8k::descriptor(&cities)?.ok_or("Missing compiled 8K city")?;
    let fallback = format!("OpenSCPMap{:08X}", cities[0].environment);
    let namespace = manifest["map_identity"]["template"]
        .as_str()
        .unwrap_or(&fallback);
    let paths = input_paths(&schema.config)?;
    let scripts = open(&scripts_path(&schema.config)?)?;
    let mut output = native_8k::process(
        &source,
        &scripts,
        &open(&paths["game"])?,
        &open(&paths["app"])?,
        native_8k::RUNTIME,
        namespace,
    )?;
    if manifest.get("map_editor").is_some()
        && super::map_editor::load(root, manifest, schema.config["seed"].as_u64().unwrap_or(523) as u32)?.auto_clear_abandoned_rci
    {
        native_8k::rci_cleanup::enable(&mut output, &scripts)?;
    }
    let ratings = native_8k::ratings::ratings(&source)?;
    let template = manifest["map_identity"]["template"].as_str().unwrap_or("OpenSCPHalfCoast");
    for row in &mut built.ui {
        let text = std::str::from_utf8(&row.data).map_err(|e| e.to_string())?;
        let card = sc_map::identity::template_card(text, template)?;
        let rated = native_8k::ratings::rated_card(&card, ratings)?;
        row.data = text.replacen(&card, &rated, 1).into_bytes();
    }
    built.map = output.map;
    Ok(output.receipt)
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "requires installed map data and an isolated output directory"]
    fn saved_generator_uses_native_processor() {
        for legacy in [true, false] {
            build_generator(legacy);
        }
    }

    fn build_generator(legacy: bool) {
        let root = crate::test_scratch::scratch_base()
            .join(format!("generated-native-{legacy}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let state = if legacy {
            super::super::initialize_workflow(
                &root,
                "Map",
                "OpenSCP",
                "Generation",
                "map",
                "generated",
                None,
            )
            .unwrap()
        } else {
            let project =
                super::super::initialize(&root, "Map", "OpenSCP", "Generation", "map", "generated")
                    .unwrap();
            assert!(project.manifest["map_editor"]["schema"].is_string());
            assert!(project.schemas.iter().all(|s| s.kind != "map-source"));
            project
        };
        assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);
        let ticket = super::super::map_project::project_schema(&root)
            .unwrap()
            .unwrap();
        let (tx, _) = std::sync::mpsc::channel();
        let built = super::super::map_project::build_saved(&root, &ticket, tx).unwrap();
        let ledger =
            super::super::read_json(&built.path.parent().unwrap().join("build.json")).unwrap();
        assert_eq!(ledger["native8k"]["contract"], sc_map::native_8k::CONTRACT);
        assert_eq!(ledger["native8k"]["highwayConnectionControllers"], 2);
        assert_eq!(ledger["native8k"]["mapSha256"], built.sha256);
    }
}

#[cfg(test)]
mod portable_tests {
    use super::*;

    #[test]
    #[ignore = "requires OPENSCP_HALF_COAST_SOURCE_DIR"]
    fn portable_city_scripts_follow_content_in_relocated_installations() {
        let source = PathBuf::from(std::env::var_os("OPENSCP_HALF_COAST_SOURCE_DIR").unwrap());
        let (original, version) = city_scripts(&source.join("SimCity_Game.package")).unwrap();
        let root = crate::test_scratch::scratch_base()
            .join(format!("Community 游戏 {}-{}", std::process::id(), crate::asset_build_m1::events::now_ms()));
        let dir = root.join("SimCityUserData/EcoGame");
        let game = root.join("SimCityData/SimCity_Game.package");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("SimCity-Scripts_999999999.package"), b"invalid").unwrap();
        assert_eq!(city_scripts(&game).unwrap_err(), "mapEditor.missingCityScripts");
        let renamed = dir.join("地图 offline rules.PACKAGE");
        std::fs::copy(&original, &renamed).unwrap();
        assert_eq!(city_scripts(&game).unwrap(), (renamed, version));
    }
}

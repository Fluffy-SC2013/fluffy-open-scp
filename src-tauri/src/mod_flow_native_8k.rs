use super::{Schema, map_recipe::input_paths};
use sc_map::native_8k;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub(super) fn scripts_path(config: &Value) -> Result<PathBuf, String> {
    let paths = input_paths(config)?;
    let relative = "SimCityUserData/EcoGame/SimCity-Scripts_287520926.package";
    let data = paths["game"]
        .parent()
        .ok_or("Missing game source directory")?;
    [Some(data.to_path_buf()), super::map_sources::installation()]
        .into_iter()
        .flatten()
        .filter_map(|dir| Some(dir.parent()?.join(relative)))
        .find(|file| file.is_file())
        .ok_or_else(|| format!("Missing native 8K source {relative}"))
}

pub(super) fn enabled(root: &Path, manifest: &Value) -> Result<bool, String> {
    let Some(name) = manifest["map_editor"]["schema"].as_str() else {
        return Ok(false);
    };
    let draft = super::read_json(&super::safe_path(root, name)?)?;
    Ok(draft["cities"].as_array().is_some_and(|cities| {
        cities.iter().any(|c| {
            ["width", "height"]
                .iter()
                .all(|key| c[*key].as_f64().or_else(|| c["size"].as_f64()) == Some(8192.0))
        })
    }))
}

pub(super) fn finalize(
    root: &Path,
    schema: &Schema,
    manifest: &Value,
    built: &mut sc_map::half_coast::Build,
) -> Result<Option<native_8k::Receipt>, String> {
    if !enabled(root, manifest)? {
        return Ok(None);
    }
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
    let output = native_8k::process(
        &source,
        &open(&scripts_path(&schema.config)?)?,
        &open(&paths["game"])?,
        &open(&paths["app"])?,
        native_8k::RUNTIME,
        namespace,
    )?;
    built.map = output.map;
    Ok(Some(output.receipt))
}

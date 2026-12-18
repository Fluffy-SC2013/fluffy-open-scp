//! Only grouped annex hosts need an extra popup. Preserve every other shared UI resource.
use crate::asset_build_m1::panel::{self, runtime_bundle};
use dbpf::{OverlayEntry, Package};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn needed(files: &[Value]) -> Result<bool, String> {
    let button = sc_properties::Value::UInt32(panel::hash("OpenSCPPanel_editAnnex"));
    for file in files {
        let package = Package::open(file["source"].as_str().ok_or("ANNEX missing package")?)
            .map_err(|e| e.to_string())?;
        for entry in package
            .entries()
            .iter()
            .filter(|e| e.id.type_id == 0x00B1B104 && e.id.group == 0x40E1C000)
        {
            let bytes = package.read(entry).map_err(|e| e.to_string())?;
            let lot = sc_properties::PropertyFile::parse(&bytes).map_err(|e| e.to_string())?;
            if lot
                .get(0x0CD4_E49C)
                .and_then(|p| p.array())
                .is_some_and(|a| a.contains(&button))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub(super) fn prepare(
    files: &[Value],
    game: &Path,
    staging: &Path,
    ui: &mut Value,
) -> Result<(), String> {
    if !needed(files)? {
        return Ok(());
    }
    let name = panel::SHARED_RUNTIME_NAME;
    let target = game.join(name);
    let index = ui
        .as_array()
        .and_then(|rows| rows.iter().position(|r| r["name"] == name));
    let source = match index {
        Some(i) => Path::new(
            ui[i]["candidate"]
                .as_str()
                .ok_or("ANNEX missing UI candidate")?,
        ),
        None => &target,
    };
    let id = panel::PANEL_GAME_JS;
    let mut entries = Vec::new();
    let script = if source.is_file() {
        let package = Package::open(source).map_err(|e| e.to_string())?;
        for e in package.entries().iter().filter(|e| e.id != id) {
            entries.push(OverlayEntry::new(
                e.id,
                package.read(e).map_err(|e| e.to_string())?,
            ));
        }
        let raw = package
            .read(package.entry(id).ok_or("ANNEX missing Game.js")?)
            .map_err(|e| e.to_string())?;
        openscp_sdk::distribution::install::panel::runtime_bundle::normalize_native_prefix_edit(
            &raw,
        )?
    } else if index.is_none() {
        runtime_bundle::compose(&runtime_bundle::read_package(
            &game.join("SimCity_Game.package"),
        )?)?
    } else {
        return Err("ANNEX missing planned UI package".into());
    };
    let extended = runtime_bundle::with_annex_editor(&script)?;
    entries.push(OverlayEntry::new(id, extended.clone()));
    let bytes = dbpf::write_uncompressed_overlay(&entries).map_err(|e| e.to_string())?;
    let candidate = staging.join(name);
    fs::write(&candidate, &bytes).map_err(|e| e.to_string())?;
    if runtime_bundle::read_package(&candidate)? != extended {
        return Err("ANNEX runtime readback mismatch".into());
    }
    let previous = if target.is_file() {
        Some(crate::mod_flow::digest(
            &fs::read(target).map_err(|e| e.to_string())?,
        ))
    } else {
        None
    };
    let row = json!({"name":name,"candidate":candidate,"sha256":crate::mod_flow::digest(&bytes),"previousSha256":previous});
    if ui.is_null() {
        *ui = json!([]);
    }
    if let Some(i) = index {
        ui[i] = row;
    } else {
        ui.as_array_mut().ok_or("ANNEX invalid UI plan")?.push(row);
    }
    Ok(())
}

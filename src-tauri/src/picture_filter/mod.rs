//! Original CLUT resources, authored filter collections and settings-menu registration.
mod compile;
mod configuration;
mod locale_source;
mod lut;
#[cfg(not(tauri_host))]
#[path = "../../../crates/openscp-app/src/filters.rs"]
pub mod native;
mod model;
mod project;
mod source;
#[cfg(test)]
pub(crate) mod tests;
use crate::mod_flow::{digest, safe_path};
pub use configuration::{configure, discover};
use dbpf::{OverlayEntry, Package, ResourceId, write_uncompressed_overlay};
use model::*;
pub use project::{
    SCHEMA_PATH, build, import, import_preview, is_schema, project_schema, read, save,
};
use sc_properties::{Kind, PropType, Property, PropertyEncoding, PropertyFile, Value};
use serde_json::{Value as Json, json};
use std::{collections::BTreeSet, fs, path::Path};
const OPTION: u32 = 0x0EFE44D8;
const ENABLE: u32 = 0x0160B2B1;
const CLUT: u32 = 0x0C106D02;
const COLOR_BLIND: u32 = 0x8368C7E8;
const IDS: u32 = 0x05DAAFFF;
const STARTS: u32 = 0x05DAB000;
const ENDS: u32 = 0x05DAB001;
const ORIGINAL_COUNT: usize = 21;
const MASTER: ResourceId = ResourceId {
    type_id: 0x00B1B104,
    group: 0x40470000,
    instance: 0,
};
const MENU: ResourceId = ResourceId {
    type_id: 0x67771F5C,
    group: 0x40464200,
    instance: 0x696447EA,
};
const GAME_MENU: ResourceId = ResourceId {
    type_id: 0x67771F5C,
    group: 0x40464200,
    instance: 0x7CCC548C,
};
fn profile(slot: usize) -> ResourceId {
    ResourceId {
        type_id: 0x00B1B104,
        group: 0x40470100 | slot as u32,
        instance: OPTION,
    }
}
fn texture(instance: u32) -> ResourceId {
    ResourceId {
        type_id: 0x2F4E681B,
        group: 0,
        instance,
    }
}
fn resource(package: &Package, id: ResourceId) -> Result<Vec<u8>, String> {
    package
        .read(
            package
                .entry(id)
                .ok_or_else(|| format!("filter_source_missing:{id}"))?,
        )
        .map_err(|e| e.to_string())
}
fn bag(package: &Package, id: ResourceId) -> Result<PropertyFile, String> {
    PropertyFile::parse(&resource(package, id)?).map_err(|e| e.to_string())
}
fn uints(file: &PropertyFile, id: u32) -> Result<Vec<u32>, String> {
    let p = file
        .values
        .iter()
        .find(|p| p.hash == id)
        .ok_or("filter_source_invalid")?;
    if let Kind::Array(values) = &p.kind {
        values
            .iter()
            .map(|v| {
                if let Value::UInt32(n) = v {
                    Ok(*n)
                } else {
                    Err("filter_source_invalid".into())
                }
            })
            .collect()
    } else {
        Err("filter_source_invalid".into())
    }
}
fn prop(hash: u32, kind: Kind, prop_type: PropType) -> Property {
    Property {
        hash,
        kind,
        prop_type,
        encoding: PropertyEncoding {
            flags: 0x8000,
            array_item_size: None,
        },
    }
}
fn set(file: &mut PropertyFile, property: Property) {
    if let Some(old) = file.values.iter_mut().find(|p| p.hash == property.hash) {
        *old = property
    } else {
        file.values.push(property)
    }
    file.claimed_count = file.values.len() as u32;
}
fn hash_id(value: &str) -> u32 {
    let hash = digest(value.as_bytes());
    u32::from_str_radix(&hash[..8], 16).unwrap() | 0x80000000
}

pub(crate) fn publication(root: &Path) -> Result<Json, String> {
    let raw = fs::read(safe_path(root, SCHEMA_PATH)?).map_err(|e| e.to_string())?;
    let document: Document = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    model::validate(&document)?;
    let source = source::open(root, &document.source)?;
    Ok(
        json!({"version":1,"collection":document.id,"sourceMenuSha256":digest(&resource(&source,MENU)?),"sourceGameMenuSha256":digest(&resource(&source,GAME_MENU)?)}),
    )
}
/// Reject a different panel provider instead of silently discarding its hooks.
pub(crate) fn verify_game_menu(directory: &Path, contract: &Json) -> Result<(), String> {
    for name in ["openscp-panel-runtime-v1.package", "SimCity_Game.package"] {
        let path = directory.join(name);
        if path.is_file() {
            let package = Package::open(&path).map_err(|e| e.to_string())?;
            if contract["sourceGameMenuSha256"].as_str()
                != Some(digest(&resource(&package, GAME_MENU)?).as_str())
            {
                return Err("filter_source_changed".into());
            }
            break;
        }
    }
    Ok(())
}
/// A specific imported menu may remain loaded only when all unrelated script bytes survive.
pub(crate) fn compatible_menu(
    incoming: &Path,
    existing: &Path,
    id: ResourceId,
    contract: &Json,
) -> bool {
    if id != MENU || contract["version"] != 1 {
        return false;
    }
    let result = (|| -> Result<bool, String> {
        let old = Package::open(existing).map_err(|e| e.to_string())?;
        let bytes = resource(&old, MENU)?;
        if contract["sourceMenuSha256"].as_str() != Some(digest(&bytes).as_str()) {
            return Ok(false);
        }
        let old = std::str::from_utf8(&bytes).map_err(|_| "filter_menu_invalid")?;
        let (span, _) = source::menu_keys(old)?;
        let package = Package::open(incoming).map_err(|e| e.to_string())?;
        let changed = resource(&package, MENU)?;
        let changed = std::str::from_utf8(&changed).map_err(|_| "filter_menu_invalid")?;
        Ok(changed.starts_with(&old[..span.start])
            && changed.ends_with(&old[span.end..])
            && changed.contains(compile::MARKER))
    })();
    result.unwrap_or(false)
}

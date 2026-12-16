//! Installation copy of the frozen shared panel compiler; no editor dependencies.
pub mod runtime_bundle;
mod runtime_registry;
mod spec;
use crate::*;
use dbpf::{OverlayEntry, Package};
pub use spec::components;
mod sources {
    pub use crate::digest;
    pub const GAME_JS: dbpf::ResourceId = dbpf::ResourceId {
        type_id: 0x67771f5c,
        group: 0x40464200,
        instance: 0x7ccc548c,
    };
}
mod manifest {
    pub const RUNTIME_VERSION: &str = "openscp.panel-runtime/1";
}
mod tower_operations {
    pub const RUNTIME: &str = include_str!("../../resources/panel/tower-operations.js");
}
mod container_contract {
    pub const RUNTIME: &str = include_str!("../../resources/panel/container-tourists.js");
}
mod container_shoppers {
    pub const RUNTIME: &str = include_str!("../../resources/panel/container-shoppers.js");
}
mod component_queries {
    pub const RUNTIME: &str = include_str!("../../resources/panel/component-queries.js");
}
const RUNTIME: &str = include_str!("../../resources/panel/runtime.js");
const MESSAGES: &str = include_str!("../../resources/panel/panel-messages.json");
pub fn hash(name: &str) -> u32 {
    name.bytes().fold(2_166_136_261, |h, b| {
        h.wrapping_mul(16_777_619) ^ u32::from(b.to_ascii_lowercase())
    })
}
pub const EXTENSION: &str = "org.openscp.panel-runtime";
fn validate_stock_bindings(stock:&[u8])->Result<(),String>{
    let stock=std::str::from_utf8(stock).map_err(error)?;
    if stock.contains("OpenSCPPanelRuntimeVersion"){return Err("PANEL_RUNTIME_SOURCE_ALREADY_PATCHED".into());}
    for component in components().into_iter().filter(|item|!item.tower_operations){
        if !stock.contains(&format!("simcity.RolloverItems.{}",component.native)){return Err(format!("PANEL_NATIVE_BINDING:{}",component.native));}
    }
    Ok(())
}
pub const PROVIDER: &str = "openscp-panel-runtime-v1.package";

pub(crate) fn bindings(files: &[Value]) -> Result<std::collections::BTreeSet<u32>, String> {
    let mut bindings = std::collections::BTreeSet::new();
    for file in files {
        let package = Package::open(file["source"].as_str().ok_or("Missing native source")?)
            .map_err(error)?;
        for entry in package
            .entries()
            .iter()
            .filter(|e| e.id.type_id == 0x00b1b104 && e.id.group == 0x40e1c000)
        {
            let bytes = package.read(entry).map_err(error)?;
            let Ok(asset) = sc_properties::PropertyFile::parse(&bytes) else {
                continue;
            };
            if asset.get(0x0d7eadac).and_then(|p| p.scalar())
                == Some(&sc_properties::Value::UInt32(hash(
                    "OpenSCPPanel_headerNone",
                )))
            {
                bindings.insert(hash("OpenSCPPanel_headerNone"));
                for field in [0x0cabb2fc, 0x0cafbdc3] {
                    for value in asset.get(field).and_then(|p| p.array()).unwrap_or_default() {
                        let sc_properties::Value::UInt32(value) = value else {
                            return Err("Invalid authored panel binding".into());
                        };
                        bindings.insert(*value);
                    }
                }
            }
        }
    }
    Ok(bindings)
}

pub(crate) fn satisfies(path: &Path, required: &std::collections::BTreeSet<u32>) -> Result<(), String> {
    let bytes = runtime_bundle::read_package(path)?;
    let script = runtime_bundle::normalize_native_prefix_edit(&bytes)?;
    let base = runtime_bundle::base(&script)?;
    runtime_bundle::verify_bindings(&base, &script, required)
}

pub fn prepare(
    files: &[Value],
    directory: &Path,
    staging: &Path,
    ui: &mut Value,
) -> Result<(), String> {
    let bindings = bindings(files)?;
    if bindings.is_empty() {
        return Ok(());
    }
    let name = PROVIDER;
    let target = directory.join(name);
    let existing_plan = ui
        .as_array()
        .and_then(|rows| rows.iter().position(|r| r["name"] == name));
    let source = existing_plan
        .and_then(|i| ui[i]["candidate"].as_str().map(PathBuf::from))
        .unwrap_or_else(|| {
            if target.is_file() {
                target.clone()
            } else {
                directory.join("SimCity_Game.package")
            }
        });
    let package = Package::open(&source).map_err(error)?;
    let id = sources::GAME_JS;
    let raw_script = package
        .read(package.entry(id).ok_or("PANEL_RUNTIME_SOURCE")?)
        .map_err(error)?;
    let script = runtime_bundle::normalize_native_prefix_edit(&raw_script)?;
    let base = runtime_bundle::base(&script)?;
    let runtime = if runtime_bundle::inspect(&script).is_ok() {
        runtime_bundle::verify_bindings(&base, &script, &bindings)?;
        script.clone()
    } else {
        if script
            .windows(b"OpenSCPPanelRuntimeVersion".len())
            .any(|w| w == b"OpenSCPPanelRuntimeVersion")
        {
            return Err("PANEL_RUNTIME_CONFLICT".into());
        }
        validate_stock_bindings(&base)?;
        let script = runtime_bundle::compose(&base)?;
        runtime_bundle::verify_bindings(&base, &script, &bindings)?;
        script
    };
    if raw_script == runtime && existing_plan.is_none() {
        return Ok(());
    }
    let rows = if target.exists() || existing_plan.is_some() {
        package
            .entries()
            .iter()
            .map(|e| {
                Ok(OverlayEntry::new(
                    e.id,
                    if e.id == id {
                        runtime.clone()
                    } else {
                        package.read(e).map_err(error)?
                    },
                ))
            })
            .collect::<Result<Vec<_>, String>>()?
    } else {
        vec![OverlayEntry::new(id, runtime)]
    };
    let bytes = dbpf::write_uncompressed_overlay(&rows).map_err(error)?;
    let candidate = staging.join(name);
    fs::write(&candidate, &bytes).map_err(error)?;
    let row = json!({"name":name,"directory":directory,"candidate":candidate,"sha256":digest(&bytes),"previousSha256":if target.is_file(){Some(digest(&fs::read(target).map_err(error)?))}else{None}});
    if ui.is_null() {
        *ui = json!([]);
    }
    if let Some(i) = existing_plan {
        ui[i] = row;
    } else {
        ui.as_array_mut().ok_or("Invalid UI plan")?.push(row);
    }
    Ok(())
}

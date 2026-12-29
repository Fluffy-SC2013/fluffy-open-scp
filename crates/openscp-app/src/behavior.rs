//! Existing asset.lot.json scenes only. Use the same project root, relative
//! path rules and workbench compiler as the builder. Never adapt a schema,
//! copy a reference package or launch Actions from an editor preflight.
use super::{Application, Value, fs, in_project, json, safe_path};
use crate::asset_build_m1::workbench_logic;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const NAME: &str = "asset.lot.json";
const LIMIT: usize = 512 * 1024 * 1024;
#[derive(Clone)]
pub struct BehaviorSource {
    pub path: PathBuf,
    pub revision: Arc<Vec<u8>>,
    pub authored: Value,
}
pub struct BehaviorReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}
fn read(root: &Path) -> Result<(PathBuf, Vec<u8>), String> {
    let path = safe_path(root, NAME)?;
    if !path.is_file() {
        return Err("behavior.missing".into());
    }
    let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
    if meta.len() > LIMIT as u64 {
        return Err("behavior.large".into());
    }
    let bytes = fs::read(&path).map_err(|e| e.to_string())?;
    Ok((path.canonicalize().map_err(|e| e.to_string())?, bytes))
}
fn parse(bytes: &[u8]) -> Result<Value, String> {
    let scene: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let w = &scene["editor"]["workbench"];
    if !scene.is_object()
        || [
            &scene["editor"],
            w,
            &w["logic"],
            &w["logic"]["params"],
            &w["megaTower"],
        ]
        .into_iter()
        .any(|v| !v.is_null() && !v.is_object())
        || [
            &w["logic"]["nodes"],
            &w["logic"]["edges"],
            &w["megaTower"]["floors"],
        ]
        .into_iter()
        .any(|v| !v.is_null() && !v.is_array())
    {
        return Err("behavior.invalid".into());
    }
    Ok(scene)
}
const KEYS: [&str; 2] = ["logic", "megaTower"];
fn authored(scene: &Value) -> Value {
    let mut data = json!({});
    for k in KEYS {
        if let Some(entry) = scene["editor"]["workbench"].get(k) {
            data[k] = entry.clone()
        }
    }
    data
}
/// Also used to bring a clean scene viewport to the same revision without
/// reloading models, resetting the camera or replacing unrelated JSON.
pub fn merge_behavior(scene: &mut Value, before: &Value, after: &Value) -> Result<(), String> {
    if !scene.is_object()
        || !after.is_object()
        || authored(scene) != *before
        || [&scene["editor"], &scene["editor"]["workbench"]]
            .iter()
            .any(|v| !v.is_null() && !v.is_object())
    {
        return Err("flow.stale".into());
    }
    for k in KEYS {
        if let Some(entry) = after.get(k) {
            scene["editor"]["workbench"][k] = entry.clone()
        } else if let Some(w) = scene["editor"]["workbench"].as_object_mut() {
            w.remove(k);
        }
    }
    Ok(())
}
fn inspect(root: &Path, scene: &Value) -> BehaviorReport {
    match workbench_logic::compile(scene, &|relative| {
        safe_path(root, relative).is_ok_and(|p| p.is_file())
    }) {
        Ok(c) => BehaviorReport {
            warnings: c.warnings,
            errors: vec![],
        },
        Err(errors) => BehaviorReport {
            warnings: vec![],
            errors,
        },
    }
}
pub fn load_behavior(
    a: &Application,
    project: &str,
) -> Result<(BehaviorSource, BehaviorReport), String> {
    in_project(a, project, |root| {
        let (path, bytes) = read(root)?;
        let scene = parse(&bytes)?;
        Ok((
            BehaviorSource {
                path,
                revision: Arc::new(bytes),
                authored: authored(&scene),
            },
            inspect(root, &scene),
        ))
    })
}
pub fn check_behavior(
    a: &Application,
    project: &str,
    base: &BehaviorSource,
    changes: Value,
    save: bool,
) -> Result<(BehaviorSource, BehaviorReport), String> {
    in_project(a, project, |root| {
        let mut scene = parse(&base.revision)?;
        merge_behavior(&mut scene, &base.authored, &changes)?;
        let report = inspect(root, &scene);
        let next = if save && changes != base.authored {
            let bytes = serde_json::to_vec_pretty(&scene).map_err(|e| e.to_string())?;
            if bytes.len() > LIMIT {
                return Err("behavior.large".into());
            }
            parse(&bytes)?;
            Some(bytes)
        } else {
            None
        };
        let (path, current) = read(root)?;
        if base.path != path || current != *base.revision {
            return Err("flow.stale".into());
        }
        drop(current);
        let Some(next) = next else {
            return Ok((base.clone(), report));
        };
        crate::atomic_fs::write_atomic(&path, &next, true).map_err(|e| e.to_string())?;
        let (file, stored) = read(root)?;
        if file != path || stored != next {
            return Err("flow.contentMismatch".into());
        }
        Ok((
            BehaviorSource {
                path,
                revision: Arc::new(stored),
                authored: changes,
            },
            report,
        ))
    })
}

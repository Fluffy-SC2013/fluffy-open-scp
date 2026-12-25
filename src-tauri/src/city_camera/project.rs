//! Saved camera projects reuse the established city camera overlay encoder unchanged.
use super::*;
use crate::{
    asset_build_m1::{M1BuildResult, events},
    mod_flow::{digest, safe_path},
};
use serde_json::{Value as Json, json};
use std::{fs, sync::mpsc::Sender};
pub const SCHEMA_PATH: &str = "schemas/camera/camera.json";
const FORMAT: &str = "openscp.city-camera";
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Schema {
    #[serde(rename = "$schema")]
    format: String,
    version: u32,
    source: String,
    revision: String,
    edits: Vec<CameraEdit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    motion_strength: Option<f32>,
}
fn error(error: impl ToString) -> String {
    error.to_string()
}
fn camera_error(error: CommandError) -> String {
    format!("{}: {}", error.code, error.message)
}
fn project(root: &Path) -> Result<Json, String> {
    if root
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("SimCityData"))
    {
        return Err("camera_project_game_folder".into());
    }
    let manifest: Json =
        serde_json::from_slice(&fs::read(safe_path(root, "package.json")?).map_err(error)?)
            .map_err(error)?;
    if manifest["mod_type"] != "camera" {
        return Err("camera_project_type_invalid".into());
    }
    Ok(manifest)
}
fn parse(raw: &str) -> Result<Schema, String> {
    let schema: Schema = serde_json::from_str(raw).map_err(error)?;
    if schema.format != FORMAT || schema.version != 1 {
        return Err("camera_project_schema_invalid".into());
    }
    Ok(schema)
}
fn request(root: &Path, schema: &Schema) -> Result<CameraExport, String> {
    Ok(CameraExport {
        source_path: safe_path(root, &schema.source)?.to_string_lossy().into(),
        output_directory: String::new(),
        revision: schema.revision.clone(),
        edits: serde_json::from_value(serde_json::to_value(&schema.edits).map_err(error)?)
            .map_err(error)?,
        motion_strength: schema.motion_strength,
    })
}
fn source(path: &Path) -> Result<CameraSource, String> {
    let package = Package::open(path).map_err(error)?;
    let resources = read_source(&package).map_err(camera_error)?;
    let motion = motion::read(&package).map_err(camera_error)?;
    Ok(CameraSource {
        revision: revision(&resources, motion.as_ref()),
        profiles: profiles(&resources).map_err(camera_error)?,
        motion_strength: motion.map_or(motion::DEFAULT_STRENGTH, |option| option.strength),
    })
}
pub fn read(root: &Path) -> Result<Json, String> {
    project(root)?;
    let path = safe_path(root, SCHEMA_PATH)?;
    if !path.exists() {
        return Ok(json!({"documentRevision":null,"source":null,"edits":[]}));
    }
    let raw = fs::read_to_string(path).map_err(error)?;
    let schema = parse(&raw)?;
    let req = request(root, &schema)?;
    build_overlay(&req).map_err(camera_error)?;
    Ok(
        json!({"documentRevision":digest(raw.as_bytes()),"sourcePath":req.source_path,"source":source(Path::new(&req.source_path))?,"edits":schema.edits,"motionStrength":schema.motion_strength}),
    )
}
pub fn save(root: &Path, payload: &Json) -> Result<Json, String> {
    project(root)?;
    let path = safe_path(root, SCHEMA_PATH)?;
    let observed = match fs::read(&path) {
        Ok(bytes) => Some(digest(&bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(error(e)),
    };
    if observed.as_deref() != payload["documentRevision"].as_str() {
        return Err("camera_project_changed".into());
    }
    let mut req:CameraExport=serde_json::from_value(json!({"sourcePath":payload["sourcePath"],"outputDirectory":"","revision":payload["revision"],"edits":payload["edits"],"motionStrength":payload["motionStrength"]})).map_err(error)?;
    build_overlay(&req).map_err(camera_error)?;
    let package = Package::open(&req.source_path).map_err(error)?;
    let mut entries = read_source(&package)
        .map_err(camera_error)?
        .into_iter()
        .map(|resource| OverlayEntry::new(resource.id, resource.bytes))
        .collect::<Vec<_>>();
    entries.extend(motion::source_entry(&package).map_err(camera_error)?);
    let bytes = write_uncompressed_overlay(&entries).map_err(error)?;
    let relative = format!("assets/camera/{}.package", digest(&bytes));
    let snapshot = safe_path(root, &relative)?;
    fs::create_dir_all(snapshot.parent().unwrap()).map_err(error)?;
    if snapshot.exists() {
        if fs::read(&snapshot).map_err(error)? != bytes {
            return Err("camera_project_snapshot_changed".into());
        }
    } else {
        crate::atomic_fs::write_atomic(&snapshot, &bytes, false).map_err(error)?;
    }
    req.source_path = snapshot.to_string_lossy().into();
    build_overlay(&req).map_err(camera_error)?;
    let schema = Schema {
        format: FORMAT.into(),
        version: 1,
        source: relative,
        revision: req.revision,
        edits: req.edits,
        motion_strength: req.motion_strength,
    };
    let raw = serde_json::to_vec_pretty(&schema).map_err(error)?;
    fs::create_dir_all(path.parent().unwrap()).map_err(error)?;
    crate::atomic_fs::write_atomic(&path, &raw, observed.is_some()).map_err(error)?;
    read(root)
}
pub fn is_schema(raw: &str) -> bool {
    serde_json::from_str::<Json>(raw)
        .ok()
        .is_some_and(|value| value["$schema"] == FORMAT)
}
pub fn project_schema(root: &Path) -> Result<Option<String>, String> {
    let path = safe_path(root, "package.json")?;
    let Ok(bytes) = fs::read(path) else {
        return Ok(None);
    };
    let manifest: Json = serde_json::from_slice(&bytes).map_err(error)?;
    if manifest["mod_type"] != "camera" {
        return Ok(None);
    }
    project(root)?;
    let raw = fs::read_to_string(safe_path(root, SCHEMA_PATH)?)
        .map_err(|_| "camera_project_save_required".to_owned())?;
    let schema = parse(&raw)?;
    build_overlay(&request(root, &schema)?).map_err(camera_error)?;
    Ok(Some(raw))
}
pub fn build(
    root: &Path,
    raw: &str,
    tx: Sender<events::StageEvent>,
) -> Result<M1BuildResult, String> {
    let started = events::now_ms();
    let mut log = Vec::new();
    let stage = "camera::package";
    let mut emit = |event: events::StageEvent| {
        let _ = tx.send(event.clone());
        log.push(event);
    };
    emit(events::started(stage, json!({"schema":SCHEMA_PATH})));
    let outcome: Result<(std::path::PathBuf, String, String, usize), String> = (|| {
        project(root)?;
        let schema = parse(raw)?;
        let bytes = build_overlay(&request(root, &schema)?).map_err(camera_error)?;
        let hash = digest(&bytes);
        let path = safe_path(
            root,
            &format!("build/OpenSCP-Camera-{}.package", &hash[..16]),
        )?;
        fs::create_dir_all(path.parent().unwrap()).map_err(error)?;
        if path.exists() {
            if fs::read(&path).map_err(error)? != bytes {
                return Err("camera_project_output_changed".into());
            }
        } else {
            crate::atomic_fs::write_atomic(&path, &bytes, false).map_err(error)?;
        }
        let output = Package::open(&path).map_err(error)?;
        if digest(&fs::read(&path).map_err(error)?) != hash {
            return Err("camera_project_readback_failed".into());
        }
        let view = source(&path)?;
        if view.profiles.is_empty() {
            return Err("camera_project_readback_failed".into());
        }
        // Every emitted property payload must be readable; inherited/focus validation is shared with export.
        let count = output.entries().len();
        for entry in output.entries() {
            let payload = output.read(entry).map_err(error)?;
            PropertyFile::parse(&payload).map_err(error)?;
        }
        Ok((path, hash, schema.revision, count))
    })();
    let (path, hash, source_hash, count) = match outcome {
        Ok(value) => {
            emit(events::finished(
                stage,
                Json::Null,
                events::now_ms() - started,
            ));
            value
        }
        Err(e) => {
            emit(events::failed(stage, &e, events::now_ms() - started));
            return Err(e);
        }
    };
    let finished = events::now_ms();
    Ok(M1BuildResult {
        requires_panel_runtime: false,
        path,
        schema_hash: digest(raw.as_bytes()),
        build_hash: hash.clone(),
        source_hash,
        sha256: hash,
        resource_count: count,
        delta_mode: true,
        menu_instance: None,
        patched_resources: count,
        scope: "camera",
        scene: Default::default(),
        events: log,
        started_at_ms: started,
        finished_at_ms: finished,
        duration_ms: finished - started,
    })
}
#[cfg(test)]
pub(crate) mod tests;

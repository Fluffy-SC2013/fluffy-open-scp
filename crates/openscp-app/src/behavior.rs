//! Asset workbench revisions. Use the same project root, relative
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
            &w["menu"],
            &w["materialSlots"],
        ]
        .into_iter()
        .any(|v| !v.is_null() && !v.is_object())
        || [
            &w["logic"]["nodes"],
            &w["logic"]["edges"],
            &w["megaTower"]["floors"],
            &w["menu"]["entries"],
            &w["lodModels"],
            &w["paths"],
            &w["nearbyDraft"],
        ]
        .into_iter()
        .any(|v| !v.is_null() && !v.is_array())
    {
        return Err("behavior.invalid".into());
    }
    Ok(scene)
}
const KEYS: [&str; 16] = [
    "decalLibrary",
    "logic",
    "megaTower",
    "menu",
    "streetFacingDegrees",
    "assetPath",
    "nativeLotm",
    "nativeBlender",
    "modelRemoved",
    "source",
    "lodModels",
    "materialSlots",
    "lotSize",
    "modelTransform",
    "paths",
    "nearbyDraft",
];
fn authored(scene: &Value) -> Value {
    let mut data = json!({});
    for k in KEYS {
        if let Some(entry) = scene["editor"]["workbench"].get(k) {
            data[k] = entry.clone()
        }
    }
    // Keep geometry out of editor.workbench. Path points belong to the
    // ordered unit pool, interspersed with other authored scene objects.
    for (kind, key) in [("pathPoint", "pathPointUnits"), ("light", "lightUnits")] {
        let units = scene["units"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["kind"] == kind)
            .cloned()
            .collect::<Vec<_>>();
        if !units.is_empty() {
            data[key] = Value::Array(units);
        }
    }
    // The non-light scene objects stay in their original interleaved slots.
    // savedUnits is a transient edit projection, never a workbench schema key.
    let saved = scene["units"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| scene_family(v).is_some())
        .cloned()
        .collect::<Vec<_>>();
    if !saved.is_empty() {
        data["savedUnits"] = Value::Array(saved);
    }
    data
}
fn scene_family(unit: &Value) -> Option<String> {
    match unit["kind"].as_str()? {
        "effect" => Some("effects".to_owned()),
        "spawner" => Some("spawners".to_owned()),
        "decal" => Some("decals".to_owned()),
        "prop" => Some(format!(
            "props:{}",
            unit["bin"].as_u64().unwrap_or_default()
        )),
        _ => None,
    }
}
#[path = "behavior_removal.rs"]
mod removal;

fn update_saved_units(scene: &mut Value, after: &Value) -> Result<(), String> {
    let mut edits = after["savedUnits"]
        .as_array()
        .ok_or("behavior.invalid")?
        .iter();
    let mut families = Vec::new();
    let rows = scene["units"].as_array_mut().ok_or("behavior.invalid")?;
    // Bulk prop replacement is independent of individual removals.
    // Record even bins that become empty so writeback clears their old data.
    if after["replaceSavedProps"] == true {
        if edits.clone().any(|row| row["kind"] == "prop") {
            return Err("behavior.invalid".into());
        }
        rows.retain(|row| {
            if row["kind"] != "prop" {
                return true;
            }
            families.push(json!(scene_family(row)));
            false
        });
    }
    for row in rows {
        let Some(family) = scene_family(row) else {
            continue;
        };
        let edit = edits.next().ok_or("behavior.invalid")?;
        if row == edit {
            continue;
        }
        let mut updated = row.clone();
        // Authoritative ids, source TGI, raw fields and array ordering remain
        // immutable. Only the inspector's actual edits can change a Unit.
        let extra: &[&str] = match row["kind"].as_str() {
            Some("prop") => &["slot", "scale", "randomizeSlot", "percentFill"],
            Some("decal") => &["scale", "depth", "materialData"],
            Some("effect") => &["enabled"],
            Some("spawner") => &["performancePresets", "spawnerId"],
            _ => return Err("behavior.invalid".into()),
        };
        for k in std::iter::once("transform").chain(extra.iter().copied()) {
            if let Some(v) = edit.get(k) {
                updated[k] = v.clone();
            }
        }
        if updated != *edit {
            return Err("behavior.invalid".into());
        }
        if row["transform"] != edit["transform"] {
            let matrix: [f32; 12] = serde_json::from_value(edit["transform"]["matrix"].clone())
                .map_err(|_| "behavior.invalid")?;
            if !matrix.iter().all(|v| v.is_finite()) {
                return Err("behavior.invalid".into());
            }
        }
        *row = updated;
        families.push(json!(family));
    }
    if edits.next().is_some() {
        return Err("behavior.invalid".into());
    }
    let writes = &mut scene["editor"]["workbench"]["writes"];
    if writes.is_null() {
        *writes = json!([]);
    }
    let writes = writes.as_array_mut().ok_or("behavior.invalid")?;
    for name in families {
        if !writes.contains(&name) {
            writes.push(name);
        }
    }
    Ok(())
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
    if let Some(removed) = after.get("removedSceneRows") {
        removal::apply(scene, before, after, removed)?;
    }
    // Older workbench drafts omit savedUnits and intentionally preserve all
    // geometry. Never interpret absence as a deletion or mask a stale revision.
    if after.get("savedUnits").is_some() && before["savedUnits"] != after["savedUnits"] {
        update_saved_units(scene, after)?;
    }
    // Existing lamps stay interleaved with paths, props and decals. Apply only
    // the photometric changes before appending newly placed lamps.
    if before["lightUnits"] != after["lightUnits"] {
        let edits = after["lightUnits"].as_array().ok_or("behavior.invalid")?;
        let rows = scene["units"].as_array_mut().ok_or("behavior.invalid")?;
        let lights = rows.iter_mut().filter(|unit| unit["kind"] == "light");
        if lights.count() != edits.len() {
            return Err("behavior.invalid".into());
        }
        for (row, edit) in rows
            .iter_mut()
            .filter(|unit| unit["kind"] == "light")
            .zip(edits)
        {
            if row["id"] != edit["id"] || edit["kind"] != "light" {
                return Err("behavior.invalid".into());
            }
            for k in [
                "transform",
                "lightType",
                "color",
                "isVolumetric",
                "volumetricStrength",
                "falloffStart",
                "outerRadius",
                "innerRadius",
                "diffuse",
                "specular",
                "length",
                "cullDistance",
            ] {
                if let Some(value) = edit.get(k) {
                    row[k] = value.clone();
                }
            }
        }
        let writes = &mut scene["editor"]["workbench"]["writes"];
        if writes.is_null() {
            *writes = json!([]);
        }
        let writes = writes.as_array_mut().ok_or("behavior.invalid")?;
        if !writes.contains(&json!("lights")) {
            writes.push(json!("lights"));
        }
    }
    if !after["pendingScene"].is_null() {
        register_blend_scene(scene, &after["pendingScene"])?;
    }
    if before["paths"] != after["paths"] || before["pathPointUnits"] != after["pathPointUnits"] {
        if before["pathPointUnits"] != after["pathPointUnits"] {
            if scene["units"].is_null() {
                scene["units"] = json!([]);
            }
            let rows = scene["units"].as_array_mut().ok_or("behavior.invalid")?;
            let mut points = after["pathPointUnits"].as_array().into_iter().flatten();
            rows.retain_mut(|unit| {
                if unit["kind"] != "pathPoint" {
                    return true;
                }
                if let Some(next) = points.next() {
                    *unit = next.clone();
                    true
                } else {
                    false
                }
            });
            rows.extend(points.cloned());
        }
        let writes = &mut scene["editor"]["workbench"]["writes"];
        if writes.is_null() {
            *writes = json!([]);
        }
        let writes = writes.as_array_mut().ok_or("behavior.invalid")?;
        if !writes.contains(&json!("paths")) {
            writes.push(json!("paths"))
        }
    }
    if before["lotSize"] != after["lotSize"] {
        let dims: [f64; 2] =
            serde_json::from_value(after["lotSize"].clone()).map_err(|_| "behavior.invalid")?;
        if !dims.iter().all(|n| n.is_finite() && *n > 0.)
            || (!scene["lot"].is_null() && !scene["lot"].is_object())
        {
            return Err("behavior.invalid".into());
        }
        scene["lot"]["size"] = json!(dims);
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
    match workbench_logic::compile_project(root, scene, &|relative| {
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
// Like useWorkbenchAsset.ts, keep an unpersisted project separate from a
// damaged document. Opening a project and running checks must never create files.
pub fn asset_draft(
    a: &Application,
    project: &str,
) -> Result<(BehaviorSource, BehaviorReport), String> {
    match load_behavior(a, project) {
        Err(error) if error == "behavior.missing" => in_project(a, project, |root| {
            let path = new_path(root)?;
            let scene = blank(project)?;
            Ok((
                BehaviorSource {
                    path,
                    revision: Arc::new(vec![]),
                    authored: authored(&scene),
                },
                inspect(root, &scene),
            ))
        }),
        result => result,
    }
}
fn new_path(root: &Path) -> Result<PathBuf, String> {
    let path = safe_path(root, NAME)?;
    let manifest = super::read_json(&safe_path(root, "package.json")?)?;
    if path.try_exists().map_err(|e| e.to_string())? || manifest["mod_type"] != "assets" {
        return Err("flow.stale".into());
    }
    Ok(root.canonicalize().map_err(|e| e.to_string())?.join(NAME))
}
fn blank(project: &str) -> Result<Value, String> {
    // Stable UTF-16 FNV-1a placeholder, matching draftTgi.
    let instance = project.encode_utf16().fold(0x811c9dc5u32, |h, c| {
        (h ^ c as u32).wrapping_mul(0x01000193)
    });
    let input = serde_json::from_value(json!({"session": {
        "assetName":project, "tgi":{"typeId":0x2f4e681bu32,"group":0,"instance":instance},
        "lotSize":[32.,32.], "lotBaseTile":8
    }}))
    .map_err(|e| e.to_string())?;
    let mut scene: Value =
        serde_json::from_str(&crate::pe_schema::build_schema(&input)).map_err(|e| e.to_string())?;
    scene["editor"]["workbench"] = json!({"source":"none","modelRemoved":true,
        "lotSize":[32.,32.],"streetFacingDegrees":0,"paths":[],"writes":[]});
    Ok(scene)
}
pub struct WorkbenchModel {
    pub meshes: Vec<(crate::asset_build_m1::native_model::GlbPrimitive, usize)>,
    pub materials: Vec<crate::asset_build_m1::lotm::LotmMaterial>,
}
pub fn project_model(root: &Path, relative: &str) -> Result<WorkbenchModel, String> {
    use crate::asset_build_m1::{lotm, native_model::parse_glb_primitives};
    let path = safe_path(root, relative)?;
    if fs::metadata(&path).map_err(|e| e.to_string())?.len() > 128 * 1024 * 1024 {
        return Err("input.size".into());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let mut result = WorkbenchModel {
        meshes: vec![],
        materials: vec![],
    };
    if bytes.starts_with(b"LOTM") {
        let document = lotm::parse(&bytes)?;
        for (i, glb) in document.meshes.iter().enumerate() {
            let slot = document
                .mesh_material
                .get(i)
                .map_or(0, |m| m.material as usize);
            result.meshes.extend(
                parse_glb_primitives(glb)?
                    .into_iter()
                    .map(|mesh| (mesh, slot)),
            );
        }
        result.materials = document.materials;
    } else {
        result.meshes.extend(
            parse_glb_primitives(&bytes)?
                .into_iter()
                .map(|mesh| (mesh, 0)),
        );
    }
    let count = result
        .meshes
        .iter()
        .map(|(mesh, _)| mesh.indices.len())
        .sum::<usize>();
    if count == 0 || count > 12_000_000 {
        return Err("mesh.empty".into());
    }
    Ok(result)
}
pub fn model_footprint(a: &Application, project: &str, relative: &str) -> Result<[f32; 2], String> {
    in_project(a, project, |root| {
        let input = project_model(root, relative)?;
        let mut min = [f32::INFINITY; 2];
        let mut max = [f32::NEG_INFINITY; 2];
        for point in input.meshes.iter().flat_map(|(mesh, _)| &mesh.positions) {
            for i in 0..2 {
                min[i] = min[i].min(point[i]);
                max[i] = max[i].max(point[i]);
            }
        }
        if !min.iter().chain(max.iter()).all(|p| p.is_finite()) {
            return Err("mesh.position".into());
        }
        Ok(std::array::from_fn(|i| (max[i] - min[i]).ceil().max(4.)))
    })
}
impl BehaviorSource {
    /// The Schema tab, export menu and validation all project the same draft.
    /// This does not read, write or advance the source revision.
    pub fn scene_snapshot(&self, project: &str, changes: &Value) -> Result<Value, String> {
        let mut scene = if self.revision.is_empty() {
            blank(project)?
        } else {
            parse(&self.revision)?
        };
        merge_behavior(&mut scene, &self.authored, changes)?;
        Ok(scene)
    }
}
pub fn check_behavior(
    a: &Application,
    project: &str,
    base: &BehaviorSource,
    changes: Value,
    save: bool,
) -> Result<(BehaviorSource, BehaviorReport), String> {
    in_project(a, project, |root| {
        let fresh = base.revision.is_empty();
        let scene = base.scene_snapshot(project, &changes)?;
        let mut report = inspect(root, &scene);
        let next = if save && (fresh || changes != base.authored) {
            let bytes = serde_json::to_vec_pretty(&scene).map_err(|e| e.to_string())?;
            if bytes.len() > LIMIT {
                return Err("behavior.large".into());
            }
            // A project decal can be edited or removed immediately, without
            // reloading the workbench. Reuse validation's decoded values so
            // the next merge sees exactly the projection of this revision,
            // even when a decimal (e.g. an artwork aspect ratio) rounded.
            let persisted = authored(&parse(&bytes)?);
            Some((bytes, persisted))
        } else {
            None
        };
        let (path, current) = if fresh {
            (new_path(root)?, Vec::new())
        } else {
            read(root)?
        };
        if base.path != path || current != *base.revision {
            return Err("flow.stale".into());
        }
        drop(current);
        let Some((next, persisted)) = next else {
            return Ok((base.clone(), report));
        };
        crate::atomic_fs::write_atomic(&path, &next, !fresh).map_err(|e| e.to_string())?;
        let (file, stored) = read(root)?;
        if file != path || stored != next {
            return Err("flow.contentMismatch".into());
        }
        if changes["menu"] != base.authored["menu"]
            || changes["paths"] != base.authored["paths"]
            || fresh
        {
            // The scene has already committed. Never strand the editor at a
            // stale revision if dependency registration fails afterwards.
            match crate::asset_dependencies::sync_project(root, &scene) {
                Ok(result) => report.warnings.extend(
                    result["warnings"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(str::to_owned),
                ),
                Err(error) => report.warnings.push(error),
            };
        }
        Ok((
            BehaviorSource {
                path,
                revision: Arc::new(stored),
                authored: persisted,
            },
            report,
        ))
    })
}

/// ModAssetWorkbench.onBlendImported / registerBlendUnits. Use the existing
/// schema adapter and keep extra per-light controls it does not project.
fn register_blend_scene(scene: &mut Value, incoming: &Value) -> Result<(), String> {
    if incoming["format"] != "openscp.blend-scene/1" {
        return Err("behavior.invalid".into());
    }
    if let Some(offset) = incoming["lot"].get("offset") {
        let offset: [f32; 2] =
            serde_json::from_value(offset.clone()).map_err(|_| "behavior.invalid")?;
        if !scene["lot"].is_object() {
            return Err("behavior.invalid".into());
        }
        scene["lot"]["overlayBoxOffset"] = json!(offset);
    }
    let mut units = incoming["units"]
        .as_array()
        .ok_or("behavior.invalid")?
        .clone();
    if units.is_empty() {
        return Ok(());
    }
    if scene["units"].is_null() {
        scene["units"] = json!([]);
    }
    let rows = scene["units"].as_array_mut().ok_or("behavior.invalid")?;
    let mut indices = std::collections::HashMap::<String, u64>::new();
    for row in rows.iter() {
        let index = row["index"]
            .as_u64()
            .or_else(|| row["id"].as_str()?.rsplit(':').next()?.parse().ok());
        if let (Some(kind), Some(i)) = (row["kind"].as_str(), index) {
            let n = indices.entry(kind.to_owned()).or_default();
            *n = (*n).max(i.saturating_add(1));
        }
    }
    let mut families = vec![];
    for unit in &mut units {
        let kind = unit["kind"].as_str().ok_or("behavior.invalid")?;
        let family = match kind {
            "light" => "lights".to_owned(),
            "effect" => "effects".to_owned(),
            "decal" => "decals".to_owned(),
            "spawner" => "spawners".to_owned(),
            "prop" => format!("props:{}", unit["bin"].as_u64().unwrap_or(0)),
            _ => return Err("behavior.invalid".into()),
        };
        let index = indices.entry(kind.to_owned()).or_default();
        unit["index"] = json!(*index);
        *index = index.checked_add(1).ok_or("behavior.invalid")?;
        families.push(json!(family));
    }
    let input = serde_json::from_value(json!({"session":{
        "tgi":{"typeId":0,"group":0,"instance":0},"units":units
    }}))
    .map_err(|_| "behavior.invalid")?;
    let mut projected: Value = serde_json::from_str(&crate::pe_schema::build_schema(&input))
        .map_err(|_| "behavior.invalid")?;
    for (row, input) in projected["units"]
        .as_array_mut()
        .ok_or("behavior.invalid")?
        .iter_mut()
        .zip(&units)
    {
        if input["kind"] == "light" {
            for key in ["specular", "falloffStart", "volumetricStrength"] {
                if let Some(v) = input.get(key) {
                    row[key] = v.clone();
                }
            }
        }
        if input["kind"] == "spawner" && input["performancePresets"].is_array() {
            row["performancePresets"] = input["performancePresets"].clone();
        }
        if input["kind"] == "prop" {
            for key in ["modelPackagePath", "randomizeSlot", "percentFill"] {
                if let Some(value) = input.get(key) {
                    row[key] = value.clone();
                }
            }
        }
        if input["kind"] == "decal" {
            for key in ["decalSource", "decalId"] {
                if let Some(value) = input.get(key) {
                    row[key] = value.clone();
                }
            }
        }
        rows.push(row.take());
    }
    let writes = &mut scene["editor"]["workbench"]["writes"];
    if writes.is_null() {
        *writes = json!([]);
    }
    let list = writes.as_array_mut().ok_or("behavior.invalid")?;
    for item in families {
        if !list.contains(&item) {
            list.push(item);
        }
    }
    Ok(())
}

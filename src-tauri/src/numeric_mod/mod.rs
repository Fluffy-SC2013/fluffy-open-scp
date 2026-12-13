//! Saved numeric assets. Source snapshots are immutable; client drafts cannot
//! choose write targets, invent fields, or bypass the server's supported recipes.
use crate::mod_flow::{digest, safe_path};
use dbpf::{Package, ResourceId};
use sc_properties::{PropertyFile, Value as PropValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
mod build;
mod graphics_identity;
mod inspection;
mod labor;
mod pending;
mod services;
mod source;
pub use build::build;
pub const SCHEMA_PATH: &str = "schemas/numeric_tuning/assets.json";
const FORMAT: &str = "openscp.numeric-tuning";
const TYPE: u32 = 0x00B1B104;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Asset {
    id: String,
    input: String,
    name: String,
    core: Option<String>,
    source: Option<String>,
    source_hash: Option<String>,
    reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind_hint: Option<String>,
    edits: BTreeMap<String, f64>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(rename = "$schema")]
    format: String,
    version: u32,
    assets: Vec<Asset>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    id: String,
    name: String,
    edits: BTreeMap<String, f64>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Field {
    id: String,
    group: &'static str,
    hash: u32,
    original: f64,
    owner: String,
    minimum: f64,
    maximum: f64,
    step: f64,
}
fn error(e: impl ToString) -> String {
    e.to_string()
}
fn project(root: &Path) -> Result<(), String> {
    let manifest: Value =
        serde_json::from_slice(&fs::read(safe_path(root, "package.json")?).map_err(error)?)
            .map_err(error)?;
    if manifest["mod_type"] != "numeric_tuning" {
        return Err("numericStudio.errors.projectType".into());
    }
    if root
        .components()
        .any(|p| p.as_os_str().eq_ignore_ascii_case("SimCityData"))
    {
        return Err("numericStudio.errors.projectType".into());
    }
    Ok(())
}
fn load(root: &Path) -> Result<(Document, Option<String>), String> {
    project(root)?;
    let path = safe_path(root, SCHEMA_PATH)?;
    let bytes = match fs::read(path) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((
                Document {
                    format: FORMAT.into(),
                    version: 1,
                    assets: vec![],
                },
                None,
            ));
        }
        Err(e) => return Err(error(e)),
    };
    let doc = parse(std::str::from_utf8(&bytes).map_err(error)?)?;
    Ok((doc, Some(digest(&bytes))))
}
fn parse(raw: &str) -> Result<Document, String> {
    let doc: Document = serde_json::from_str(raw).map_err(error)?;
    if doc.format != FORMAT || doc.version != 1 || doc.assets.len() > 500 {
        return Err("numericStudio.errors.schema".into());
    }
    let mut ids = BTreeSet::new();
    for a in &doc.assets {
        let input = source::tgi(&a.input)?;
        if a.id != digest(a.input.as_bytes())[..16]
            || a.input != input.to_string()
            || !ids.insert(&a.id)
        {
            return Err("numericStudio.errors.schema".into());
        }
        name(&a.name)?;
    }
    Ok(doc)
}
fn name(value: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.chars().count() > 120 {
        return Err("numericStudio.errors.name".into());
    }
    Ok(())
}
fn revision(observed: &Option<String>, payload: &Value) -> Result<(), String> {
    if observed.as_deref() != payload["documentRevision"].as_str() {
        return Err("numericStudio.errors.changed".into());
    }
    Ok(())
}
fn write(root: &Path, doc: &Document, exists: bool) -> Result<(), String> {
    let path = safe_path(root, SCHEMA_PATH)?;
    fs::create_dir_all(path.parent().unwrap()).map_err(error)?;
    crate::atomic_fs::write_atomic(
        &path,
        &serde_json::to_vec_pretty(doc).map_err(error)?,
        exists,
    )
    .map_err(error)
}
pub fn read(root: &Path) -> Result<Value, String> {
    let (doc, revision) = load(root)?;
    let mut assets = vec![];
    for asset in doc.assets {
        let fields = fields(root, &asset)?;
        validate(&asset, &fields)?;
        let mut view = serde_json::to_value(&asset).map_err(error)?;
        view["fields"] = json!(fields);
        view["pendingFields"] = json!(pending::describe(root, &asset, &fields)?);
        view["resourceInfo"] = inspection::describe(root, &asset)?;
        assets.push(view);
    }
    Ok(json!({"documentRevision":revision,"assets":assets}))
}
pub fn save(root: &Path, payload: &Value) -> Result<Value, String> {
    let (mut doc, observed) = load(root)?;
    revision(&observed, payload)?;
    let drafts: Vec<Draft> = serde_json::from_value(payload["assets"].clone()).map_err(error)?;
    let mut seen = BTreeSet::new();
    let mut next = vec![];
    for draft in drafts {
        if !seen.insert(draft.id.clone()) {
            return Err("numericStudio.errors.schema".into());
        }
        let mut asset = doc
            .assets
            .iter()
            .find(|a| a.id == draft.id)
            .ok_or("numericStudio.errors.schema")?
            .clone();
        name(&draft.name)?;
        asset.name = draft.name.trim().into();
        asset.edits = draft.edits;
        let fields = fields(root, &asset)?;
        validate(&asset, &fields)?;
        asset
            .edits
            .retain(|id, value| fields.iter().any(|f| &f.id == id && f.original != *value));
        next.push(asset);
    }
    doc.assets = next;
    write(root, &doc, observed.is_some())?;
    read(root)
}
pub fn add(root: &Path, payload: &Value) -> Result<Value, String> {
    let (mut doc, observed) = load(root)?;
    revision(&observed, payload)?;
    if doc.assets.len() >= 500 {
        return Err("numericStudio.errors.schema".into());
    }
    let input = source::tgi(payload["tgi"].as_str().unwrap_or_default())?;
    let canonical = input.to_string();
    let id = digest(canonical.as_bytes())[..16].to_string();
    if doc.assets.iter().any(|a| a.id == id) {
        return Err("numericStudio.errors.duplicate".into());
    }
    let label = payload["name"].as_str().unwrap_or_default().trim();
    let label = if label.is_empty() {
        canonical.as_str()
    } else {
        label
    };
    name(label)?;
    let asset = source::capture(root, input, id, label)?;
    doc.assets.push(asset);
    write(root, &doc, observed.is_some())?;
    read(root)
}
pub fn refresh(root: &Path, payload: &Value) -> Result<Value, String> {
    let (mut doc, observed) = load(root)?;
    revision(&observed, payload)?;
    let index = doc
        .assets
        .iter()
        .position(|a| Some(a.id.as_str()) == payload["id"].as_str())
        .ok_or("numericStudio.errors.schema")?;
    let old = &doc.assets[index];
    let mut next = source::capture(root, source::tgi(&old.input)?, old.id.clone(), &old.name)?;
    if let Some(old_source) = snapshot(root, old)? {
        if old.core.is_some() && next.core != old.core {
            return Err("numericStudio.errors.refreshSourceChanged".into());
        }
        let new_source =
            snapshot(root, &next)?.ok_or("numericStudio.errors.refreshSourceChanged")?;
        for entry in old_source.entries() {
            let new_entry = new_source
                .entries()
                .iter()
                .find(|e| e.id == entry.id)
                .ok_or("numericStudio.errors.refreshSourceChanged")?;
            if old_source.read(entry).map_err(error)?
                != new_source.read(new_entry).map_err(error)?
            {
                return Err("numericStudio.errors.refreshSourceChanged".into());
            }
        }
    }
    next.edits = old.edits.clone();
    validate(&next, &fields(root, &next)?)?;
    doc.assets[index] = next;
    write(root, &doc, observed.is_some())?;
    read(root)
}
fn numeric(file: &PropertyFile, hash: u32) -> Option<f64> {
    match file.get(hash)?.scalar()? {
        PropValue::Float(v) if v.is_finite() => Some(f64::from(*v)),
        PropValue::Int32(v) => Some(f64::from(*v)),
        PropValue::UInt32(v) => Some(f64::from(*v)),
        _ => None,
    }
}
fn inherited_number(chain: &[(ResourceId, PropertyFile)], hash: u32) -> Option<(ResourceId, f64)> {
    let (owner, file) = chain.iter().find(|(_, file)| file.get(hash).is_some())?;
    numeric(file, hash).map(|value| (*owner, value))
}
fn snapshot(root: &Path, asset: &Asset) -> Result<Option<Package>, String> {
    match (
        &asset.source,
        &asset.source_hash,
        &asset.core,
        &asset.reason,
    ) {
        (None, None, None, Some(_)) => Ok(None),
        (Some(path), Some(hash), core, reason)
            if path == &format!("assets/numeric_tuning/{hash}.package")
                && ((core.is_some()
                    && matches!(reason.as_deref(), None | Some("sharedComponent")))
                    || (core.is_none() && reason.as_deref() == Some("resourceOnly"))) =>
        {
            let path = safe_path(root, path)?;
            if digest(&fs::read(&path).map_err(error)?) != *hash {
                return Err("numericStudio.errors.sourceChanged".into());
            }
            Ok(Some(Package::open(&path).map_err(error)?))
        }
        _ => Err("numericStudio.errors.schema".into()),
    }
}
fn fields(root: &Path, asset: &Asset) -> Result<Vec<Field>, String> {
    if asset.core.is_none() {
        return Ok(vec![]);
    }
    let Some(package) = snapshot(root, asset)? else {
        return Ok(vec![]);
    };
    let core = source::tgi(asset.core.as_deref().ok_or("numericStudio.errors.schema")?)?;
    let chain = source::chain(core, |id| {
        let entry = package
            .entries()
            .iter()
            .find(|e| e.id == id)
            .ok_or("numericStudio.errors.inheritance")?;
        package.read(entry).map_err(error)
    })?;
    // Costs reuse existing workbench semantics; labor requires its own active
    // profile and captured binding proof. Other families stay unavailable.
    let mut result = vec![];
    for (hash, id) in [
        (0x0A8A41DA, "constructionCost"),
        (0x09AE19D7, "maintenanceCost"),
    ] {
        if let Some((owner, file)) = chain.iter().find(|(_, f)| f.get(hash).is_some()) {
            let original = numeric(file, hash).ok_or("numericStudio.errors.fieldType")?;
            if original < 0.0 {
                continue;
            }
            result.push(Field {
                id: id.into(),
                group: "costs",
                hash,
                original,
                owner: owner.to_string(),
                minimum: 0.0,
                maximum: 16_777_216.0,
                step: 1.0,
            });
        }
    }
    result.extend(labor::fields(&chain, &package)?);
    result.extend(services::fields(&chain, &package)?);
    Ok(result)
}
fn validate(asset: &Asset, fields: &[Field]) -> Result<(), String> {
    for (id, value) in &asset.edits {
        let field = fields
            .iter()
            .find(|f| &f.id == id)
            .ok_or("numericStudio.errors.field")?;
        if !value.is_finite()
            || (*value != field.original
                && (*value < field.minimum || *value > field.maximum || value.fract() != 0.0))
        {
            return Err("numericStudio.errors.value".into());
        }
    }
    labor::validate_edits(asset, fields)?;
    services::validate_edits(asset, fields)?;
    Ok(())
}
pub fn is_schema(raw: &str) -> bool {
    serde_json::from_str::<Value>(raw)
        .ok()
        .is_some_and(|v| v["$schema"] == FORMAT)
}
pub fn project_schema(root: &Path) -> Result<Option<String>, String> {
    let path = safe_path(root, "package.json")?;
    let manifest: Value = serde_json::from_slice(&fs::read(path).map_err(error)?).map_err(error)?;
    if manifest["mod_type"] != "numeric_tuning" {
        return Ok(None);
    }
    let (doc, _) = load(root)?;
    Ok(Some(serde_json::to_string(&doc).map_err(error)?))
}
#[cfg(test)]
mod identity_tests;
#[cfg(test)]
mod municipal_tests;
#[cfg(test)]
mod parameter_tests;
#[cfg(test)]
mod related_tests;
#[cfg(test)]
pub(crate) mod tests;

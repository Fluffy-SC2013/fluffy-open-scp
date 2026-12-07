use super::*;
use crate::asset_build_m1::{M1BuildResult, events};
use dbpf::{OverlayEntry, write_uncompressed_overlay};
use sc_properties::Kind;
use std::sync::mpsc::Sender;
fn overlay(root: &Path, doc: &Document) -> Result<(Vec<u8>, String, usize), String> {
    let mut writes = BTreeMap::<(u32, u32), (Vec<u8>, PropertyFile, BTreeMap<u32, f64>)>::new();
    let mut sources = vec![];
    let mut source_revisions = BTreeMap::new();
    for asset in &doc.assets {
        let mut fields = fields(root, asset)?;
        validate(asset, &fields)?;
        if asset.edits.is_empty() {
            continue;
        }
        let package = snapshot(root, asset)?.ok_or("numericStudio.errors.unresolved")?;
        let mut planned = asset.edits.clone();
        if let Some((field, value)) = labor::derived_total(asset, &fields, &package)? {
            planned.insert(field.id.clone(), value);
            fields.push(field);
        }
        let core = source::tgi(
            asset
                .core
                .as_deref()
                .ok_or("numericStudio.errors.unresolved")?,
        )?;
        let original = package
            .read(
                package
                    .entries()
                    .iter()
                    .find(|e| e.id == core)
                    .ok_or("numericStudio.errors.sourceChanged")?,
            )
            .map_err(error)?;
        let checked = PropertyFile::parse(&original).map_err(error)?;
        if checked.claimed_count as usize != checked.values.len()
            || checked
                .values
                .iter()
                .map(|p| p.hash)
                .collect::<BTreeSet<_>>()
                .len()
                != checked.values.len()
            || checked.encode_canonical().map_err(error)? != original
        {
            return Err("numericStudio.errors.sourceEncoding".into());
        }
        let key = (core.group, core.instance);
        // Different Graphics inputs can carry different identity witnesses for
        // the same Unit. Compare overlapping source payloads, not whole ZIPs.
        for resource in package.entries() {
            let revision = digest(&package.read(resource).map_err(error)?);
            if let Some(previous) = source_revisions.insert(
                (resource.id.type_id, resource.id.group, resource.id.instance),
                revision.clone(),
            ) {
                if previous != revision {
                    return Err("numericStudio.errors.conflict".into());
                }
            }
        }
        let entry = writes.entry(key).or_insert((
            original.clone(),
            PropertyFile::parse(&original).map_err(error)?,
            BTreeMap::new(),
        ));
        if entry.0 != original {
            return Err("numericStudio.errors.conflict".into());
        }
        for field in fields {
            let Some(value) = planned.get(&field.id).filter(|v| **v != field.original) else {
                continue;
            };
            if let Some(previous) = entry.2.insert(field.hash, *value) {
                if previous != *value {
                    return Err("numericStudio.errors.conflict".into());
                }
            }
            let owner = source::tgi(&field.owner)?;
            let inherited = PropertyFile::parse(
                &package
                    .read(
                        package
                            .entries()
                            .iter()
                            .find(|e| e.id == owner)
                            .ok_or("numericStudio.errors.sourceChanged")?,
                    )
                    .map_err(error)?,
            )
            .map_err(error)?;
            let mut property = inherited
                .get(field.hash)
                .ok_or("numericStudio.errors.field")?
                .clone();
            property.kind = Kind::Scalar(
                match property.scalar().ok_or("numericStudio.errors.fieldType")? {
                    PropValue::Float(_) => PropValue::Float(*value as f32),
                    PropValue::Int32(_) => PropValue::Int32(*value as i32),
                    PropValue::UInt32(_) => PropValue::UInt32(*value as u32),
                    _ => return Err("numericStudio.errors.fieldType".into()),
                },
            );
            if let Some(old) = entry.1.values.iter_mut().find(|p| p.hash == field.hash) {
                *old = property
            } else {
                entry.1.values.push(property)
            }
        }
        sources.push(asset.source_hash.clone().unwrap_or_default());
    }
    writes.retain(|_, (_, _, edits)| !edits.is_empty());
    if writes.is_empty() {
        return Err("numericStudio.errors.noChanges".into());
    }
    let mut entries = vec![];
    for ((group, instance), (original, file, edits)) in writes {
        let bytes = file.encode_canonical().map_err(error)?;
        let decoded = PropertyFile::parse(&bytes).map_err(error)?;
        let before = PropertyFile::parse(&original).map_err(error)?;
        if before
            .values
            .iter()
            .filter(|p| !edits.contains_key(&p.hash))
            .any(|p| decoded.get(p.hash) != Some(p))
            || edits
                .iter()
                .any(|(hash, v)| numeric(&decoded, *hash) != Some(*v))
        {
            return Err("numericStudio.errors.readback".into());
        }
        entries.push(OverlayEntry::new(
            ResourceId {
                type_id: TYPE,
                group,
                instance,
            },
            bytes,
        ));
    }
    sources.sort();
    Ok((
        write_uncompressed_overlay(&entries).map_err(error)?,
        digest(sources.join(":").as_bytes()),
        entries.len(),
    ))
}
pub fn build(
    root: &Path,
    raw: &str,
    tx: Sender<events::StageEvent>,
) -> Result<M1BuildResult, String> {
    let started = events::now_ms();
    let mut log = vec![];
    let stage = "numeric::package";
    let mut emit = |event: events::StageEvent| {
        let _ = tx.send(event.clone());
        log.push(event);
    };
    emit(events::started(stage, json!({"schema":SCHEMA_PATH})));
    let outcome = (|| -> Result<_, String> {
        project(root)?;
        let doc = parse(raw)?;
        let (bytes, source_hash, count) = overlay(root, &doc)?;
        let hash = digest(&bytes);
        let path = safe_path(
            root,
            &format!("build/OpenSCP-Values-{}.package", &hash[..16]),
        )?;
        fs::create_dir_all(path.parent().unwrap()).map_err(error)?;
        if path.exists() {
            if fs::read(&path).map_err(error)? != bytes {
                return Err("numericStudio.errors.readback".into());
            }
        } else {
            crate::atomic_fs::write_atomic(&path, &bytes, false).map_err(error)?;
        }
        let package = Package::open(&path).map_err(error)?;
        if digest(&fs::read(&path).map_err(error)?) != hash || package.entries().len() != count {
            return Err("numericStudio.errors.readback".into());
        }
        for entry in package.entries() {
            PropertyFile::parse(&package.read(entry).map_err(error)?).map_err(error)?;
        }
        Ok((path, hash, source_hash, count))
    })();
    let (path, hash, source_hash, count) = match outcome {
        Ok(v) => {
            emit(events::finished(
                stage,
                Value::Null,
                events::now_ms() - started,
            ));
            v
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
        scope: "numeric_tuning",
        scene: Default::default(),
        events: log,
        started_at_ms: started,
        finished_at_ms: finished,
        duration_ms: finished - started,
    })
}
#[cfg(test)]
pub(super) fn test_overlay(root: &Path, doc: &Document) -> Result<Vec<u8>, String> {
    overlay(root, doc).map(|v| v.0)
}

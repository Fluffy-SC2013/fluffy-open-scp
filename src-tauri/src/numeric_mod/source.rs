use super::*;
use dbpf::{OverlayEntry, write_uncompressed_overlay};
use sc_properties::{Key, Kind};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};
pub(super) fn tgi(raw: &str) -> Result<ResourceId, String> {
    let values: Result<Vec<_>, _> = raw
        .trim()
        .split(':')
        .map(|v| {
            if v.len() == 8 {
                u32::from_str_radix(v, 16)
            } else {
                u32::from_str_radix("invalid", 16)
            }
        })
        .collect();
    let v = values.map_err(|_| "numericStudio.errors.tgi")?;
    if v.len() != 3 || v[0] != TYPE {
        return Err("numericStudio.errors.tgi".into());
    }
    Ok(ResourceId {
        type_id: v[0],
        group: v[1],
        instance: v[2],
    })
}
fn key(file: &PropertyFile, hash: u32) -> Result<Option<ResourceId>, String> {
    let Some(prop) = file.get(hash) else {
        return Ok(None);
    };
    let value = match &prop.kind {
        Kind::Scalar(v) => v,
        Kind::Array(v) if v.len() == 1 => &v[0],
        _ => return Err("numericStudio.errors.inheritance".into()),
    };
    match value {
        PropValue::Key(Key {
            type_id,
            group,
            instance,
        }) => Ok(Some(ResourceId {
            type_id: if *type_id == 0 { TYPE } else { *type_id },
            group: *group,
            instance: *instance,
        })),
        _ => Err("numericStudio.errors.inheritance".into()),
    }
}
pub(super) fn chain(
    mut id: ResourceId,
    mut read: impl FnMut(ResourceId) -> Result<Vec<u8>, String>,
) -> Result<Vec<(ResourceId, PropertyFile)>, String> {
    let mut seen = HashSet::new();
    let mut files = vec![];
    loop {
        if id.type_id != TYPE || !seen.insert(id) || files.len() >= 64 {
            return Err("numericStudio.errors.inheritance".into());
        }
        let file = PropertyFile::parse(&read(id)?).map_err(error)?;
        let parent = key(&file, 0x00B2CCCB)?;
        files.push((id, file));
        match parent {
            Some(parent) => id = parent,
            None => return Ok(files),
        }
    }
}
fn paths(game: &Path) -> Result<Vec<(PathBuf, bool)>, String> {
    let mut stock: Vec<_> = fs::read_dir(game)
        .map_err(error)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            name.ends_with(".package")
                && (name.starts_with("SimCity_") || name.starts_with("SimCityData"))
                && !name.contains("Audio")
                && !name.contains("RegionTerrain")
        })
        .collect();
    stock.sort();
    let scripts = game
        .parent()
        .ok_or("numericStudio.errors.gameData")?
        .join("SimCityUserData/EcoGame");
    let mut latest = BTreeMap::<String, (u64, PathBuf)>::new();
    for entry in fs::read_dir(scripts).map_err(|_| "numericStudio.errors.scripts")? {
        let p = entry.map_err(error)?.path();
        if p.extension().is_none_or(|e| e != "package") {
            continue;
        }
        let stem = p.file_stem().unwrap_or_default().to_string_lossy();
        let Some((family, version)) = stem.rsplit_once('_') else {
            continue;
        };
        let Ok(version) = version.parse::<u64>() else {
            continue;
        };
        if latest.get(family).is_none_or(|(old, _)| version > *old) {
            latest.insert(family.into(), (version, p));
        }
    }
    if latest.is_empty() {
        return Err("numericStudio.errors.scripts".into());
    }
    Ok(stock
        .into_iter()
        .map(|p| (p, false))
        .chain(latest.into_values().map(|(_, p)| (p, true)))
        .collect())
}
pub(super) fn capture(
    root: &Path,
    input: ResourceId,
    id: String,
    name: &str,
) -> Result<Asset, String> {
    let game =
        crate::mod_flow::map_sources::installation().ok_or("numericStudio.errors.gameData")?;
    let mut packages = vec![];
    let mut index = HashMap::new();
    let mut simulation = HashSet::new();
    let mut ambiguous = HashSet::new();
    for (path, sim) in paths(&game)? {
        let package = Package::open(&path).map_err(error)?;
        for entry in package.entries().iter().filter(|e| e.id.type_id == TYPE) {
            if index.contains_key(&entry.id) {
                // Multiple script families claiming the same Unit require an
                // explicit precedence adapter; never silently select a writer.
                if sim && simulation.contains(&entry.id) {
                    ambiguous.insert(entry.id);
                }
            }
            index.insert(entry.id, (packages.len(), entry.clone()));
            if sim {
                simulation.insert(entry.id);
            }
        }
        packages.push(package);
    }
    let read = |id: ResourceId| -> Result<Vec<u8>, String> {
        if ambiguous.contains(&id) {
            return Err("numericStudio.errors.ambiguous".into());
        }
        let (p, e) = index.get(&id).ok_or("numericStudio.errors.notFound")?;
        packages[*p].read(e).map_err(error)
    };
    PropertyFile::parse(&read(input)?).map_err(error)?;
    let mut ids: Vec<_> = index.keys().copied().collect();
    ids.sort_by_key(|id| (id.group, id.instance));
    let status = super::graphics_identity::index(&ids, &simulation, &read).resolve(input);
    let shared = matches!(
        &status,
        openscp_building_sdk::building::related::Resolution::Resolved {
            shared_component: true,
            ..
        }
    );
    let resolved = super::graphics_identity::owner(status)?;
    let (core, identity_proof) = resolved
        .map(|(unit, proof)| (Some(unit), proof))
        .unwrap_or((None, vec![]));
    let mut asset = Asset {
        id,
        input: input.to_string(),
        name: name.into(),
        core: None,
        source: None,
        source_hash: None,
        reason: Some("mappingPending".into()),
        kind_hint: None,
        edits: BTreeMap::new(),
    };
    let mut inherited = chain(core.unwrap_or(input), |id| read(id))?;
    if core.is_none() {
        asset.reason = Some("resourceOnly".into());
    }
    asset.kind_hint = super::pending::kind(&inherited);
    let service_profiles = super::services::profiles(&inherited);
    let labor_profiles = super::labor::profiles(&inherited);
    for profile in labor_profiles {
        inherited.extend(chain(profile, |id| read(id))?);
    }
    for profile in service_profiles {
        inherited.extend(chain(profile, |id| read(id))?);
    }
    for witness in identity_proof {
        inherited.extend(chain(witness, |id| read(id))?);
    }
    let mut included = HashSet::new();
    let entries: Result<Vec<_>, String> = inherited
        .iter()
        .filter(|(id, _)| included.insert(*id))
        .map(|(id, _)| {
            let (p, e) = &index[id];
            Ok(OverlayEntry::new(*id, packages[*p].read(e).map_err(error)?))
        })
        .collect();
    let bytes = write_uncompressed_overlay(&entries?).map_err(error)?;
    let hash = digest(&bytes);
    let relative = format!("assets/numeric_tuning/{hash}.package");
    let path = safe_path(root, &relative)?;
    fs::create_dir_all(path.parent().unwrap()).map_err(error)?;
    if path.exists() {
        if fs::read(&path).map_err(error)? != bytes {
            return Err("numericStudio.errors.sourceChanged".into());
        }
    } else {
        crate::atomic_fs::write_atomic(&path, &bytes, false).map_err(error)?;
    }
    asset.core = core.map(|id| id.to_string());
    asset.source = Some(relative);
    asset.source_hash = Some(hash);
    if core.is_some() {
        asset.reason = shared.then(|| "sharedComponent".into());
    }
    Ok(asset)
}

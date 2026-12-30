//! Join the SDK's authoritative receipts (including Dawn installs) to the
//! optional OpenSCP presentation data. Never install a package a second time.
use super::*;
use openscp_sdk::distribution::install::{
    archive_install::installed_receipt, manager::PackageLock,
};
use std::collections::BTreeMap;

fn plain(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    meta.is_file() && !meta.file_type().is_symlink()
}
fn json_file(path: &Path, limit: u64) -> Result<Value, CommandError> {
    if !plain(path) || fs::metadata(path).map_err(error)?.len() > limit {
        return Err(error("invalid_inventory"));
    }
    serde_json::from_slice(&fs::read(path).map_err(error)?).map_err(error)
}

fn receipts(data: &Path) -> Result<Vec<Value>, CommandError> {
    let folder = data
        .parent()
        .ok_or_else(|| error("game_root"))?
        .join(".openscp/scmod");
    if !folder.try_exists().map_err(error)? {
        return Ok(Vec::new());
    }
    install::validate_directory(&folder)?;
    let mut out = vec![];
    let mut total = 0;
    for entry in fs::read_dir(folder).map_err(error)? {
        let file = entry.map_err(error)?.path();
        if file.extension().is_none_or(|v| v != "json") {
            continue;
        }
        total += fs::symlink_metadata(&file).map_err(error)?.len();
        if out.len() >= 4096 || total > 64 << 20 {
            return Err(error("inventory_limit"));
        }
        let row = json_file(&file, 4 << 20)?;
        let id = row["id"]
            .as_str()
            .ok_or_else(|| error("invalid_inventory_id"))?;
        if !scmod::manifest::validate_id(id)
            || installed_receipt(data, id) != file
            || row["format"] != "openscp.installed-scmod/1"
        {
            return Err(error("invalid_inventory_id"));
        }
        out.push(row);
    }
    Ok(out)
}

pub(in crate::distribution) fn read_inventory(
    directory: &Path,
) -> Result<Vec<InstalledMod>, CommandError> {
    let mut records: BTreeMap<_, _> = legacy_inventory(directory)?
        .into_iter()
        .map(|r| (r.id.clone(), r))
        .collect();
    for row in receipts(directory)? {
        let id = row["id"].as_str().unwrap();
        let digest = row["archiveSha256"]
            .as_str()
            .ok_or_else(|| error("invalid_inventory_hash"))?;
        scmod::Sha256Digest::try_from(digest.to_string()).map_err(error)?;
        let mut files = vec![];
        for file in row["files"]
            .as_array()
            .ok_or_else(|| error("invalid_inventory_files"))?
        {
            let path = Path::new(
                file["destination"]
                    .as_str()
                    .ok_or_else(|| error("invalid_inventory_filename"))?,
            );
            if file["target"] == "game-data" {
                if path.parent() != Some(directory) {
                    return Err(error("invalid_inventory_filename"));
                }
            } else if file["target"] != "save-family" || !path.is_absolute() {
                return Err(error("invalid_inventory_filename"));
            }
            let sha = file["sha256"]
                .as_str()
                .ok_or_else(|| error("invalid_inventory_hash"))?;
            scmod::Sha256Digest::try_from(sha.to_owned()).map_err(error)?;
            files.push(InstalledFile {
                name: path
                    .file_name()
                    .ok_or_else(|| error("invalid_inventory_filename"))?
                    .to_string_lossy()
                    .into_owned(),
                sha256: sha.to_owned(),
                size: file["size"].as_u64().unwrap_or_default(),
                present: plain(path),
            });
        }
        let mut existing = records
            .remove(id)
            .filter(|old| old.archive_sha256 == digest);
        records.insert(
            id.to_owned(),
            InstalledMod {
                id: id.to_owned(),
                directory: directory.to_string_lossy().into_owned(),
                archive_sha256: digest.to_owned(),
                version: row["version"].as_str().unwrap_or_default().into(),
                installed_at: existing.as_mut().and_then(|r| r.installed_at.take()),
                source_archive: existing.as_mut().and_then(|r| r.source_archive.take()),
                manifest: existing.and_then(|r| r.manifest),
                files,
            },
        );
    }
    Ok(records.into_values().collect())
}

pub(in crate::distribution) fn commit(
    root: &Path,
    data: &Path,
    sources: &BTreeMap<String, (PathBuf, Manifest)>,
    lock: &PackageLock,
) -> Result<(), CommandError> {
    let inventory = data.join(".openscp-installations.json");
    let mut previous = if inventory.try_exists().map_err(error)? {
        legacy_inventory(data)?;
        json_file(&inventory, 16 << 20)?
    } else {
        json!({})
    };
    let mut retired = BTreeMap::new();
    let mut changed = false;
    let mut owned = BTreeMap::new();
    for record in receipts(data)? {
        for file in record["files"]
            .as_array()
            .ok_or_else(|| error("invalid_inventory_files"))?
        {
            if file["target"] == "game-data" {
                let name = Path::new(
                    file["destination"]
                        .as_str()
                        .ok_or_else(|| error("invalid_inventory_filename"))?,
                )
                .file_name()
                .ok_or_else(|| error("invalid_inventory_filename"))?
                .to_string_lossy()
                .to_lowercase();
                owned.insert(name, record["id"].clone());
            }
        }
    }
    for (id, (source, m)) in sources {
        let hash = &lock
            .packages
            .get(id)
            .ok_or_else(|| error("archive_changed"))?
            .archive_sha256;
        let row = json_file(&installed_receipt(data, id), 4 << 20)?;
        if row["archiveSha256"] != *hash || row["id"] != *id {
            return Err(error("archive_changed"));
        }
        let mut plan = vec![];
        for f in row["files"]
            .as_array()
            .ok_or_else(|| error("invalid_inventory_files"))?
        {
            if f["target"] != "game-data" {
                continue;
            }
            let dest = Path::new(
                f["destination"]
                    .as_str()
                    .ok_or_else(|| error("invalid_inventory_filename"))?,
            );
            if dest.parent() != Some(data) || !plain(dest) {
                return Err(error("invalid_inventory_filename"));
            }
            let name = dest.file_name().unwrap().to_string_lossy();
            plan.push(json!({"source":dest,"name":name,"sha256":f["sha256"]}));
        }
        if plan.is_empty() {
            continue;
        }
        let legacy = install::legacy_packages_for_filter(
            root,
            data,
            id,
            &plan,
            m.extensions.get("org.openscp.picture-filters"),
        )?;
        for file in legacy
            .iter()
            .chain(previous[id]["files"].as_array().into_iter().flatten())
        {
            let name = file["name"]
                .as_str()
                .ok_or_else(|| error("invalid_inventory_filename"))?;
            if !owned.contains_key(&name.to_lowercase())
                && data.join(name).try_exists().map_err(error)?
            {
                retired.insert(name.to_owned(), file["sha256"].clone());
            }
        }
        for (owner, record) in previous
            .as_object()
            .ok_or_else(|| error("invalid_inventory"))?
        {
            if owner == id {
                continue;
            }
            for file in record["files"].as_array().into_iter().flatten() {
                let name = file["name"].as_str().unwrap_or_default();
                if plan.iter().any(|p| {
                    p["name"]
                        .as_str()
                        .is_some_and(|v| v.eq_ignore_ascii_case(name))
                }) || retired.contains_key(name)
                {
                    return Err(error("package_owned_by_other_project"));
                }
            }
        }
        let files = plan
            .iter()
            .map(|p| json!({"name":p["name"],"sha256":p["sha256"]}))
            .collect::<Vec<_>>();
        previous[id] = json!({"archive_sha256":hash,"manifest":m,"source_archive":source,
            "installed_at":crate::asset_build_m1::events::now_ms().to_string(),"files":files});
        changed = true;
    }
    if !changed {
        return Ok(());
    }
    let bytes = serde_json::to_vec(&previous).map_err(error)?;
    if bytes.len() > 16 << 20 || previous.as_object().unwrap().len() > 1000 {
        return Err(error("inventory_limit"));
    }
    if retired.is_empty() {
        crate::atomic_fs::write_atomic(&inventory, &bytes, true).map_err(error)
    } else {
        install::retire_legacy(data, &retired, &previous)
    }
}

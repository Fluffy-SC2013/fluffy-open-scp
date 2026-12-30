use super::*;
use scmod::{Manifest, OperationContext, manifest::Target};
use std::collections::BTreeSet;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivePreview {
    pub path: String,
    pub sha256: String,
    pub size: u64,
    pub manifest: Manifest,
    pub package_count: usize,
}
pub(super) fn source_path(path: &Path) -> Result<PathBuf, CommandError> {
    if !path.is_absolute()
        || !path
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|v| v.eq_ignore_ascii_case("scmod"))
    {
        return Err(error("scmod_file_required"));
    }
    install::validate_directory(
        path.parent()
            .ok_or_else(|| error("invalid_archive_parent"))?,
    )?;
    let meta = fs::symlink_metadata(path).map_err(error)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(error("linked_archive"));
        }
    }
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(error("invalid_archive_file"));
    }
    fs::canonicalize(path).map_err(error)
}
pub(super) fn inspect(path: &Path) -> Result<ArchivePreview, CommandError> {
    let path = source_path(path)?;
    let archive = scmod::verify(
        fs::File::open(&path).map_err(error)?,
        &managed::limits(),
        &OperationContext::default(),
    )
    .map_err(error)?;
    Ok(ArchivePreview {
        path: path.to_string_lossy().into_owned(),
        sha256: archive.report().archive_sha256.to_string(),
        size: archive.report().archive_bytes,
        package_count: archive
            .manifest()
            .files
            .iter()
            .filter(|f| f.target == Target::GameData)
            .count(),
        manifest: archive.manifest().clone(),
    })
}

pub(super) fn scan_folder(path: &Path) -> Result<Vec<String>, CommandError> {
    let root = install::validate_directory(path)?;
    let mut queue = vec![(root, 0)];
    let mut result = Vec::new();
    let mut budget = 5000usize;
    while let Some((folder, depth)) = queue.pop() {
        for entry in fs::read_dir(folder).map_err(error)? {
            if budget == 0 {
                return Err(error("scmod_folder_limit"));
            }
            budget -= 1;
            let entry = entry.map_err(error)?;
            let meta = fs::symlink_metadata(entry.path()).map_err(error)?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    continue;
                }
            }
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir()
                && depth < 4
                && !matches!(
                    entry.file_name().to_str(),
                    Some(".git" | "node_modules" | "target")
                )
            {
                queue.push((entry.path(), depth + 1));
            } else if meta.is_file()
                && entry
                    .path()
                    .extension()
                    .and_then(|v| v.to_str())
                    .is_some_and(|v| v.eq_ignore_ascii_case("scmod"))
            {
                result.push(entry.path().to_string_lossy().into_owned());
                if result.len() > 32 {
                    return Err(error("scmod_batch_limit"));
                }
            }
        }
    }
    result.sort();
    Ok(result)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledFile {
    pub name: String,
    pub sha256: String,
    pub size: u64,
    pub present: bool,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledMod {
    pub version: String,
    pub id: String,
    pub directory: String,
    pub archive_sha256: String,
    pub installed_at: Option<String>,
    pub source_archive: Option<String>,
    pub manifest: Option<Manifest>,
    pub files: Vec<InstalledFile>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryOverview {
    pub directory: String,
    pub installed: Vec<InstalledMod>,
    pub warnings: Vec<String>,
}

fn legacy_inventory(directory: &Path) -> Result<Vec<InstalledMod>, CommandError> {
    let file = directory.join(".openscp-installations.json");
    if !file.exists() {
        return Ok(vec![]);
    }
    let meta = fs::symlink_metadata(&file).map_err(error)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(error("linked_inventory"));
        }
    }
    if meta.file_type().is_symlink() || meta.len() > 16 << 20 {
        return Err(error("invalid_inventory"));
    }
    let records: Value = serde_json::from_slice(&fs::read(file).map_err(error)?).map_err(error)?;
    let records = records
        .as_object()
        .ok_or_else(|| error("invalid_inventory"))?;
    if records.len() > 1000 {
        return Err(error("inventory_limit"));
    }
    let mut result = Vec::new();
    for (id, record) in records {
        if !scmod::manifest::validate_id(id) {
            return Err(error("invalid_inventory_id"));
        }
        let entries = record["files"]
            .as_array()
            .ok_or_else(|| error("invalid_inventory_files"))?;
        if entries.len() > 10000 {
            return Err(error("inventory_limit"));
        }
        let mut files = Vec::new();
        for entry in entries {
            let name = entry["name"]
                .as_str()
                .ok_or_else(|| error("invalid_inventory_filename"))?;
            scmod::validate_path(name).map_err(error)?;
            if name.contains('/') || !name.ends_with(".package") {
                return Err(error("invalid_inventory_filename"));
            }
            let hash = entry["sha256"]
                .as_str()
                .ok_or_else(|| error("invalid_inventory_hash"))?;
            scmod::Sha256Digest::try_from(hash.to_owned()).map_err(error)?;
            let meta = fs::symlink_metadata(directory.join(name)).ok();
            let present = meta
                .as_ref()
                .is_some_and(|m| m.is_file() && !m.file_type().is_symlink());
            files.push(InstalledFile {
                name: name.into(),
                sha256: hash.into(),
                size: meta.map(|m| m.len()).unwrap_or(0),
                present,
            });
        }
        let manifest = record
            .get("manifest")
            .filter(|v| !v.is_null())
            .map(|v| serde_json::from_value::<Manifest>(v.clone()).map_err(error))
            .transpose()?;
        if let Some(manifest) = &manifest {
            manifest.validate(&managed::limits()).map_err(error)?;
            if manifest.id != *id {
                return Err(error("inventory_identity_mismatch"));
            }
        }
        result.push(InstalledMod {
            version: manifest
                .as_ref()
                .map(|m| m.version.clone())
                .unwrap_or_default(),
            id: id.clone(),
            directory: directory.to_string_lossy().into_owned(),
            archive_sha256: record["archive_sha256"].as_str().unwrap_or("").into(),
            installed_at: record["installed_at"].as_str().map(str::to_owned),
            source_archive: record["source_archive"].as_str().map(str::to_owned),
            manifest,
            files,
        });
    }
    Ok(result)
}

#[path = "receipts.rs"]
mod receipts;
pub(super) use receipts::{commit, read_inventory};

pub(super) fn overview(store: &sc_store::Store) -> Result<LibraryOverview, CommandError> {
    let directory = store
        .app_settings()
        .map_err(CommandError::from)?
        .and_then(|s| s.game_data_path)
        .unwrap_or_default();
    let mut locations = BTreeSet::new();
    if !directory.is_empty() {
        locations.insert(directory.clone());
    }
    for project in store.mod_project_list().map_err(CommandError::from)? {
        if let Ok(root) = crate::workspace::code_root(store, &project.rel_path)
            && let Ok((manifest, _)) = read_manifest(&root)
            && let Some(path) = manifest
                .pointer("/distribution/deployment_directory")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
        {
            locations.insert(path.into());
        }
    }
    let mut installed = Vec::new();
    let mut warnings = Vec::new();
    let mut seen = BTreeSet::new();
    for location in locations {
        match install::validate_directory(Path::new(&location)).and_then(|p| {
            if !seen.insert(p.clone()) {
                return Ok(vec![]);
            }
            read_inventory(&p)
        }) {
            Ok(records) => installed.extend(records),
            Err(e) => warnings.push(format!("{location}: {}", e.message)),
        }
    }
    installed.sort_by(|a, b| a.id.cmp(&b.id).then(a.directory.cmp(&b.directory)));
    Ok(LibraryOverview {
        directory,
        installed,
        warnings,
    })
}

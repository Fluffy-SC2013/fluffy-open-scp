//! One manifest-driven installation path for native resources and save families.
use crate::{
    Backup, InstallPlan, backup, check_file, digest, error, native_install_name, prepare, transaction,
};
use scmod::{
    Limits, OperationContext,
    manifest::{Manifest, SavePolicy, Target},
};
use serde::Serialize;
#[path = "archive_update.rs"]
mod lifecycle;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub struct Targets {
    pub game_data: PathBuf,
    pub saves: PathBuf,
    /// Explicit selected save identities for destructive save-update operations.
    pub updates: BTreeMap<String, SaveUpdateTarget>,
}
pub struct SaveUpdateTarget {
    pub directory: PathBuf,
    pub region_id: String,
    pub city_id: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct InstalledFile {
    pub archive_path: String,
    pub destination: PathBuf,
    pub sha256: String,
    pub size: u64,
    pub target: Target,
}
pub struct ArchivePlan {
    pub manifest: Manifest,
    pub archive_sha256: String,
    pub files: Vec<InstalledFile>,
    capabilities: InstallPlan,
    staged: Vec<PathBuf>,
    backups: Vec<Backup>,
    update_guards: Vec<(PathBuf, String)>,
    obsolete: Vec<(PathBuf, Vec<u8>)>,
    lifecycle: lifecycle::PreparedUpdate,
}
impl ArchivePlan {
    /// Planned event; dispatch externally only after installation returns Ok.
    pub fn event(&self) -> &scmod::update::ModInstallEvent {
        &self.lifecycle.event
    }

    pub fn runtime(&self) -> &serde_json::Value {
        &self.capabilities.runtime
    }
    pub fn shared_ui(&self) -> &serde_json::Value {
        &self.capabilities.ui
    }
}
pub fn installed_receipt(game_data: &Path, id: &str) -> PathBuf {
    game_data
        .parent()
        .unwrap_or(game_data)
        .join(".openscp/scmod")
        .join(format!("{}.json", digest(id.as_bytes())))
}
pub fn is_installed(game_data: &Path, id: &str, archive_sha256: &str) -> bool {
    let path = installed_receipt(game_data, id);
    if check_file(&path).is_err() || fs::metadata(&path).map_or(true, |m| m.len() > 4 << 20) {
        return false;
    }
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|record| {
            record["format"] == "openscp.installed-scmod/1"
                && record["id"] == id
                && record["archiveSha256"] == archive_sha256
                && record["files"].as_array().is_some_and(|files| {
                    files.iter().all(|file| {
                        file["destination"].as_str().is_some_and(|p| {
                            check_file(Path::new(p)).is_ok()
                                && fs::read(p).is_ok_and(|bytes| file["sha256"] == digest(&bytes))
                        })
                    })
                })
        })
}
fn safe_destination(root: &Path, path: &Path) -> Result<(), String> {
    if !path.starts_with(root) || path == root {
        return Err("Invalid installation destination".into());
    }
    for parent in path.ancestors() {
        check_file(parent)?;
        if parent == root {
            return Ok(());
        }
    }
    Err("Invalid installation root".into())
}
/// Stable whole-family fingerprint: sorted slash-separated relative names and byte hashes.
pub fn save_fingerprint(directory: &Path) -> Result<String, String> {
    fn walk(root: &Path, path: &Path, rows: &mut Vec<(String, String)>) -> Result<(), String> {
        if path.strip_prefix(root).map_err(error)?.components().count() > 32 || rows.len() > 4096 {
            return Err("Save fingerprint limits exceeded".into());
        }
        check_file(path)?;
        for entry in fs::read_dir(path).map_err(error)? {
            let entry = entry.map_err(error)?;
            let path = entry.path();
            check_file(&path)?;
            if path.is_dir() {
                walk(root, &path, rows)?;
            } else if path.is_file() {
                if fs::metadata(&path).map_err(error)?.len() > 128 << 20 {
                    return Err("Save member exceeds fingerprint limit".into());
                }
                rows.push((
                    path.strip_prefix(root)
                        .map_err(error)?
                        .to_string_lossy()
                        .replace('\\', "/"),
                    digest(&fs::read(path).map_err(error)?),
                ));
            } else {
                return Err("Unsupported save member".into());
            }
        }
        Ok(())
    }
    let mut rows = Vec::new();
    walk(directory, directory, &mut rows)?;
    rows.sort();
    Ok(digest(&serde_json::to_vec(&rows).map_err(error)?))
}
/// Archive verification and all target preflight precede any destination writes.
/// Content kinds are descriptive: routing uses each file's target contract.
pub fn prepare_archive(
    archive: &Path,
    targets: &Targets,
    staging: &Path,
    limits: &Limits,
    context: &OperationContext,
) -> Result<ArchivePlan, String> {
    prepare_archive_graph(archive, targets, staging, limits, context, false)
}

// Only the manager may substitute a fully verified final dependency graph.
pub(crate) fn prepare_archive_graph(
    archive: &Path, targets: &Targets, staging: &Path, limits: &Limits,
    context: &OperationContext, resolved: bool,
) -> Result<ArchivePlan, String> {
    let mut archive =
        scmod::verify(fs::File::open(archive).map_err(error)?, limits, context).map_err(error)?;
    let manifest = archive.manifest().clone();
    // Installers never compile runtime dependencies. Old runtime-bearing exports must be rebuilt.
    if !manifest.extensions.contains_key(crate::bundled::EXTENSION)
        && manifest.runtime.requires.iter().any(|r| matches!(r.id.as_str(), crate::map_runtime::EXTENSION | crate::map_ui::EXTENSION | crate::panel::EXTENSION)) {
        return Err("mapEditor.runtimeBundleRequired".into());
    }

    if !manifest.extensions.contains_key(crate::bundled::EXTENSION) {
        crate::native_8k::validate(&manifest, &[])?;
    }
    let hash = archive.report().archive_sha256.as_str().to_owned();
    fs::create_dir_all(staging).map_err(error)?;
    let game = targets.game_data.canonicalize().map_err(error)?;
    let lifecycle = lifecycle::prepare(&game, &manifest, &hash, limits, resolved)?;
    if !resolved {
    for required in &manifest.runtime.requires {
        let version = if let Some(version) = crate::capability_version(&required.id) {
            version.to_owned()
        } else {
            let path = installed_receipt(&game, &required.id);
            check_file(&path)?;
            if !path.is_file() {
                return Err(format!("dependency_missing: {}", required.id));
            }
            let record: serde_json::Value =
                serde_json::from_slice(&fs::read(path).map_err(error)?).map_err(error)?;
            let members = record["files"]
                .as_array()
                .ok_or("Invalid dependency receipt")?;
            for member in members {
                let path = Path::new(
                    member["destination"]
                        .as_str()
                        .ok_or("Invalid dependency file")?,
                );
                check_file(path)?;
                if member["sha256"] != digest(&fs::read(path).map_err(error)?) {
                    return Err("dependency_bytes_changed".into());
                }
            }
            record["version"]
                .as_str()
                .ok_or("Missing dependency version")?
                .to_owned()
        };
        if !scmod::VersionRange::parse(&required.version)
            .map_err(error)?
            .matches(&semver::Version::parse(&version).map_err(error)?)
        {
            return Err(format!("dependency_version_mismatch: {}", required.id));
        }
    }
    for optional in &manifest.runtime.optional {
        let path = installed_receipt(&game, &optional.id);
        if path.is_file() {
            let record: serde_json::Value =
                serde_json::from_slice(&fs::read(path).map_err(error)?).map_err(error)?;
            if !scmod::VersionRange::parse(&optional.version)
                .map_err(error)?
                .matches(
                    &semver::Version::parse(
                        record["version"]
                            .as_str()
                            .ok_or("Missing dependency version")?,
                    )
                    .map_err(error)?,
                )
            {
                return Err(format!(
                    "optional_dependency_version_mismatch: {}",
                    optional.id
                ));
            }
        }
    }
    }
    let saves = if manifest.save_families.is_empty() {
        targets.saves.clone()
    } else {
        targets.saves.canonicalize().map_err(error)?
    };
    let mut families = BTreeMap::new();
    let mut update_guards = Vec::new();
    for family in &manifest.save_families {
        let destination = match family.install_policy {
            SavePolicy::NewSaveImport => saves.join(format!(
                "OpenSCP_{}_{}",
                &hash[..16],
                &digest(family.family_id.as_bytes())[..8]
            )),
            SavePolicy::SaveUpdate => {
                let selected = targets
                    .updates
                    .get(&family.family_id)
                    .ok_or("save_update_target_required")?;
                if Some(&selected.region_id) != family.region_id.as_ref()
                    || Some(&selected.city_id) != family.city_id.as_ref()
                {
                    return Err("save_update_identity_mismatch".into());
                }
                let path = selected.directory.canonicalize().map_err(error)?;
                safe_destination(&saves, &path)?;
                if family.baseline_sha256.as_ref().map(|v| v.as_str())
                    != Some(save_fingerprint(&path)?.as_str())
                {
                    return Err("save_update_baseline_mismatch".into());
                }
                update_guards.push((path.clone(), save_fingerprint(&path)?));
                path
            }
        };
        safe_destination(&saves, &destination)?;
        if family.install_policy == SavePolicy::NewSaveImport && destination.exists() {
            return Err("save_import_destination_exists".into());
        }
        families.insert(family.family_id.clone(), destination);
    }
    let mut files = Vec::new();
    let mut staged = Vec::new();
    let mut backups = Vec::new();
    let mut native = Vec::new();
    for file in manifest.files.iter().filter(|f| f.target != Target::None) {
        let destination = match file.target {
            Target::GameData => game.join(native_install_name(file, &manifest.extensions)?),
            Target::SaveFamily => {
                let family = file.family_id.as_ref().ok_or("Missing save family")?;
                let prefix = format!("payload/saves/{family}/");
                families.get(family).ok_or("Missing save target")?.join(
                    file.path
                        .strip_prefix(&prefix)
                        .ok_or("Invalid save member")?,
                )
            }
            Target::None => unreachable!(),
        };
        safe_destination(
            if file.target == Target::GameData {
                &game
            } else {
                &saves
            },
            &destination,
        )?;
        if files
            .iter()
            .any(|f: &InstalledFile| f.destination == destination)
        {
            return Err("Duplicate installation destination".into());
        }
        let source = staging.join(format!("archive-payload-{}", files.len()));
        let mut output = fs::File::create(&source).map_err(error)?;
        archive
            .copy_file(&file.path, &mut output, context)
            .map_err(error)?;
        output.sync_all().map_err(error)?;
        drop(output);
        if file.kind == scmod::manifest::FileKind::Egb {
            sc_save::Save::parse(&fs::read(&source).map_err(error)?, Default::default())
                .map_err(error)?
                .inspect()
                .map_err(error)?;
        }
        let previous = if destination.is_file() {
            Some(digest(&fs::read(&destination).map_err(error)?))
        } else {
            None
        };
        if file.target == Target::GameData
            && previous
                .as_deref()
                .is_some_and(|h| h != file.sha256.as_str())
        {
            return Err("Native destination already owned by different bytes".into());
        }
        backups.push(backup(
            destination.clone(),
            previous.as_deref(),
            file.sha256.as_str(),
        )?);
        if file.target == Target::GameData {
            native.push(serde_json::json!({"source":source}));
        }
        files.push(InstalledFile {
            archive_path: file.path.clone(),
            destination,
            sha256: file.sha256.as_str().into(),
            size: file.size,
            target: file.target,
        });
        staged.push(source);
    }
    let capabilities = if let Some(bundle)=manifest.extensions.get(crate::bundled::EXTENSION) {
        let mut cities=vec![];
        for file in &native {cities.extend(crate::map_runtime::cities(Path::new(file["source"].as_str().ok_or("Missing native source")?))?);}
        cities.sort();cities.dedup();
        crate::native_8k::validate(&manifest,&cities)?;
        // Geometry alone is not an executable dependency. Validate EXE requirements
        // only when an archive explicitly declares that optional runtime contract.
        if let Some(declared) = manifest.extensions.get(crate::map_runtime::EXTENSION) {
            if declared != &serde_json::to_value(&cities).map_err(error)? {
                return Err("mapEditor.runtimeContractInvalid".into());
            }
            for city in cities {
                if city.width != 8192 || city.height != 8192 {
                    return Err("mapEditor.runtimeSizeUnsupported".into());
                }
                if !bundle["runtime"]["environments"].as_array().is_some_and(|envs| envs.contains(&serde_json::json!(city.environment))) {
                    return Err("mapEditor.runtimeContractInvalid".into());
                }
            }
        } else if !bundle["runtime"].is_null() {
            return Err("Undeclared executable runtime".into());
        }

        for file in manifest.files.iter().filter(|f|f.role=="bundled-runtime") {
            let path=staging.join(&file.path);
            if !file.path.starts_with("payload/runtime/") {return Err("Invalid bundled runtime path".into());}
            fs::create_dir_all(path.parent().ok_or("Missing runtime parent")?).map_err(error)?;
            let mut output=fs::File::create(path).map_err(error)?;
            archive.copy_file(&file.path,&mut output,context).map_err(error)?;
            output.sync_all().map_err(error)?;
        }
        if let Some(cards) = manifest.extensions.get(crate::map_ui::EXTENSION) {
            crate::map_ui::install(bundle, &native, cards, &game, staging)?
        } else {
            crate::bundled::prepare(bundle,&game,staging)?
        }
    } else { prepare(&native, &manifest.extensions, &game, staging)? };
    if manifest.extensions.contains_key(crate::native_8k::EXTENSION) {
        let root = game.parent().ok_or("Missing game root")?;
        for (member, relative) in crate::native_8k::MEMBERS {
            let destination = root.join(relative);
            safe_destination(root, &destination)?;
            let mut source = staging.join(member);
            let mut bytes = fs::read(&source).map_err(error)?;
            let expected = manifest.files.iter().find(|f| f.path == member).ok_or("Missing native 8K member")?;
            if digest(&bytes) != expected.sha256.as_str() {
                return Err("Native 8K staging changed".into());
            }
            let previous = if destination.exists() {
                let old = fs::read(&destination).map_err(error)?;
                if old != bytes {
                    if member == crate::native_8k::DLL {
                        match (digest(&old).as_str(), digest(&bytes).as_str()) {
                            (crate::native_8k::SINGLE_MAP_SHA256, crate::native_8k::DLL_SHA256) => (),
                            (crate::native_8k::DLL_SHA256, crate::native_8k::SINGLE_MAP_SHA256) => bytes = old.clone(),
                            _ => return Err("Existing SimCity/d3d9.dll belongs to a different runtime".into()),
                        }
                    } else {
                        bytes = crate::native_8k::switch_config(&old, &bytes)?;
                    }
                    source = staging.join(if member == crate::native_8k::DLL { "native-8k-local.dll" } else { "native-8k-local.ini" });
                    let mut output = fs::OpenOptions::new().write(true).create_new(true).open(&source).map_err(error)?;
                    std::io::Write::write_all(&mut output, &bytes).map_err(error)?;
                }
                Some(digest(&old))
            } else { None };
            let sha256 = digest(&bytes);
            backups.push(backup(destination.clone(), previous.as_deref(), &sha256)?);
            staged.push(source);
            files.push(InstalledFile { archive_path: member.into(), destination, sha256,
                size: bytes.len() as u64, target: Target::None });
        }
    }
    let receipt = installed_receipt(&game, &manifest.id);
    let mut obsolete = Vec::new();
    if let Some(previous) = &lifecycle.previous {
        for file in previous["files"]
            .as_array()
            .ok_or("Invalid installation receipt")?
        {
            if file["target"] != "game-data" {
                continue;
            }
            let path = PathBuf::from(
                file["destination"]
                    .as_str()
                    .ok_or("Missing installed path")?,
            );
            safe_destination(&game, &path)?;
            if files.iter().any(|f| f.destination == path) || lifecycle.shared_native.contains(&path) {
                continue;
            }
            let bytes = fs::read(&path).map_err(error)?;
            if file["sha256"] != digest(&bytes) {
                return Err("Installed package changed".into());
            }
            obsolete.push((path, bytes));
        }
    }
    let bytes=serde_json::to_vec_pretty(&serde_json::json!({"format":"openscp.installed-scmod/1","id":manifest.id,"version":manifest.version,"runtime":manifest.runtime,"archiveSha256":hash,"revision":lifecycle.event.current,"files":files})).map_err(error)?;
    let source = staging.join("installation-receipt.json");
    fs::write(&source, &bytes).map_err(error)?;
    safe_destination(game.parent().ok_or("Missing game root")?, &receipt)?;
    let previous = if receipt.is_file() {
        Some(digest(&fs::read(&receipt).map_err(error)?))
    } else {
        None
    };
    backups.push(backup(receipt, previous.as_deref(), &digest(&bytes))?);
    staged.push(source);
    Ok(ArchivePlan {
        manifest,
        archive_sha256: hash,
        files,
        capabilities,
        staged,
        backups,
        update_guards,
        obsolete,
        lifecycle,
    })
}
/// Includes native files, all save members, runtime/UI support and host inventory in one rollback boundary.
pub fn install_archive<T>(
    plan: &ArchivePlan,
    staging: &Path,
    commit: impl FnOnce(&[InstalledFile]) -> Result<T, String>,
) -> Result<T, String> {
    plan.lifecycle.revalidate()?;
    for (directory, expected) in &plan.update_guards {
        if save_fingerprint(directory)? != *expected {
            return Err("save_update_baseline_mismatch".into());
        }
    }
    for (path, expected) in &plan.obsolete {
        check_file(path)?;
        if fs::read(path).map_err(error)? != *expected {
            return Err("Installed package changed".into());
        }
    }
    // Revalidate every preimage before any write, including the staged payloads.
    for (index, row) in plan.backups.iter().enumerate() {
        for parent in row.path.ancestors() {
            check_file(parent)?;
        }
        let current = if row.path.is_file() {
            Some(fs::read(&row.path).map_err(error)?)
        } else {
            None
        };
        if current != row.original
            || digest(&fs::read(&plan.staged[index]).map_err(error)?) != row.applied
        {
            return Err("Installation input changed".into());
        }
    }
    let mut created_directories = Vec::new();
    let result = transaction(&plan.capabilities, staging, || {
        for (path, bytes) in &plan.obsolete {
            crate::runtime_native::archive_package(path, bytes)?;
            fs::remove_file(path).map_err(error)?;
        }
        for (index, row) in plan.backups.iter().enumerate() {
            let parent = row.path.parent().ok_or("Missing destination parent")?;
            let mut missing = parent
                .ancestors()
                .take_while(|p| !p.exists())
                .map(Path::to_owned)
                .collect::<Vec<_>>();
            missing.reverse();
            for path in missing {
                fs::create_dir(&path).map_err(error)?;
                created_directories.push(path);
            }
            crate::write_atomic(
                &row.path,
                &fs::read(&plan.staged[index]).map_err(error)?,
                row.original.is_some(),
            )?;
        }
        for file in plan.files.iter().filter(|f| f.target == Target::GameData) {
            crate::runtime_native::record_deploy(
                &file.destination,
                &file.sha256,
                &plan.manifest.id,
            )?;
        }
        commit(&plan.files)
    });
    if let Err(reason) = &result {
        let files = InstallPlan {
            runtime: serde_json::Value::Null,
            ui: serde_json::Value::Null,
            backups: plan
                .backups
                .iter()
                .map(|b| Backup {
                    path: b.path.clone(),
                    original: b.original.clone(),
                    applied: b.applied.clone(),
                })
                .collect(),
            receipt: None,
            game_root: plan.capabilities.game_root.clone(),
        };
        if let Err(restore) = crate::rollback(&files) {
            return Err(format!("{reason}; payload rollback failed: {restore}"));
        }
        for (path, bytes) in &plan.obsolete {
            if !path.exists() {
                crate::write_atomic(path, bytes, false)?;
            } else if fs::read(path).map_err(error)? != *bytes {
                return Err(format!(
                    "{reason}; obsolete package changed during rollback"
                ));
            }
        }
        for path in created_directories.iter().rev() {
            let _ = fs::remove_dir(path);
        }
    }
    result
}

/// The callback receives the shared install/update event inside the existing
/// rollback boundary. Publish notifications only after this returns Ok.
pub fn install_archive_with_event<T>(
    plan: &ArchivePlan,
    staging: &Path,
    commit: impl FnOnce(&scmod::update::ModInstallEvent, &[InstalledFile]) -> Result<T, String>,
) -> Result<T, String> {
    install_archive(plan, staging, |files| commit(plan.event(), files))
}

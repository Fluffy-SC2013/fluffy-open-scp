//! One manifest-driven installation path for native resources and save families.
use crate::{
    Backup, InstallPlan, backup, check_file, digest, error, native_install_name, transaction,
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
    prepared_staging: PathBuf,
    seal: String,
    security: crate::security::SecurityReport,
}
impl ArchivePlan {
    pub fn security(&self) -> &crate::security::SecurityReport { &self.security }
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
    crate::security::receipt(game_data, id)
        .is_ok_and(|record| record["archiveSha256"] == archive_sha256)
}

fn safe_destination(root: &Path, path: &Path) -> Result<(), String> {
    crate::security::destination(root, path)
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
    prepare_archive_graph(archive, targets, staging, limits, context, false, &[], &Default::default())
}

// Only the manager may substitute a fully verified final dependency graph.
pub(crate) fn prepare_archive_graph(
    archive: &Path, targets: &Targets, staging: &Path, limits: &Limits,
    context: &OperationContext, resolved: bool, providers: &[(PathBuf,String)],
    releases: &crate::native_8k::RuntimeCatalog,
) -> Result<ArchivePlan, String> {
    let mut archive =
        scmod::verify(fs::File::open(archive).map_err(error)?, limits, context).map_err(error)?;
    let manifest = archive.manifest().clone();
    let security = crate::security::inspect(&manifest, archive.report().archive_sha256.as_str())?;
    if !manifest.extensions.contains_key(crate::bundled::EXTENSION) {
        crate::native_8k::validate(&manifest, &[])?;
    }
    let hash = archive.report().archive_sha256.as_str().to_owned();
    let prepared_staging = crate::security::staging(staging)?;
    let staging = prepared_staging.as_path();
    crate::security::no_links(&targets.game_data)?;
    crate::security::no_links(&targets.saves)?;
    let game = targets.game_data.canonicalize().map_err(error)?;
    let lifecycle = lifecycle::prepare(&game, &manifest, &hash, limits, resolved)?;
    if !resolved {
    for required in &manifest.runtime.requires {
        let version = if let Some(version) = crate::capability_version(&required.id) {
            version.to_owned()
        } else {
            let path = installed_receipt(&game, &required.id);
            if !path.exists() { return Err(format!("dependency_missing: {}", required.id)); }
            let record = crate::security::receipt(&game, &required.id)?;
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
            let record = crate::security::receipt(&game, &optional.id)?;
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
        if file.target == Target::SaveFamily { crate::security::save_bytes(&source)?; }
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
    // Only a required capability can select a provider. The native 8K contract
    // is also explicitly declared by pre-1.0 exporters as an extension.
    let requires = |id: &str| manifest.runtime.requires.iter().any(|r| r.id == id);
    let panel = requires(crate::panel::EXTENSION);
    let mut selected = BTreeMap::new();
    for id in [crate::map_ui::EXTENSION, crate::map_runtime::EXTENSION] {
        if requires(id) {
            let contract = manifest.extensions.get(id)
                .ok_or_else(|| format!("Missing declared capability contract: {id}"))?;
            selected.insert(id.to_owned(), contract.clone());
        }
    }
    let mut bundle = manifest.extensions.get(crate::bundled::EXTENSION).cloned();
    let panel_target = game.join(crate::panel::PROVIDER);
    let mut reused = None;
    let mut needs_bindings = false;
    if panel {
        safe_destination(&game, &panel_target)?;
        let bindings = crate::panel::bindings(&native)?;
        needs_bindings = !bindings.is_empty();
        let candidate = bundle.as_ref().and_then(crate::bundled::panel_candidate);
        if panel_target.is_file() {
            let hash = digest(&fs::read(&panel_target).map_err(error)?);
            if candidate.is_some_and(|row| row["sha256"] == hash)
                || crate::panel::satisfies(&panel_target, &bindings).is_ok()
            {
                reused = Some(backup(panel_target.clone(), Some(&hash), &hash)?);
            }
        } else if candidate.is_none() && !providers.is_empty() {
            for (path, expected) in providers {
                if expected == &hash { continue; }
                let Ok(row) = crate::bundled::extract_panel(path, expected, staging, limits, context, &bindings) else {
                    continue;
                };
                let bundle = bundle.get_or_insert_with(|| serde_json::json!({"version":1,"runtime":null,"ui":[]}));
                if bundle["ui"].is_null() {
                    bundle["ui"] = serde_json::json!([]);
                }
                bundle["ui"].as_array_mut().ok_or("Invalid UI plan")?.push(row);
                break;
            }
        }
    }
    let panel_needed = panel && reused.is_none();
    let mut capabilities = if let Some(bundle) = &bundle {
        let mut cities=vec![];
        if selected.contains_key(crate::map_runtime::EXTENSION)
            || manifest.extensions.contains_key(crate::native_8k::EXTENSION)
        {
            for file in &native {
                let path = file["source"].as_str().ok_or("Missing native source")?;
                cities.extend(crate::map_runtime::cities(Path::new(path))?);
            }
        }
        cities.sort();cities.dedup();
        crate::native_8k::validate_with(&manifest,&cities,releases)?;
        // Geometry alone is not an executable dependency. Validate EXE requirements
        // only when an archive explicitly declares that optional runtime contract.
        if let Some(declared) = selected.get(crate::map_runtime::EXTENSION) {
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

        // Extract only demanded members. A reused dependency never needs
        // another copy of its candidate, even in the staging directory.
        let mut members = std::collections::BTreeSet::new();
        let map_pair = selected.contains_key(crate::map_ui::EXTENSION)
            && bundle["ui"].as_array().is_some_and(|rows| rows.len() == 2);
        for row in bundle["ui"].as_array().into_iter().flatten() {
            let needed = match row["name"].as_str().and_then(crate::bundled::ui_capability) {
                Some(crate::panel::EXTENSION) => panel_needed,
                Some(crate::map_ui::EXTENSION) => selected.contains_key(crate::map_ui::EXTENSION)
                    && !game.join("000_LauncherTweak.package").is_file(),
                _ => false,
            };
            if needed || map_pair {
                members.insert(row["candidate"].as_str().ok_or("Missing UI member")?);
            }
        }
        if !bundle["runtime"].is_null() {
            for key in ["candidate", "baselineCandidate"] {
                members.insert(bundle["runtime"][key].as_str().ok_or("Missing runtime member")?);
            }
        }
        if manifest.extensions.contains_key(crate::native_8k::EXTENSION) {
            members.insert(crate::native_8k::CONFIG);
            members.insert(crate::native_8k::DLL);
        }
        for file in manifest.files.iter().filter(|f|f.role=="bundled-runtime" && members.contains(f.path.as_str())) {
            let path=staging.join(&file.path);
            if !file.path.starts_with("payload/runtime/") {return Err("Invalid bundled runtime path".into());}
            fs::create_dir_all(path.parent().ok_or("Missing runtime parent")?).map_err(error)?;
            let mut output=fs::File::create(path).map_err(error)?;
            archive.copy_file(&file.path,&mut output,context).map_err(error)?;
            output.sync_all().map_err(error)?;
        }
        crate::bundled::prepare_archive(bundle, &native, &selected, panel_needed, &game, staging)?
    } else { crate::prepare_selected(&native, &selected, &game, staging, panel_needed, false)? };
    if let Some(guard) = reused {
        capabilities.backups.push(guard);
    } else if needs_bindings && !capabilities.ui.as_array().is_some_and(|rows|
        rows.iter().any(|row| row["name"] == crate::panel::PROVIDER))
    {
        return Err(format!("dependency_missing: {}", crate::panel::EXTENSION));
    }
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
                let old_hash = digest(&old);
                if old != bytes {
                    let mut restage = true;
                    if member == crate::native_8k::DLL {
                        let incoming_hash = digest(&bytes);
                        if releases.chain_backend(&old_hash, &incoming_hash)
                            && crate::native_8k::is_external_x86_d3d9_dll(&old)
                        {
                            // Atomically preserve a valid third-party x86 D3D9 wrapper (such as
                            // dgVoodoo2 or DXVK) as OpenSCP-d3d9-backend.dll before replacing
                            // SimCity/d3d9.dll with the chaining R12+ OpenSCP proxy.
                            let backend_dest = root.join(crate::native_8k::BACKEND_DLL);
                            safe_destination(root, &backend_dest)?;
                            let previous_backend = if backend_dest.exists() {
                                if !backend_dest.is_file() {
                                    return Err("Existing OpenSCP-d3d9-backend.dll is not a file".into());
                                }
                                Some(digest(&fs::read(&backend_dest).map_err(error)?))
                            } else {
                                None
                            };
                            let backend_source = staging.join("native-8k-backend.dll");
                            let mut out = fs::OpenOptions::new()
                                .write(true)
                                .create_new(true)
                                .open(&backend_source)
                                .map_err(error)?;
                            std::io::Write::write_all(&mut out, &old).map_err(error)?;
                            backups.push(backup(
                                backend_dest,
                                previous_backend.as_deref(),
                                &old_hash,
                            )?);
                            staged.push(backend_source);
                            restage = false;
                        } else if releases.keep_installed(&old_hash, &incoming_hash)? {
                            bytes = old.clone();
                        }
                    } else {
                        bytes = crate::native_8k::switch_config(&old, &bytes)?;
                    }
                    if restage {
                        source = staging.join(if member == crate::native_8k::DLL {
                            "native-8k-local.dll"
                        } else {
                            "native-8k-local.ini"
                        });
                        let mut output = fs::OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(&source)
                            .map_err(error)?;
                        std::io::Write::write_all(&mut output, &bytes).map_err(error)?;
                    }
                }
                Some(old_hash)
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
    // Shared members participate in staging, rollback and the deployment
    // callback. Persist only a capability reference, never a per-map byte pin.
    let owned: Vec<_> = files.iter().filter(|f| f.target != Target::None).collect();
    let mut record = serde_json::json!({
        "format":"openscp.installed-scmod/1", "id":manifest.id, "version":manifest.version,
        "runtime":manifest.runtime, "security":&security, "archiveSha256":hash,
        "revision":lifecycle.event.current, "files":owned
    });
    if owned.len() != files.len() {
        record["sharedCapabilities"] = serde_json::json!([crate::native_8k::EXTENSION]);
    }
    let bytes = serde_json::to_vec_pretty(&record).map_err(error)?;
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
    let seal = plan_seal(&manifest, &hash, &files)?;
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
        prepared_staging,
        seal,
        security,
    })
}
/// Includes native files, all save members, runtime/UI support and host inventory in one rollback boundary.
pub fn install_archive<T>(
    plan: &ArchivePlan,
    _staging: &Path,
    commit: impl FnOnce(&[InstalledFile]) -> Result<T, String>,
) -> Result<T, String> {
    if plan.seal != plan_seal(&plan.manifest, &plan.archive_sha256, &plan.files)? { return Err("security_plan_changed".into()); }
    let staging = plan.prepared_staging.as_path();
    crate::security::no_links(staging)?;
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
            let bytes = fs::read(&plan.staged[index]).map_err(error)?;
            if digest(&bytes) != row.applied { return Err("Installation input changed".into()); }
            if row.original.as_deref() != Some(bytes.as_slice()) {
                crate::write_atomic(&row.path, &bytes, row.original.is_some())?;
            }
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

fn plan_seal(manifest: &Manifest, hash: &str, files: &[InstalledFile]) -> Result<String,String> {
    Ok(digest(&serde_json::to_vec(&(manifest, hash, files)).map_err(error)?))
}

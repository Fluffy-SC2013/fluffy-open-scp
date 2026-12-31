//! Shared SDK installation capabilities. Hosts own target selection, package
//! deployment and inventory; this crate derives and applies native map support.
//! Migrated from OpenSCP distribution/map_runtime.rs and map_ui.rs without
//! changing the verified executable gates, card merge rules or archive ledger.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
pub mod archive_install;
pub mod manager;
pub mod security;
mod identity;
pub mod map_runtime;
pub mod map_ui;
mod region_totals;
pub mod panel;
pub mod runtime_contract;
mod runtime_native;
pub mod bundled;
pub mod native_8k;
fn error(reason: impl std::fmt::Display) -> String {
    reason.to_string()
}
fn write_atomic(path: &Path, bytes: &[u8], replace: bool) -> Result<(), String> {
    use std::io::Write;
    let name = path
        .file_name()
        .ok_or("Missing destination name")?
        .to_string_lossy();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(error)?
        .as_nanos();
    let staged = path.with_file_name(format!(".{name}.openscp-{}-{nonce}", std::process::id()));
    let result = (|| {
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged)
            .map_err(error)?;
        out.write_all(bytes).map_err(error)?;
        out.sync_all().map_err(error)?;
        drop(out);
        if replace {
            fs::rename(&staged, path).map_err(error)?;
        } else {
            fs::hard_link(&staged, path).map_err(error)?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(staged);
    result
}
/// Legacy global guard. New hosts should use the scoped installation guard.
#[deprecated(note = "use ensure_installation_closed(root) for installation-scoped SDK protection")]
pub fn ensure_game_closed() -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let output = std::process::Command::new("tasklist")
            .args(["/FO", "CSV", "/NH"])
            .creation_flags(0x08000000)
            .output()
            .map_err(error)?;
        if !output.status.success() {
            return Err("Cannot inspect running game processes".into());
        }
        if String::from_utf8_lossy(&output.stdout)
            .to_ascii_lowercase()
            .contains("\"simcity")
        {
            return Err("mapEditor.runtimeGameRunning".into());
        }
    }
    Ok(())
}
#[cfg(windows)]
mod live_images;

pub const STOCK_EXECUTABLES: &[&str] = &[
    "SimCity.exe",
    "SimCity/SimCity.exe",
    "SimCityUserData/Patches/UpdatedApp/SimCity.exe",
];

/// Only a polling hint. Launch and removal still require hash verification.
fn recorded_runtime(root: &Path) -> Option<PathBuf> {
    let receipt = root.join(".openscp-map-runtime.json");
    check_file(&receipt).ok()?;
    if fs::metadata(&receipt).ok()?.len() > 65536 {
        return None;
    }
    let value: Value = serde_json::from_slice(&fs::read(receipt).ok()?).ok()?;
    if value["format"] != "openscp.map-runtime/1" {
        return None;
    }
    let path = Path::new(value["executable"].as_str()?);
    if !path.extension()?.eq_ignore_ascii_case("exe") {
        return None;
    }
    let canonical_root = root.canonicalize().ok()?;
    let relative = path.strip_prefix(root).or_else(|_| path.strip_prefix(&canonical_root)).ok()?;
    if !relative.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return None;
    }
    let path = path.canonicalize().ok()?;
    path.starts_with(canonical_root).then_some(path)
}

/// Use the same exact process names for playtime, launch and every write guard.
/// A prefix query would also select SimCityLauncher.exe and unrelated helpers.
pub fn scan_installation_process(root: &Path) -> Result<sc_launch::process::ProcessSnapshot, String> {
    inspect_installation(root, &[]).map(|(snapshot, _)| snapshot)
}

/// Additional host-approved executables are scoped to this installation.
pub fn scan_selected_processes(root: &Path, selected: &[PathBuf]) -> Result<sc_launch::process::ProcessSnapshot, String> {
    inspect_installation(root, selected).map(|(snapshot, _)| snapshot)
}

fn inspect_installation(root: &Path, selected: &[PathBuf]) -> Result<(sc_launch::process::ProcessSnapshot, Vec<String>), String> {
    use sc_launch::process::{ProcessScanner, ProcessSnapshot, ProcessState};
    let mut uncertain_images = Vec::new();
    let failure = |e: std::io::Error| format!("launch.scan_failed: {e}");
    if !root.is_absolute()
        || !root.try_exists().map_err(failure)?
        || !fs::metadata(root).map_err(failure)?.is_dir()
    {
        return Err("launch.invalid_installation".into());
    }
    if !cfg!(windows) { return Err("launch.unsupported_host".into()); }
    let canonical = root.canonicalize().map_err(failure)?;
    for file in selected {
        if !file.is_absolute() || !file.is_file() || !file.canonicalize().map_err(failure)?.starts_with(&canonical) {
            return Err("launch.invalid_executable".into());
        }
    }
    let mut snapshot = ProcessSnapshot {
        state: ProcessState::NotRunning,
        processes: Vec::new(),
        unresolved_pids: Vec::new(),
    };
    let runtimes = bundled::PROVIDERS.iter().filter_map(|(id, path)| {
        (*id == map_runtime::EXTENSION).then_some(*path)
    });
    let candidates = STOCK_EXECUTABLES.iter().copied().chain(runtimes)
        .map(|relative| root.join(relative));
    let mut seen = std::collections::BTreeSet::new();
    for path in candidates.chain(recorded_runtime(root)).chain(selected.iter().cloned()).chain(runtime_candidates(root)?) {
        if !path.try_exists().map_err(failure)? {
            continue;
        }
        let resolved = path.canonicalize().map_err(failure)?;
        if !resolved.starts_with(&canonical) { return Err("launch.invalid_executable".into()); }
        if !seen.insert(resolved) {
            continue;
        }
        let scanner = ProcessScanner::for_executable(&path)
            .map_err(|e| format!("launch.scan_failed: {e}"))?;
        let query = || scanner.scan().map_err(|e| format!("launch.scan_failed: {e}"));
        let mut scan = query()?;
        // A process can exit between enumeration and opening its query handle.
        if scan.state == ProcessState::Unknown {
            scan = query()?;
            #[cfg(windows)]
            if scan.state == ProcessState::Unknown {
                live_images::recheck(&path, &mut scan)
                    .map_err(|e| format!("launch.scan_failed: independent image check: {e}"))?;
            }
        }
        if scan.state == ProcessState::Unknown {
            if let Some(name) = path.file_name() {
                uncertain_images.push(name.to_string_lossy().into_owned());
            }
        }
        snapshot.processes.extend(scan.processes);
        snapshot.unresolved_pids.extend(scan.unresolved_pids);
    }
    snapshot.state = if !snapshot.processes.is_empty() {
        ProcessState::Running
    } else if snapshot.unresolved_pids.is_empty() {
        ProcessState::NotRunning
    } else {
        ProcessState::Unknown
    };
    Ok((snapshot, uncertain_images))
}

/// Shared SDK write protection for one installation, never all same-name games.
pub fn ensure_installation_closed(root: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let (snapshot, images) = inspect_installation(root, &[])?;
        if snapshot.state == sc_launch::process::ProcessState::Unknown {
            return Err(format!(
                "launch.process_identity_unknown: Windows image list matched {}. Installation identity unavailable after two scans.",
                images.join(", ")
            ));
        }
        snapshot.ensure_stopped().map_err(|e| format!("{}: {e}", e.code()))?;
    }
    #[cfg(not(windows))]
    let _ = root;
    Ok(())
}
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn capability_version(id: &str) -> Option<&'static str> {
    match id {
        bundled::EXTENSION => Some("1.1.0"),
        native_8k::EXTENSION => Some(native_8k::VERSION),
        map_runtime::EXTENSION | map_ui::EXTENSION | panel::EXTENSION => Some("1.0.0"),
        _ => None,
    }
}
pub fn install_name(digest: &str, policy: &str) -> Result<String, String> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid payload digest".into());
    }
    let naming = scmod::PackageNaming::parse(policy).ok_or_else(|| format!("Unsupported installation naming policy: {policy}"))?;
    let digest = scmod::Sha256Digest::try_from(digest.to_ascii_lowercase())?;
    Ok(naming.file_name(&digest))
}
/// Preserve the load-order contract in every host, including archives authored
/// before filters declared their own naming policy.
pub fn native_install_name(file: &scmod::manifest::FileEntry, extensions: &std::collections::BTreeMap<String, Value>) -> Result<String, String> {
    let policy = file.naming_policy.as_deref().ok_or("Missing naming policy")?;
    let legacy_filter = policy == "content-addressed" && extensions.get("org.openscp.picture-filters").is_some_and(|v| v["version"] == 1);
    install_name(file.sha256.as_str(), if legacy_filter { "openscp.picture-filter-priority-v1" } else { policy })
}
struct Backup {
    path: PathBuf,
    original: Option<Vec<u8>>,
    applied: String,
}
pub struct InstallPlan {
    pub runtime: Value,
    pub ui: Value,
    backups: Vec<Backup>,
    receipt: Option<(PathBuf, Vec<u8>)>,
    game_root: PathBuf,
}
fn backup(path: PathBuf, previous: Option<&str>, applied: &str) -> Result<Backup, String> {
    check_file(&path)?;
    let original = if path.is_file() {
        Some(fs::read(&path).map_err(error)?)
    } else {
        None
    };
    if original.as_ref().map(|b| digest(b)).as_deref() != previous {
        return Err("mapEditor.runtimeChanged".into());
    }
    Ok(Backup {
        path,
        original,
        applied: applied.into(),
    })
}
fn check_file(path: &Path) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err("Linked installer target".into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err("Linked installer target".into());
            }
        }
    }
    Ok(())
}
pub fn prepare(
    files: &[Value],
    extensions: &std::collections::BTreeMap<String, Value>,
    directory: &Path,
    staging: &Path,
) -> Result<InstallPlan, String> {
    prepare_selected(files, extensions, directory, staging, true, true)
}

fn prepare_selected(
    files: &[Value],
    extensions: &std::collections::BTreeMap<String, Value>,
    directory: &Path,
    staging: &Path,
    panel_requested: bool,
    infer_legacy: bool,
) -> Result<InstallPlan, String> {
    let runtime = match extensions.get(map_runtime::EXTENSION) {
        Some(contract) => map_runtime::prepare(files, Some(contract), directory, staging)?,
        None if infer_legacy && !extensions.contains_key(native_8k::EXTENSION) => map_runtime::prepare(files, None, directory, staging)?,
        None => Value::Null,
    };
    let ui = if let Some(declared) = extensions.get(map_ui::EXTENSION) {
        let cards = map_ui::validated_cards(files, Some(declared))?.ok_or("Missing map template")?;
        map_ui::effective_ui(files, cards, directory, staging, panel_requested)?
    } else {
        let mut ui = if infer_legacy {
            map_ui::prepare(files, None, directory, staging)?
        } else {
            Value::Null
        };
        if panel_requested {
            panel::prepare(files, directory, staging, &mut ui)?;
        }
        ui
    };
    let mut backups = Vec::new();
    if runtime["changed"] == true {
        backups.push(backup(
            PathBuf::from(
                runtime["executable"]
                    .as_str()
                    .ok_or("Invalid runtime plan")?,
            ),
            runtime["sourceSha256"].as_str(),
            runtime["sha256"].as_str().ok_or("Invalid runtime hash")?,
        )?);
    }
    for row in ui.as_array().into_iter().flatten() {
        let name = row["name"].as_str().ok_or("Invalid shared UI name")?;
        if ![
            map_ui::PRIORITY,
            map_ui::FAST_PRIORITY,
            "000_LauncherTweak.package",
            "openscp-panel-runtime-v1.package",
        ]
        .contains(&name)
        {
            return Err("Invalid shared UI target".into());
        }
        backups.push(backup(
            row["directory"].as_str().map(Path::new).unwrap_or(directory).join(name),
            row["previousSha256"].as_str(),
            row["sha256"].as_str().ok_or("Invalid shared UI hash")?,
        )?);
    }
    let receipt = if !runtime.is_null() {
        let path = directory
            .parent()
            .ok_or("Missing game root")?
            .join(".openscp-map-runtime.json");
        let bytes=serde_json::to_vec_pretty(&json!({"format":"openscp.map-runtime/1","executable":runtime["executable"],"sha256":runtime["sha256"],"environments":runtime["environments"]})).map_err(error)?;
        let previous = if path.is_file() {
            Some(digest(&fs::read(&path).map_err(error)?))
        } else {
            None
        };
        backups.push(backup(path.clone(), previous.as_deref(), &digest(&bytes))?);
        Some((path, bytes))
    } else {
        None
    };
    Ok(InstallPlan {
        runtime,
        ui,
        backups,
        receipt,
        game_root: directory.parent().ok_or("Missing game root")?.to_owned(),
    })
}
fn rollback(plan: &InstallPlan) -> Result<(), String> {
    let mut errors = Vec::new();
    for row in plan.backups.iter().rev() {
        let current = if row.path.is_file() {
            Some(fs::read(&row.path).map_err(error)?)
        } else {
            None
        };
        if current == row.original {
            continue;
        }
        if current.as_ref().map(|b| digest(b)).as_deref() != Some(row.applied.as_str()) {
            errors.push(format!("Rollback target changed: {}", row.path.display()));
            continue;
        }
        match &row.original {
            Some(bytes) => fs::write(&row.path, bytes),
            None => fs::remove_file(&row.path),
        }
        .map_err(error)?;
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}
/// Package/inventory commit errors restore the exact previous runtime/UI bytes.
pub fn transaction<T>(
    plan: &InstallPlan,
    staging: &Path,
    commit: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    ensure_installation_closed(&plan.game_root)?;
    let result = (|| {
        for row in &plan.backups {
            check_file(&row.path)?;
            let current = if row.path.is_file() {
                Some(fs::read(&row.path).map_err(error)?)
            } else {
                None
            };
            if current != row.original {
                return Err("mapEditor.runtimeChanged".into());
            }
        }
        map_runtime::apply(&plan.runtime, staging)?;
        map_ui::apply(&plan.ui, staging)?;
        if let Some((path, bytes)) = &plan.receipt {
            write_atomic(path, bytes, path.exists())?;
        }
        commit()
    })();
    if let Err(reason) = &result {
        if let Err(restore) = rollback(plan) {
            return Err(format!("{reason}; capability rollback failed: {restore}"));
        }
    }
    result
}
/// Main menu and ordinary cities keep the host-selected entry. A city with a
/// declared legacy runtime requirement must have a verified receipt for that environment.
pub fn city_executable(directory: &Path, stock: &Path, required_environment: Option<u32>) -> Result<PathBuf, String> {
    let directory = directory.canonicalize().map_err(error)?;
    let root = directory.parent().ok_or("Missing game root")?;
    if let Some(environment) = required_environment {
        return recorded_executable(&directory, None, Some(environment));
    }
    let stock = stock.canonicalize().map_err(error)?;
    if !stock.starts_with(root) || !stock.is_file() || !stock.extension().is_some_and(|s|s.eq_ignore_ascii_case("exe")) {
        return Err("launch.invalid_executable".into());
    }
    Ok(stock)
}

/// Resolve the runtime actually prepared by the installer, with on-disk hash verification.
pub fn effective_executable(directory: &Path, fallback: Option<&Path>) -> Result<PathBuf, String> {
    recorded_executable(directory, fallback, None)
}

fn recorded_executable(directory: &Path, fallback: Option<&Path>, environment: Option<u32>) -> Result<PathBuf, String> {
    let root = directory
        .parent()
        .ok_or("Missing game root")?
        .canonicalize()
        .map_err(error)?;
    let receipt = root.join(".openscp-map-runtime.json");
    check_file(&receipt)?;
    if !receipt.exists() {
        return fallback
            .map(Path::to_owned)
            .ok_or_else(|| "SimCity.exe not found".into());
    }
    if fs::metadata(&receipt).map_err(error)?.len() > 65536 {
        return Err("Invalid map runtime receipt".into());
    }
    let value: Value = serde_json::from_slice(&fs::read(receipt).map_err(error)?).map_err(error)?;
    if value["format"] != "openscp.map-runtime/1" {
        return Err("Invalid map runtime receipt".into());
    }
    if let Some(id) = environment
        && !value["environments"].as_array().is_some_and(|ids| ids.iter().any(|v|v.as_u64()==Some(id.into()))) {
        return Err("mapEditor.runtimeUnsupported".into());
    }
    let path = Path::new(
        value["executable"]
            .as_str()
            .ok_or("Missing runtime executable")?,
    )
    .canonicalize()
    .map_err(error)?;
    if !path.starts_with(&root) || !path.extension().is_some_and(|s| s.eq_ignore_ascii_case("exe")) || value["sha256"] != digest(&fs::read(&path).map_err(error)?) {
        return Err("mapEditor.runtimeChanged".into());
    }
    Ok(path)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_failure_restores_capability_files_and_supported_policies_are_explicit() {
        let root = std::env::var_os("TMP").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/scmod-install-20261204"))
            .join(format!("rollback-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let file = root.join("provider.package");
        fs::write(&file, b"before").unwrap();
        let plan = InstallPlan {
            runtime: Value::Null,
            ui: Value::Null,
            backups: vec![Backup {
                path: file.clone(),
                original: Some(b"before".to_vec()),
                applied: digest(b"after"),
            }],
            receipt: None,
            game_root: root.clone(),
        };
        let result: Result<(), String> = transaction(&plan, &root, || {
            fs::write(&file, b"after").unwrap();
            Err("inventory failure".into())
        });
        assert!(result.is_err());
        assert_eq!(fs::read(file).unwrap(), b"before");
        assert_eq!(capability_version(map_ui::EXTENSION), Some("1.0.0"));
        assert!(capability_version("org.example.actual-mod").is_none());
        assert!(
            install_name(&"a".repeat(64), "openscp.map-resource-priority-v1")
                .unwrap()
                .starts_with("000_0_Map_")
        );
    }
}

// Discover only plausible local images. This grants neither launch nor seed trust.
fn runtime_candidates(root: &Path) -> Result<Vec<PathBuf>, String> {
    static SIZE: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    let size = SIZE.get_or_init(|| {
        serde_json::from_str::<Value>(include_str!("../resources/runtime-seed.json"))
            .ok()?["source_size"].as_u64()
    }).ok_or("Invalid runtime seed")?;
    let canonical = root.canonicalize().map_err(error)?;
    let mut files = Vec::new();
    for relative in ["", "SimCity", "SimCityUserData/Patches/UpdatedApp"] {
        let directory = root.join(relative);
        if !directory.try_exists().map_err(error)? { continue; }
        if !directory.canonicalize().map_err(error)?.starts_with(&canonical) {
            return Err("launch.invalid_installation".into());
        }
        for entry in fs::read_dir(directory).map_err(error)? {
            let entry = entry.map_err(error)?;
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !name.ends_with(".exe") || !entry.file_type().map_err(error)?.is_file() { continue; }
            if (name.starts_with("simcity") && name != "simcitylauncher.exe")
                || entry.metadata().map_err(error)?.len() == size {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    Ok(files)
}

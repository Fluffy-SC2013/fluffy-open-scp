//! Application publication and installation boundary; native builders stay intact.
use crate::activity::{AppState, CommandError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use crate::host::State;

mod install;
mod managed;
pub use managed::InstallReview;
mod library;
mod map_runtime;
mod map_ui;
mod publish;
mod bundled;
pub(crate) use publish::finalize_for_installation;
#[cfg(test)]
mod standalone;
pub(crate) mod presentation;
mod artifacts;
pub mod convert;
pub(crate) mod cleanup;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod native_map_samples;
pub(crate) use publish::finalize;

pub(super) fn error(detail: impl ToString) -> CommandError {
    CommandError::new("scmod_error", detail.to_string())
}
pub(super) fn read_manifest(root: &Path) -> Result<(Value, String), CommandError> {
    let path = crate::mod_flow::safe_path(root, "package.json").map_err(error)?;
    let bytes = fs::read(path).map_err(error)?;
    let manifest = serde_json::from_slice(&bytes).map_err(error)?;
    Ok((manifest, crate::mod_flow::digest(&bytes)))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistributionStatus {
    pub version: String,
    pub enabled: bool,
    pub revision: String,
    pub deployment_directory: String,
    #[serde(default)]
    pub save_directory: String,
    pub artifact: Option<String>,
    pub installable: bool,
    pub requires_save_directory:bool,
    pub presentation: presentation::Presentation,
}

pub(super) fn publication_version(manifest: &Value) -> Result<String, CommandError> {
    let version = configured_version(manifest);
    semver::Version::parse(&version).map_err(|_| error("invalid_distribution_version"))?;
    Ok(version)
}

fn configured_version(manifest: &Value) -> String {
    manifest.pointer("/distribution/version").or_else(|| manifest.get("version"))
        .map(|value| value.as_str().map(str::to_owned).unwrap_or_else(|| value.to_string()))
        .unwrap_or_else(|| "0.1.0".into())
}

pub(super) fn enabled(manifest: &Value) -> Result<bool, CommandError> {
    match manifest.pointer("/distribution/scmod") {
        None => Ok(true),
        Some(Value::String(s)) if s == "inherit" || s == "enabled" => Ok(true),
        Some(Value::String(s)) if s == "disabled" => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        _ => Err(error("invalid_scmod_setting")),
    }
}

/// Publishing must not rewrite package.json behind an open editor's revision.
/// Explicit authored IDs win; otherwise keep identity in project-owned metadata.
pub(super) fn identity(
    root: &Path,
    manifest: &Value,
    create: bool,
) -> Result<Option<String>, CommandError> {
    if let Some(value) = manifest.pointer("/distribution/id") {
        let id = value
            .as_str()
            .ok_or_else(|| error("invalid_distribution_id"))?;
        if !scmod::manifest::validate_id(id) {
            return Err(error("invalid_distribution_id"));
        }
        return Ok(Some(id.into()));
    }
    let path = crate::mod_flow::safe_path(root, ".openscp/distribution.json").map_err(error)?;
    if path.is_file() {
        let metadata: Value =
            serde_json::from_slice(&fs::read(&path).map_err(error)?).map_err(error)?;
        let id = metadata["id"]
            .as_str()
            .filter(|id| scmod::manifest::validate_id(id))
            .ok_or_else(|| error("invalid_distribution_id"))?;
        return Ok(Some(id.into()));
    }
    if !create {
        return Ok(None);
    }
    let seed = format!(
        "{}:{}:{}",
        root.display(),
        manifest["created_at"],
        manifest["name"]
    );
    let id = format!(
        "org.openscp.project.p{}",
        &crate::mod_flow::digest(seed.as_bytes())[..32]
    );
    fs::create_dir_all(path.parent().ok_or_else(|| error("identity_parent"))?).map_err(error)?;
    crate::atomic_fs::write_atomic(
        &path,
        &serde_json::to_vec(&json!({"id":id})).map_err(error)?,
        false,
    )
    .map_err(error)?;
    Ok(Some(id))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Release {
    pub path: String,
    pub sha256: String,
    pub native_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded_checks: Option<String>,
    pub project_id: String,
}

pub(super) fn latest(root: &Path) -> Result<Option<Release>, CommandError> {
    let path = crate::mod_flow::safe_path(root, ".build/releases/latest.json").map_err(error)?;
    if !path.exists() {
        return Ok(None);
    }
    let release: Release =
        serde_json::from_slice(&fs::read(path).map_err(error)?).map_err(error)?;
    let artifact = crate::mod_flow::safe_path(root, &release.path).map_err(error)?;
    let digest = scmod::Sha256Digest::try_from(release.sha256.clone()).map_err(error)?;
    if artifact.file_name().and_then(|s| s.to_str()) != Some(digest.archive_name().as_str()) {
        return Err(error("invalid_scmod_artifact_name"));
    }
    if !artifact.is_file() {
        return Ok(None);
    }
    // Project installs may bypass publication and reuse yesterday's latest.json.
    if release.expanded_checks.as_deref() != Some(sc_map::native_8k::release::CONTRACT) {
        if let Ok(preview) = scmod::read_manifest(fs::File::open(artifact).map_err(error)?, &scmod::Limits::default()) {
            if preview.manifest.extensions.contains_key(openscp_sdk::distribution::install::native_8k::EXTENSION) {
                return Ok(None);
            }
        }
    }
    Ok(Some(release))
}

pub(super) fn status(
    root: &Path,
    default_directory: &str,
) -> Result<DistributionStatus, CommandError> {
    let (manifest, revision) = read_manifest(root)?;
    let enabled = enabled(&manifest)?;
    let deployment_directory = manifest
        .pointer("/distribution/deployment_directory")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(default_directory)
        .to_owned();
    let project_id = identity(root, &manifest, false)?;
    let release =
        latest(root)?.filter(|release| project_id.as_deref() == Some(release.project_id.as_str()));
    let requires_save_directory=release.as_ref().and_then(|r|crate::mod_flow::safe_path(root,&r.path).ok()).and_then(|p|fs::File::open(p).ok()).and_then(|file|scmod::read_manifest(file,&scmod::Limits::default()).ok()).is_some_and(|m|m.manifest.files.iter().any(|f|f.target==scmod::manifest::Target::SaveFamily));
    let has_save_directory=manifest.pointer("/distribution/save_directory").and_then(Value::as_str).is_some_and(|s|!s.trim().is_empty());
    Ok(DistributionStatus {
        version: configured_version(&manifest),
        enabled,
        revision,
        requires_save_directory,
        deployment_directory,
        save_directory:manifest.pointer("/distribution/save_directory").and_then(Value::as_str).unwrap_or("").into(),
        installable: enabled && (!requires_save_directory || has_save_directory) && release.as_ref().is_some_and(|r| {
            crate::mod_flow::safe_path(root, &r.path).ok()
                .and_then(|path| fs::File::open(path).ok())
                .and_then(|file| scmod::read_manifest(file, &scmod::Limits::default()).ok())
                .is_some()
        }),
        artifact: release.map(|r| r.path),
        presentation: presentation::from_project(&manifest)?,
    })
}

fn root_and_default(state: &AppState, project: &str) -> Result<(PathBuf, String), CommandError> {
    let root = crate::workspace::code_root(&state.store, project).map_err(CommandError::from)?;
    let directory = state
        .store
        .app_settings()
        .map_err(CommandError::from)?
        .and_then(|s| s.game_data_path)
        .unwrap_or_default();
    Ok((root, directory))
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn distribution_status(
    state: State<'_, AppState>,
    project: String,
) -> Result<DistributionStatus, CommandError> {
    let (root, default) = root_and_default(&state, &project)?;
    crate::host::spawn_blocking(move || status(&root, &default))
        .await
        .map_err(error)?
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveRequest {
    #[serde(default)]
    pub version: Option<String>,
    pub project: String,
    pub revision: String,
    pub enabled: bool,
    pub deployment_directory: String,
    #[serde(default)]
    pub save_directory: String,
    #[serde(default)]
    pub presentation: Option<presentation::Presentation>,
}

pub(super) fn save(
    root: &Path,
    request: &SaveRequest,
    default: &str,
) -> Result<DistributionStatus, CommandError> {
    let (mut manifest, revision) = read_manifest(root)?;
    if revision != request.revision {
        return Err(error("project_changed"));
    }
    let directory = request.deployment_directory.trim();
    if !directory.is_empty() {
        install::validate_local_directory(Path::new(directory))?;
    }
    if !manifest.is_object() {
        return Err(error("invalid_project_manifest"));
    }
    if manifest["distribution"].is_null() {
        manifest["distribution"] = json!({});
    }
    if !manifest["distribution"].is_object() {
        return Err(error("invalid_distribution_settings"));
    }
    manifest["distribution"]["scmod"] = json!(if request.enabled {
        "enabled"
    } else {
        "disabled"
    });
    if let Some(version) = &request.version {
        let version = version.trim();
        semver::Version::parse(version).map_err(|_| error("invalid_distribution_version"))?;
        manifest["version"] = json!(version);
        manifest["distribution"].as_object_mut().unwrap().remove("version");
    }
    manifest["distribution"]["deployment_directory"] = json!(directory);
    if !request.save_directory.trim().is_empty(){install::validate_local_directory(Path::new(request.save_directory.trim()))?;}
    manifest["distribution"]["save_directory"]=json!(request.save_directory.trim());
    if let Some(presentation) = &request.presentation {
        presentation::validate(root, presentation)?;
        manifest["avatar"] = json!(presentation.avatar);
        manifest["gallery"] = json!(presentation.gallery);
    }
    let bytes = serde_json::to_vec_pretty(&manifest).map_err(error)?;
    crate::atomic_fs::write_atomic(&root.join("package.json"), &bytes, true).map_err(error)?;
    status(root, default)
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn distribution_save(
    state: State<'_, AppState>,
    request: SaveRequest,
) -> Result<DistributionStatus, CommandError> {
    let (root, default) = root_and_default(&state, &request.project)?;
    crate::host::spawn_blocking(move || save(&root, &request, &default))
        .await
        .map_err(error)?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn distribution_install(
    state: State<'_, AppState>,
    project: String,
    expected_artifact: String,
) -> Result<Value, CommandError> {
    install_project_reviewed(state, project, expected_artifact, InstallReview::default()).await
}

pub async fn install_project_reviewed(
    state: State<'_, AppState>, project: String, expected_artifact: String, review: InstallReview,
) -> Result<Value, CommandError> {
    let (root, default) = root_and_default(&state, &project)?;
    let cache = crate::internal_dirs::persistent_root(&state.app).map_err(error)?.join("scmod-imports");
    crate::host::spawn_blocking(move || {
        install::project(&root, &default, &expected_artifact, &cache, &review, crate::game_launch::verify_scmod_install)
    })
    .await
    .map_err(error)?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn distribution_library(
    state: State<'_, AppState>,
) -> Result<library::LibraryOverview, CommandError> {
    let store = state.store.clone();
    crate::host::spawn_blocking(move || library::overview(&store))
        .await
        .map_err(error)?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn distribution_inspect_file(
    path: String,
) -> Result<library::ArchivePreview, CommandError> {
    crate::host::spawn_blocking(move || library::inspect(Path::new(&path)))
        .await
        .map_err(error)?
}

/// Cache only archives explicitly imported through the native library.
pub async fn import_candidate(
    state: State<'_, AppState>, path: String,
) -> Result<library::ArchivePreview, CommandError> {
    let root = crate::internal_dirs::persistent_root(&state.app).map_err(error)?.join("scmod-imports");
    crate::host::spawn_blocking(move || {
        let preview = library::inspect(Path::new(&path))?;
        managed::cache_candidate(&root, &preview)?;
        Ok(preview)
    }).await.map_err(error)?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn distribution_scan_folder(path: String) -> Result<Vec<String>, CommandError> {
    crate::host::spawn_blocking(move || library::scan_folder(Path::new(&path)))
        .await
        .map_err(error)?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn distribution_install_file(
    state: State<'_, AppState>,
    path: String,
    expected_sha256: String,
    expected_directory: String,
    save_directory: Option<String>,
) -> Result<Value, CommandError> {
    install_file_reviewed(state, path, expected_sha256, expected_directory, save_directory, InstallReview::default()).await
}

pub async fn install_file_reviewed(
    state: State<'_, AppState>, path: String, expected_sha256: String,
    expected_directory: String, save_directory: Option<String>, review: InstallReview,
) -> Result<Value, CommandError> {
    let directory = state
        .store
        .app_settings()
        .map_err(CommandError::from)?
        .and_then(|s| s.game_data_path)
        .ok_or_else(|| error("game_directory_not_configured"))?;
    let root = crate::internal_dirs::persistent_root(&state.app)
        .map_err(error)?
        .join("scmod-imports");
    crate::host::spawn_blocking(move || {
        let directory = install::validate_directory(Path::new(&directory))?;
        if directory != install::validate_directory(Path::new(&expected_directory))? {
            return Err(error("deployment_directory_changed"));
        }
        fs::create_dir_all(&root).map_err(error)?;
        let source = library::source_path(Path::new(&path))?;
        managed::install(
            &root, &root, &directory, &source, &expected_sha256, None, save_directory.as_deref(), &review,
            crate::game_launch::verify_scmod_install,
        )
    })
    .await
    .map_err(error)?
}

#[cfg(test)]
pub(crate) fn assert_expanded_cache_guard(root: &Path) {
    let path = root.join(".build/releases/latest.json");
    let original = fs::read(&path).unwrap();
    let target = root;
    let release=latest(root).unwrap().unwrap();
    let archive=scmod::verify(fs::File::open(root.join(&release.path)).unwrap(),&scmod::Limits::default(),&scmod::OperationContext::default()).unwrap();
    let manifest=archive.manifest();
    assert!(manifest.extensions.contains_key("org.openscp.bundled-runtime"));
    assert!(!manifest.files.iter().any(|f|f.path.ends_with(".exe")));
    assert!(manifest.files.iter().any(|f|f.path.ends_with("openscp-panel-runtime-v1.package")));
    assert!(!serde_json::to_string(manifest).unwrap().contains(&target.to_string_lossy().to_string()));
    assert!(!manifest.runtime.requires.iter().any(|r|r.id==map_runtime::EXTENSION));
    assert!(manifest.runtime.requires.iter().any(|r|r.id==map_ui::EXTENSION));
    // A fresh consumer has no compiler source packages or executable seed.
    let consumer=root.join(format!("consumer-{}/SimCityData", std::process::id()));fs::create_dir_all(&consumer).unwrap();
    let consumer_stage=root.join(format!("consumer-stage-{}", std::process::id()));
    let targets=openscp_sdk::distribution::install::archive_install::Targets{game_data:consumer.clone(),saves:PathBuf::new(),updates:Default::default()};
    let packaged=openscp_sdk::distribution::install::archive_install::prepare_archive(&root.join(&release.path),&targets,&consumer_stage,&Default::default(),&Default::default()).unwrap();
    assert!(packaged.runtime().is_null());
    openscp_sdk::distribution::install::archive_install::install_archive(&packaged,&consumer_stage,|_|Ok(())).unwrap();
    assert!(!consumer.parent().unwrap().join("SimCity/SimCity-HalfCoast-8192-Frontage.exe").exists());
    // Map-only installs register the region in the priority MapUI overlay.
    assert!(consumer.join("000_LauncherTweak.package").is_file());
    assert!(!consumer.join("openscp-panel-runtime-v1.package").exists());
    let ui = dbpf::Package::open(consumer.join("000_00000_000_000_OpenSCP_MapUI.package")).unwrap();
    let id = dbpf::ResourceId { type_id: 0x67771f5c, group: 0x40464200, instance: 0x7ccc548c };
    let script = String::from_utf8(ui.read(ui.entry(id).unwrap()).unwrap()).unwrap();
    let template = manifest.extensions["org.openscp.map-ui"]["cards"][0]["template"].as_str().unwrap();
    assert!(script.contains(&format!(r#"openSCPRegionTemplates=["{template}"]"#)));
    assert_eq!(fs::read(consumer.parent().unwrap().join("SimCity/d3d9.dll")).unwrap(), sc_map::native_8k::RUNTIME);
    let mut old = release;
    old.expanded_checks = None;
    fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
    let stale = latest(root);
    fs::write(&path, original).unwrap();
    assert!(stale.unwrap().is_none());
    assert!(latest(root).unwrap().is_some());
}

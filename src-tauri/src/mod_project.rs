//! Mod 项目管理服务：项目管理目录、项目 CRUD、分组与统计。
//!
//! 项目 = 项目管理根目录（studio_config.mod_root）下的一个子文件夹 +
//! `mod_projects` 表记录。删除项目先清理磁盘文件夹，再删除记录；
//! 改名同步磁盘文件夹（rel_path 跟随 name）。
//!
//! `setup_status` 聚合三处关键路径（文档工作区 / 游戏目录 / 项目管理目录）
//! 的配置状态：启动缺失检测、首次引导、设置页地址管理共用这一个命令。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sc_store::{ModProject, ModProjectInput, Store, StoreError};
use serde::{Deserialize, Serialize};
use crate::host::State;

use crate::activity::{AppState, CommandError};
#[path = "mod_project_metadata.rs"]
mod metadata;
pub(crate) fn sync_project_metadata_for_build(store: &Store, root: &Path) -> Result<(), CommandError> { metadata::sync_for_build(store, root).map_err(CommandError::from) }

/// 项目名的禁用字符（Windows 文件夹名非法字符 + 路径分隔符）。
const FORBIDDEN_NAME_CHARS: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
const PROJECT_NAME_MAX: usize = 80;
/// 项目状态白名单。
const PROJECT_STATUSES: &[&str] = &["active", "released", "archived"];
/// 磁盘占用统计的目录深度与文件数上限（防失控遍历）。
const DISK_SCAN_MAX_DEPTH: usize = 6;
const DISK_SCAN_MAX_FILES: usize = 50_000;
/// 近 N 天活动直方。
const ACTIVITY_WINDOW_DAYS: usize = 30;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Debug, thiserror::Error)]
enum ModProjectError {
    #[error("path is empty or contains a NUL byte")]
    InvalidPath,
    #[error("path does not exist")]
    NotFound,
    #[error("path is not a directory")]
    NotDirectory,
    #[error("path is a symbolic link or reparse point")]
    Symlink,
    #[error("mod project root is not configured")]
    RootNotConfigured,
    #[error("project name is empty, too long, or contains forbidden characters")]
    InvalidName,
    #[error("status must be one of active/released/archived")]
    InvalidStatus,
    #[error("a project folder named {0} already exists")]
    ProjectExists(String),
    #[error("a group named {0} already exists")]
    GroupExists(String),
    #[error("group {0} was not found")]
    GroupNotFound(i64),
    #[error("mod project io error: {0}")]
    Io(#[from] io::Error),
    #[error("mod project store error: {0}")]
    Store(#[from] StoreError),
}

impl ModProjectError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidPath => "invalid_path",
            Self::NotFound => "not_found",
            Self::NotDirectory => "invalid_type",
            Self::Symlink => "path_forbidden",
            Self::RootNotConfigured => "not_configured",
            Self::InvalidName => "invalid_name",
            Self::InvalidStatus => "invalid_status",
            Self::ProjectExists(_) | Self::GroupExists(_) => "already_exists",
            Self::GroupNotFound(_) => "not_found",
            Self::Io(_) | Self::Store(_) => "mod_project_error",
        }
    }
}

impl From<ModProjectError> for CommandError {
    fn from(error: ModProjectError) -> Self {
        CommandError::new(error.code(), error.to_string())
    }
}

// ── 目录状态（setup_status 与设置页共用） ──

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupPathStatus {
    path: Option<String>,
    exists: bool,
    is_directory: bool,
}

fn path_status(path: Option<String>) -> SetupPathStatus {
    let Some(path) = path else {
        return SetupPathStatus {
            path: None,
            exists: false,
            is_directory: false,
        };
    };
    match fs::symlink_metadata(&path) {
        Ok(metadata) => SetupPathStatus {
            path: Some(path),
            exists: true,
            is_directory: metadata.is_dir(),
        },
        Err(_) => SetupPathStatus {
            path: Some(path),
            exists: false,
            is_directory: false,
        },
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupStatusResponse {
    /// 文档工作区根目录。
    workspace: SetupPathStatus,
    /// 游戏数据目录（SimCityData）。
    game: SetupPathStatus,
    /// 项目管理根目录。
    mod_root: SetupPathStatus,
    onboarding_completed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioConfigStatus {
    pub mod_root: Option<String>,
    pub onboarding_completed: bool,
}

// ── 校验 ──

fn validate_directory(path: &str) -> Result<PathBuf, ModProjectError> {
    if path.is_empty() || path.contains('\0') {
        return Err(ModProjectError::InvalidPath);
    }
    let path = PathBuf::from(path);
    let metadata = fs::symlink_metadata(&path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            ModProjectError::NotFound
        } else {
            ModProjectError::Io(error)
        }
    })?;
    if metadata.file_type().is_symlink() {
        return Err(ModProjectError::Symlink);
    }
    if !metadata.is_dir() {
        return Err(ModProjectError::NotDirectory);
    }
    Ok(path)
}

/// 项目名即文件夹名：去首尾空白后需非空、无禁用字符、非保留名。
fn validate_project_name(name: &str) -> Result<String, ModProjectError> {
    let name = name.trim();
    if name.is_empty() || name.len() > PROJECT_NAME_MAX || name.starts_with('.') {
        return Err(ModProjectError::InvalidName);
    }
    if name
        .chars()
        .any(|c| FORBIDDEN_NAME_CHARS.contains(&c) || c.is_control())
    {
        return Err(ModProjectError::InvalidName);
    }
    Ok(name.to_owned())
}

fn validate_status(status: &str) -> Result<(), ModProjectError> {
    if PROJECT_STATUSES.contains(&status) {
        Ok(())
    } else {
        Err(ModProjectError::InvalidStatus)
    }
}

fn mod_root_or_error(store: &Store) -> Result<PathBuf, ModProjectError> {
    let config = store.studio_config().map_err(ModProjectError::from)?;
    let Some(root) = config.mod_root else {
        return Err(ModProjectError::RootNotConfigured);
    };
    validate_directory(&root)
}

fn project_view(mod_root: Option<&Path>, project: ModProject) -> ModProjectView {
    let folder_path = mod_root.map(|root| root.join(&project.rel_path));
    let folder_exists = folder_path.as_deref().is_some_and(|path| path.is_dir());
    ModProjectView {
        id: project.id,
        name: project.name,
        rel_path: project.rel_path,
        group_id: project.group_id,
        description: project.description,
        status: project.status,
        created_at: project.created_at,
        updated_at: project.updated_at,
        folder_path: folder_path.map(|path| path.to_string_lossy().into_owned()),
        folder_exists,
    }
}

// ── 命令：配置状态与 studio config ──

#[cfg_attr(tauri_host, tauri::command)]
pub async fn setup_status(state: State<'_, AppState>) -> Result<SetupStatusResponse, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let workspace = store
            .workspace_config()
            .map_err(ModProjectError::from)?
            .map(|config| config.root_path);
        let game = store
            .app_settings()
            .map_err(ModProjectError::from)?
            .and_then(|settings| settings.game_data_path);
        let config = store.studio_config().map_err(ModProjectError::from)?;
        Ok(SetupStatusResponse {
            workspace: path_status(workspace),
            game: {
                let mut status = path_status(game);
                status.is_directory = status.is_directory && status.path.as_deref().is_some_and(|p|
                    crate::game_paths::simcity_data(std::path::Path::new(p)).is_ok_and(|resolved| resolved == std::path::Path::new(p)));
                status
            },
            mod_root: path_status(config.mod_root),
            onboarding_completed: config.onboarding_completed,
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn studio_complete_onboarding(
    state: State<'_, AppState>,
) -> Result<StudioConfigStatus, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let config = store
            .set_studio_config(None, true)
            .map_err(ModProjectError::from)?;
        Ok(StudioConfigStatus {
            mod_root: config.mod_root,
            onboarding_completed: config.onboarding_completed,
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

// ── 内部目录迁移（2026-10-29 目录治理）：模组根历史数据同步 ──
//
// 与文档工作区（workspace.rs）同语义：旧 mod_root 的项目文件夹合并拷入
// 内部 mods/ 后切换配置；mod_projects 表记录的 rel_path 不变，切换后
// folder_path 自动指向新根。遍历预算耗尽报错，不静默截断。

const LEGACY_MODS_SYNC_BUDGET: usize = 50_000;

#[cfg_attr(tauri_host, tauri::command)]
pub async fn studio_legacy_status(
    state: State<'_, AppState>,
) -> Result<crate::workspace::LegacySyncStatus, CommandError> {
    let store = Arc::clone(&state.store);
    let app = state.app.clone();
    crate::host::spawn_blocking(move || {
        let internal = crate::internal_dirs::mods_dir(&app)
            .map_err(|error| CommandError::internal(error.to_string()))?;
        let configured = store
            .studio_config()
            .map_err(ModProjectError::from)?
            .mod_root;
        Ok(crate::workspace::legacy_status(
            &internal,
            configured,
            |legacy| {
                // 口径：全部顶层条目（项目即文件夹；杂散文件也一并计）
                crate::workspace::legacy_pending_count(legacy, |_entry, _is_dir| true)
            },
        ))
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn studio_sync_legacy(
    state: State<'_, AppState>,
) -> Result<crate::workspace::LegacySyncOutcome, CommandError> {
    let store = Arc::clone(&state.store);
    let app = state.app.clone();
    crate::host::spawn_blocking(move || {
        let _flow_guard = crate::mod_flow::FLOW_LOCK
            .lock()
            .map_err(|_| CommandError::internal("Workflow lock failed"))?;
        let internal = crate::internal_dirs::mods_dir(&app)
            .map_err(|error| CommandError::internal(error.to_string()))?;
        let studio = store.studio_config().map_err(ModProjectError::from)?;
        let legacy = studio
            .mod_root
            .ok_or_else(|| CommandError::new("not_configured", "mod root is not configured"))?;
        let canonical_legacy =
            fs::canonicalize(&legacy).map_err(|error| ModProjectError::Io(error))?;
        if canonical_legacy == internal || internal.starts_with(&canonical_legacy) {
            return Err(CommandError::new(
                "invalid_path",
                "refusing to sync the internal folder into itself",
            ));
        }
        let mut budget = LEGACY_MODS_SYNC_BUDGET;
        let copied_count =
            crate::workspace::copy_tree_merge(&canonical_legacy, &internal, &mut budget)
                .map_err(|error| CommandError::new("mod_project_error", error.to_string()))?;
        store
            .set_studio_config(
                Some(&internal.to_string_lossy()),
                studio.onboarding_completed,
            )
            .map_err(ModProjectError::from)?;
        Ok(crate::workspace::LegacySyncOutcome {
            copied_count,
            status: crate::workspace::LegacySyncStatus {
                internal_dir: internal.to_string_lossy().into_owned(),
                legacy_dir: Some(legacy),
                can_sync: false,
                pending_count: 0,
            },
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

// ── 命令：项目 CRUD ──

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModProjectView {
    pub id: i64,
    pub name: String,
    pub rel_path: String,
    pub group_id: Option<i64>,
    pub description: Option<String>,
    pub status: String,
    pub created_at: i64,
    pub updated_at: i64,
    /// 项目文件夹绝对路径；mod_root 未配置时为 None。
    pub folder_path: Option<String>,
    /// 磁盘文件夹是否仍存在（用户手动删除后为 false）。
    pub folder_exists: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModProjectCreateRequest {
    pub name: String,
    pub group_id: Option<i64>,
    pub description: Option<String>,
    pub author: Option<String>,
    pub mod_type: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModProjectUpdateRequest {
    pub id: i64,
    pub name: String,
    pub group_id: Option<i64>,
    pub description: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModProjectIdRequest {
    pub id: i64,
}

fn clean_new_road_project(folder: &Path) {
    let _ = fs::remove_file(folder.join(crate::road_asset::SCHEMA_PATH));
    for path in ["schemas/road", "schemas", "assets/roads", "assets", "build"] {
        let _ = fs::remove_dir(folder.join(path));
    }
    let _ = fs::remove_dir(folder);
}

fn clean_new_asset_project(folder: &Path, nodes: &[crate::mod_flow::Node]) {
    for node in nodes {
        let _ = fs::remove_file(folder.join(&node.schema));
    }
    for path in [
        "schemas/assets", "schemas", "assets/audio", "assets/materials",
        "assets/models", "assets/textures", "assets", "build",
    ] {
        let _ = fs::remove_dir(folder.join(path));
    }
    let _ = fs::remove_dir(folder);
}

fn clean_new_vanilla_variant_project(folder: &Path) {
    let _ = fs::remove_file(folder.join(crate::asset_build_m1::vanilla_variant::PENDING_PROJECT));
    let _ = fs::remove_file(folder.join("package.json"));
    let _ = fs::remove_file(folder.join(crate::asset_build_m1::vanilla_variant::SCHEMA_PATH));
    for path in ["schemas/vanilla_variant", "schemas", "assets/properties", "assets/textures", "assets", "build"] {
        let _ = fs::remove_dir(folder.join(path));
    }
    let _ = fs::remove_dir(folder);
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn mod_project_list(
    state: State<'_, AppState>,
) -> Result<Vec<ModProjectView>, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let config = store.studio_config().map_err(ModProjectError::from)?;
        let mod_root = config.mod_root.as_deref().map(PathBuf::from);
        let projects = store.mod_project_list().map_err(ModProjectError::from)?;
        Ok::<Vec<ModProjectView>, ModProjectError>(
            projects
                .into_iter()
                .map(|project| project_view(mod_root.as_deref(), project))
                .collect(),
        )
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
    .map_err(CommandError::from)
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn mod_project_create(
    state: State<'_, AppState>,
    request: ModProjectCreateRequest,
) -> Result<ModProjectView, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let name = validate_project_name(&request.name)?;
        let mod_root = mod_root_or_error(&store)?;
        if let Some(group_id) = request.group_id {
            let exists = store
                .mod_group_list()
                .map_err(ModProjectError::from)?
                .iter()
                .any(|group| group.id == group_id);
            if !exists {
                return Err(ModProjectError::GroupNotFound(group_id));
            }
        }
        let folder = mod_root.join(&name);
        if folder.exists() {
            return Err(ModProjectError::ProjectExists(name));
        }
        fs::create_dir(&folder)?;
        let mod_type=request.mod_type.as_deref().unwrap_or("assets");
        if !["map","code","assets","gameplay","road","vanilla_variant","map_resources","camera","picture_filter","numeric_tuning"].contains(&mod_type){let _=fs::remove_dir(&folder);return Err(ModProjectError::InvalidName);}
        let mut metadata=serde_json::json!({"format":"openscp.mod","manifest_version":2,"origin":"openscp","name":name,"version":"0.1.0","description":request.description.as_deref().unwrap_or(""),"author":request.author.as_deref().unwrap_or(""),"mod_type":mod_type,"created_at":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64,"engine":{"enabled":false,"version":1},"internal_dependencies":{},"outer_dependencies":[]});
        if mod_type == "picture_filter" {
            metadata["engine"]["enabled"] = serde_json::json!(true);
            metadata["build"] = serde_json::json!({"kind":"picture_filter","schema":crate::picture_filter::SCHEMA_PATH});
        }
        if mod_type == "camera" {
            metadata["engine"]["enabled"] = serde_json::json!(true);
            metadata["build"] = serde_json::json!({"kind":"camera","schema":crate::city_camera::project::SCHEMA_PATH});
        }
        if mod_type == "numeric_tuning" {
            metadata["engine"]["enabled"] = serde_json::json!(true);
            metadata["build"] = serde_json::json!({"kind":"numeric_tuning","schema":crate::numeric_mod::SCHEMA_PATH});
        }
        if mod_type == "map_resources" {
            metadata["engine"]["enabled"] = serde_json::json!(true);
            metadata["build"] = serde_json::json!({"kind":mod_type,"schema":crate::map_resources::SCHEMA_PATH});
        }
        if mod_type == "road" {
            let game_data = store.app_settings().ok().flatten().and_then(|settings| settings.game_data_path);
            if let Err(error) = crate::road_asset::initialize_project(
                &folder,
                &name,
                game_data.as_deref().map(Path::new),
                &mut metadata,
            ) {
                clean_new_road_project(&folder);
                return Err(ModProjectError::Io(io::Error::other(error)));
            }
        }
        let manifest_bytes = serde_json::to_vec_pretty(&metadata).unwrap();
        let metadata_path = if mod_type == "vanilla_variant" {
            crate::asset_build_m1::vanilla_variant::PENDING_PROJECT
        } else {
            "package.json"
        };
        let asset_workflow = if mod_type == "assets" {
            match crate::mod_flow::initialize_new_asset_project(
                &folder,
                &name,
                request.author.as_deref().unwrap_or(""),
                request.description.as_deref().unwrap_or(""),
            ) {
                Ok(state) => Some(state),
                Err(error) => {
                    clean_new_asset_project(&folder, &[]);
                    return Err(ModProjectError::Io(io::Error::other(error)));
                }
            }
        } else if let Err(error) = crate::atomic_fs::write_atomic(&folder.join(metadata_path), &manifest_bytes, false) {
            if mod_type == "road" {
                clean_new_road_project(&folder);
            } else {
                let _ = fs::remove_dir(&folder);
            }
            return Err(error.into());
        } else {
            None
        };
        if mod_type != "road" && mod_type != "vanilla_variant" && asset_workflow.is_none() {
            crate::mod_flow::ensure_project_layout(&folder,mod_type)
                .map_err(|e|ModProjectError::Io(io::Error::other(e)))?;
        }
        let input = ModProjectInput {
            name: name.clone(),
            rel_path: name,
            group_id: request.group_id,
            description: request.description,
            status: "active".into(),
        };
        let project = match store.mod_project_create(&input) {
            Ok(project) => project,
            // 建库失败回滚磁盘文件夹，避免留下无记录的孤儿目录
            Err(error) => {
                let _ = fs::remove_file(folder.join("package.json"));
                if mod_type == "picture_filter" {
                    for relative in ["schemas/picture_filter","schemas","assets/picture_filter","assets","build"] { let _=fs::remove_dir(folder.join(relative)); }
                    let _=fs::remove_dir(&folder);
                } else if mod_type == "camera" || mod_type == "numeric_tuning" {
                    let source_dir = format!("assets/{mod_type}");
                    let schema_dir = format!("schemas/{mod_type}");
                    for relative in [schema_dir.as_str(),"schemas",source_dir.as_str(),"assets","build"] {
                        let _ = fs::remove_dir(folder.join(relative));
                    }
                    let _ = fs::remove_dir(&folder);
                } else if mod_type == "road" {
                    clean_new_road_project(&folder);
                } else if mod_type == "vanilla_variant" {
                    clean_new_vanilla_variant_project(&folder);
                } else if let Some(state) = &asset_workflow {
                    clean_new_asset_project(&folder, &state.nodes);
                } else {
                    let _ = fs::remove_dir(&folder);
                }
                return Err(ModProjectError::from(error));
            }
        };
        Ok(project_view(Some(&mod_root), project))
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
    .map_err(CommandError::from)
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn mod_project_update(
    state: State<'_, AppState>,
    request: ModProjectUpdateRequest,
) -> Result<ModProjectView, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let name = validate_project_name(&request.name)?;
        validate_status(&request.status)?;
        let project = store
            .mod_project_get(request.id)
            .map_err(ModProjectError::from)?;
        if let Some(group_id) = request.group_id {
            let exists = store
                .mod_group_list()
                .map_err(ModProjectError::from)?
                .iter()
                .any(|group| group.id == group_id);
            if !exists {
                return Err(ModProjectError::GroupNotFound(group_id));
            }
        }
        let config = store.studio_config().map_err(ModProjectError::from)?;
        let input = ModProjectInput {
            name: name.clone(),
            rel_path: if name != project.name { name } else { project.rel_path.clone() },
            group_id: request.group_id,
            description: request.description,
            status: request.status,
        };
        let updated = metadata::save(&store, config.mod_root.as_deref().map(Path::new), &project, &input)?;
        let config = store.studio_config().map_err(ModProjectError::from)?;
        Ok(project_view(
            config.mod_root.as_deref().map(PathBuf::from).as_deref(),
            updated,
        ))
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
    .map_err(CommandError::from)
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn mod_project_delete(
    state: State<'_, AppState>,
    request: ModProjectIdRequest,
) -> Result<(), CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        delete_project_files(&store, request.id)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
    .map_err(CommandError::from)
}

fn delete_project_files(store: &Store, id: i64) -> Result<(), ModProjectError> {
        let project = store.mod_project_get(id)?;
        let root = mod_root_or_error(store)?.canonicalize()?;
        let folder = crate::mod_flow::safe_path(&root, &project.rel_path)
            .map_err(|_| ModProjectError::InvalidPath)?;
        // Never delete the project root or a directory outside it, even for stale rows.
        if folder == root || !folder.starts_with(&root) {
            return Err(ModProjectError::InvalidPath);
        }
        if folder.exists() {
            let resolved = folder.canonicalize()?;
            if resolved == root || !resolved.starts_with(&root) {
                return Err(ModProjectError::InvalidPath);
            }
            fs::remove_dir_all(&resolved)?;
        }
        store.mod_project_delete(id).map_err(ModProjectError::from)
}

// ── 命令：分组 ──

#[cfg_attr(tauri_host, tauri::command)]
pub async fn mod_group_list(
    state: State<'_, AppState>,
) -> Result<Vec<sc_store::ModProjectGroup>, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        store.mod_group_list().map_err(ModProjectError::from)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
    .map_err(CommandError::from)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModGroupNameRequest {
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModGroupIdRequest {
    pub id: i64,
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn mod_group_create(
    state: State<'_, AppState>,
    request: ModGroupNameRequest,
) -> Result<sc_store::ModProjectGroup, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let name = validate_project_name(&request.name)?;
        let existing = store.mod_group_list().map_err(ModProjectError::from)?;
        if existing.iter().any(|group| group.name == name) {
            return Err(ModProjectError::GroupExists(name));
        }
        let next_sort = existing.iter().map(|group| group.sort).max().unwrap_or(0) + 1;
        store
            .mod_group_create(&name, next_sort)
            .map_err(ModProjectError::from)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
    .map_err(CommandError::from)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModGroupRenameRequest {
    pub id: i64,
    pub name: String,
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn mod_group_rename(
    state: State<'_, AppState>,
    request: ModGroupRenameRequest,
) -> Result<sc_store::ModProjectGroup, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let name = validate_project_name(&request.name)?;
        let existing = store.mod_group_list().map_err(ModProjectError::from)?;
        if existing
            .iter()
            .any(|group| group.name == name && group.id != request.id)
        {
            return Err(ModProjectError::GroupExists(name));
        }
        store
            .mod_group_rename(request.id, &name)
            .map_err(ModProjectError::from)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
    .map_err(CommandError::from)
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn mod_group_delete(
    state: State<'_, AppState>,
    request: ModGroupIdRequest,
) -> Result<(), CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        store
            .mod_group_delete(request.id)
            .map_err(ModProjectError::from)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
    .map_err(CommandError::from)
}

// ── 命令：统计 ──

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModGroupCount {
    pub group_id: Option<i64>,
    pub name: Option<String>,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModStatusCount {
    pub status: String,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModDailyCount {
    /// 当日零点的 epoch 毫秒（UTC 日界，前端按本地时区渲染）。
    pub day_start_ms: i64,
    pub created: u64,
    pub updated: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModProjectStatsResponse {
    pub total: u64,
    pub disk_bytes: u64,
    pub group_counts: Vec<ModGroupCount>,
    pub status_counts: Vec<ModStatusCount>,
    pub recent_activity: Vec<ModDailyCount>,
}

fn disk_usage(path: &Path, depth: usize, budget: &mut usize) -> u64 {
    if depth > DISK_SCAN_MAX_DEPTH || *budget == 0 {
        return 0;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries.flatten() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            total += disk_usage(&entry.path(), depth + 1, budget);
        } else {
            total += metadata.len();
        }
    }
    total
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn mod_project_stats(
    state: State<'_, AppState>,
) -> Result<ModProjectStatsResponse, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let aggregates = store
            .mod_project_aggregates()
            .map_err(ModProjectError::from)?;
        let groups = store.mod_group_list().map_err(ModProjectError::from)?;
        let group_counts = aggregates
            .group_counts
            .into_iter()
            .map(|(group_id, count)| {
                let name = group_id.and_then(|id| {
                    groups
                        .iter()
                        .find(|group| group.id == id)
                        .map(|group| group.name.clone())
                });
                ModGroupCount {
                    group_id,
                    name,
                    count: count as u64,
                }
            })
            .collect();
        let status_counts = aggregates
            .status_counts
            .into_iter()
            .map(|(status, count)| ModStatusCount {
                status,
                count: count as u64,
            })
            .collect();
        // 近 30 天直方：按 UTC 日分桶（含空白天），前端按本地时区渲染标签
        let today = (now_day_ms() / DAY_MS) as usize;
        let mut recent: Vec<ModDailyCount> = (0..ACTIVITY_WINDOW_DAYS)
            .rev()
            .map(|offset| ModDailyCount {
                day_start_ms: (today - offset) as i64 * DAY_MS,
                created: 0,
                updated: 0,
            })
            .collect();
        for (created_at, updated_at) in &aggregates.timestamps {
            for timestamp in [created_at, updated_at] {
                let day = (timestamp / DAY_MS) as usize;
                if day > today {
                    continue;
                }
                let offset = today - day;
                if offset < ACTIVITY_WINDOW_DAYS {
                    if let Some(bucket) = recent.get_mut(ACTIVITY_WINDOW_DAYS - 1 - offset) {
                        if timestamp == created_at {
                            bucket.created += 1;
                        }
                        if timestamp == updated_at {
                            bucket.updated += 1;
                        }
                    }
                }
            }
        }
        let disk_bytes = store
            .studio_config()
            .ok()
            .and_then(|config| config.mod_root)
            .map(|root| {
                let mut budget = DISK_SCAN_MAX_FILES;
                disk_usage(Path::new(&root), 0, &mut budget)
            })
            .unwrap_or(0);
        Ok(ModProjectStatsResponse {
            total: aggregates.total,
            disk_bytes,
            group_counts,
            status_counts,
            recent_activity: recent,
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

fn now_day_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64 / DAY_MS * DAY_MS)
        .unwrap_or(0)
}

#[cfg(test)]
mod deletion_tests {
    use super::*;
    #[test]
    fn deletion_removes_nested_files_and_allows_same_name_and_handles_missing_folder() {
        let root=crate::test_scratch::scratch_base().join(format!("studio-delete-{}",std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let mods=root.join("mods");fs::create_dir_all(mods.join("demo/assets")).unwrap();
        fs::write(mods.join("demo/assets/model.bin"),b"model").unwrap();
        let store=Store::open(root.join("store.db")).unwrap();
        store.set_studio_config(Some(mods.to_str().unwrap()),true).unwrap();
        let input=ModProjectInput{name:"demo".into(),rel_path:"demo".into(),group_id:None,description:None,status:"active".into()};
        let project=store.mod_project_create(&input).unwrap();
        delete_project_files(&store,project.id).unwrap();
        assert!(!mods.join("demo").exists());assert!(store.mod_project_list().unwrap().is_empty());
        fs::create_dir(mods.join("demo")).unwrap();
        let project=store.mod_project_create(&input).unwrap();
        fs::remove_dir(mods.join("demo")).unwrap();
        delete_project_files(&store,project.id).unwrap();
        let mut escaped=input;escaped.rel_path="../outside".into();
        let project=store.mod_project_create(&escaped).unwrap();
        assert!(delete_project_files(&store,project.id).is_err());
        assert!(store.mod_project_get(project.id).is_ok());
    }
}

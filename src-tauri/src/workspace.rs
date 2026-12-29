use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use sc_store::{FolderCacheEntry, Store, StoreError, WorkspaceConfig};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use crate::host::{AppHandle, State};
#[cfg(tauri_host)]
use tauri::Manager;

use crate::activity::{AppState, CommandError};

pub const MAX_MARKDOWN_BYTES: usize = 4 * 1024 * 1024;
/// Code 工作台文本读取上限（与 Markdown 同数量级的防失控闸）。
pub const MAX_CODE_TEXT_BYTES: usize = 4 * 1024 * 1024;
/// Code 树条目预算：模组目录可能数千文件，超出即截断并回报 truncated。
const MAX_CODE_TREE_ENTRIES: usize = 5000;
const MAX_CODE_TREE_DEPTH: usize = 16;
const MAX_PATH_COMPONENT_BYTES: usize = 128;
const MAX_RELATIVE_PATH_BYTES: usize = 512;

#[derive(Debug)]
pub struct WorkspaceManager {
    lock: Mutex<()>,
}

impl WorkspaceManager {
    pub fn new() -> Self {
        Self {
            lock: Mutex::new(()),
        }
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, ()>, WorkspaceError> {
        self.lock.lock().map_err(|_| WorkspaceError::StatePoisoned)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceStatus {
    pub configured: bool,
    pub root_path: Option<String>,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceEntry {
    pub relative_path: String,
    pub kind: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownDocument {
    pub relative_path: String,
    pub content: String,
    pub size: usize,
    pub revision: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRootRequest {
    pub path: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelativePathRequest {
    pub relative_path: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteMarkdownRequest {
    pub relative_path: String,
    pub content: String,
    pub expected_revision: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateMarkdownRequest {
    pub relative_path: String,
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameRequest {
    pub relative_path: String,
    pub new_name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveRequest {
    pub relative_path: String,
    pub target_directory: String,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum WorkspaceError {
    #[error("workspace has not been configured")]
    NotConfigured,
    #[error("studio mod root has not been configured")]
    ModRootNotConfigured,
    #[error("workspace path is invalid: {0}")]
    InvalidPath(String),
    #[error("workspace root is unavailable")]
    RootUnavailable,
    #[error("workspace path escapes the configured root")]
    OutsideRoot,
    #[error("symbolic links and reparse points are not allowed in the workspace path")]
    Symlink,
    #[error("workspace path was not found")]
    NotFound,
    #[error("workspace path is not a directory")]
    NotDirectory,
    #[error("workspace path is not a regular file")]
    NotFile,
    #[error("only Markdown files are supported")]
    NotMarkdown,
    #[error("Markdown content exceeds the {0} byte limit")]
    TooLarge(usize),
    #[error("Markdown revision conflict")]
    RevisionConflict,
    #[error("Markdown file already exists")]
    AlreadyExists,
    #[error("workspace state is unavailable")]
    StatePoisoned,
    #[error("workspace io error: {0}")]
    Io(#[from] io::Error),
    #[error("workspace store error: {0}")]
    Store(#[from] StoreError),
    #[error("Markdown is not valid UTF-8")]
    InvalidUtf8(#[from] std::string::FromUtf8Error),
}

impl WorkspaceError {
    fn code(&self) -> &'static str {
        match self {
            Self::NotConfigured => "workspace_not_configured",
            Self::ModRootNotConfigured => "mod_root_not_configured",
            Self::RootUnavailable => "mod_root_unavailable",
            Self::InvalidPath(_) | Self::NotMarkdown => "invalid_path",
            Self::OutsideRoot | Self::Symlink => "path_forbidden",
            Self::NotFound => "not_found",
            Self::NotDirectory | Self::NotFile => "invalid_type",
            Self::TooLarge(_) => "limit_exceeded",
            Self::RevisionConflict => "revision_conflict",
            Self::AlreadyExists => "already_exists",
            Self::StatePoisoned => "internal_error",
            Self::Io(_) | Self::Store(_) | Self::InvalidUtf8(_) => "workspace_error",
        }
    }
}

impl From<WorkspaceError> for CommandError {
    fn from(error: WorkspaceError) -> Self {
        CommandError::new(error.code(), error.to_string())
    }
}

fn configured_root(store: &Store) -> Result<(PathBuf, WorkspaceConfig), WorkspaceError> {
    let config = store
        .workspace_config()?
        .ok_or(WorkspaceError::NotConfigured)?;
    let root = PathBuf::from(&config.root_path);
    let metadata = fs::symlink_metadata(&root).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            WorkspaceError::RootUnavailable
        } else {
            WorkspaceError::Io(error)
        }
    })?;
    if metadata.file_type().is_symlink() {
        return Err(WorkspaceError::Symlink);
    }
    if !metadata.is_dir() {
        return Err(WorkspaceError::NotDirectory);
    }
    let canonical = fs::canonicalize(root)?;
    Ok((canonical, config))
}

fn validate_relative_path(value: &str, allow_empty: bool) -> Result<PathBuf, WorkspaceError> {
    if value.is_empty() {
        if allow_empty {
            return Ok(PathBuf::new());
        }
        return Err(WorkspaceError::InvalidPath("path cannot be empty".into()));
    }
    if value.len() > MAX_RELATIVE_PATH_BYTES
        || value.contains('\0')
        || value.contains('\\')
        || value.contains(':')
    {
        return Err(WorkspaceError::InvalidPath(
            "path must be a short slash-separated relative path".into(),
        ));
    }
    let mut path = PathBuf::new();
    for component in value.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err(WorkspaceError::InvalidPath(
                "path contains an empty or traversal component".into(),
            ));
        }
        if component.len() > MAX_PATH_COMPONENT_BYTES {
            return Err(WorkspaceError::InvalidPath(
                "path component is too long".into(),
            ));
        }
        path.push(component);
    }
    if path
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(WorkspaceError::InvalidPath(
            "path contains a non-normal component".into(),
        ));
    }
    Ok(path)
}

fn markdown_path(value: &str) -> Result<PathBuf, WorkspaceError> {
    let path = validate_relative_path(value, false)?;
    if !path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.to_ascii_lowercase().ends_with(".md"))
    {
        return Err(WorkspaceError::NotMarkdown);
    }
    Ok(path)
}

fn existing_path(root: &Path, relative: &Path) -> Result<PathBuf, WorkspaceError> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(WorkspaceError::InvalidPath(
                "path contains a non-normal component".into(),
            ));
        };
        current.push(name);
        let metadata = fs::symlink_metadata(&current).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                WorkspaceError::NotFound
            } else {
                WorkspaceError::Io(error)
            }
        })?;
        if metadata.file_type().is_symlink() {
            return Err(WorkspaceError::Symlink);
        }
        let canonical = fs::canonicalize(&current)?;
        if !canonical.starts_with(root) {
            return Err(WorkspaceError::OutsideRoot);
        }
        current = canonical;
    }
    Ok(current)
}

fn existing_parent(root: &Path, relative: &Path) -> Result<PathBuf, WorkspaceError> {
    let Some(parent) = relative
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    else {
        return Ok(root.to_path_buf());
    };
    let path = existing_path(root, parent)?;
    if !path.is_dir() {
        return Err(WorkspaceError::NotDirectory);
    }
    Ok(path)
}

fn revision(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn read_markdown_file(path: &Path) -> Result<(String, usize, String), WorkspaceError> {
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(WorkspaceError::NotFile);
    }
    if metadata.len() > MAX_MARKDOWN_BYTES as u64 {
        return Err(WorkspaceError::TooLarge(MAX_MARKDOWN_BYTES));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize + 1);
    File::open(path)?
        .take((MAX_MARKDOWN_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_MARKDOWN_BYTES {
        return Err(WorkspaceError::TooLarge(MAX_MARKDOWN_BYTES));
    }
    let size = bytes.len();
    let hash = revision(&bytes);
    let content = String::from_utf8(bytes)?;
    Ok((content, size, hash))
}

fn scan_entries(
    root: &Path,
    current: &Path,
    relative: &str,
    entries: &mut Vec<WorkspaceEntry>,
) -> Result<(), WorkspaceError> {
    let mut children = fs::read_dir(current)?.collect::<Result<Vec<_>, _>>()?;
    children.sort_by_key(|entry| entry.file_name());
    for child in children {
        let path = child.path();
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        let name = child.file_name().to_string_lossy().into_owned();
        let is_markdown = name.to_ascii_lowercase().ends_with(".md");
        let child_relative = if relative.is_empty() {
            name
        } else {
            format!("{relative}/{name}")
        };
        if metadata.is_dir() {
            let canonical = fs::canonicalize(&path)?;
            if !canonical.starts_with(root) {
                continue;
            }
            entries.push(WorkspaceEntry {
                relative_path: child_relative.clone(),
                kind: "folder",
            });
            scan_entries(root, &canonical, &child_relative, entries)?;
        } else if metadata.is_file() && is_markdown {
            entries.push(WorkspaceEntry {
                relative_path: child_relative,
                kind: "file",
            });
        }
    }
    Ok(())
}

fn current_time_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn refresh_cache(store: &Store, root: &Path) -> Result<Vec<WorkspaceEntry>, WorkspaceError> {
    let mut entries = Vec::new();
    scan_entries(root, root, "", &mut entries)?;
    let folders = entries
        .iter()
        .filter(|entry| entry.kind == "folder")
        .map(|entry| FolderCacheEntry {
            relative_path: entry.relative_path.clone(),
            readme_relative_path: None,
            last_seen_at: current_time_millis(),
        })
        .collect::<Vec<_>>();
    store.replace_folder_cache(&folders)?;
    Ok(entries)
}

fn write_atomic(target: &Path, bytes: &[u8], replace: bool) -> Result<(), WorkspaceError> {
    crate::atomic_fs::write_atomic(target, bytes, replace).map_err(WorkspaceError::from)
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn workspace_get(state: State<'_, AppState>) -> Result<WorkspaceStatus, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let config = store.workspace_config().map_err(CommandError::from)?;
        let Some(config) = config else {
            return Ok(WorkspaceStatus {
                configured: false,
                root_path: None,
                available: false,
            });
        };
        let root = PathBuf::from(&config.root_path);
        let available = fs::symlink_metadata(&root)
            .is_ok_and(|metadata| metadata.is_dir() && !metadata.file_type().is_symlink());
        Ok(WorkspaceStatus {
            configured: true,
            root_path: Some(config.root_path),
            available,
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn workspace_set_root(
    state: State<'_, AppState>,
    request: WorkspaceRootRequest,
) -> Result<WorkspaceStatus, CommandError> {
    let manager = Arc::clone(&state.workspace);
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let _guard = manager.lock().map_err(CommandError::from)?;
        let path = PathBuf::from(&request.path);
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| CommandError::from(WorkspaceError::Io(error)))?;
        if metadata.file_type().is_symlink() {
            return Err(CommandError::from(WorkspaceError::Symlink));
        }
        if !metadata.is_dir() {
            return Err(CommandError::from(WorkspaceError::NotDirectory));
        }
        let canonical = fs::canonicalize(path)
            .map_err(|error| CommandError::from(WorkspaceError::Io(error)))?;
        let config = store
            .set_workspace_config(&canonical.to_string_lossy())
            .map_err(CommandError::from)?;
        Ok(WorkspaceStatus {
            configured: true,
            root_path: Some(config.root_path),
            available: true,
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn workspace_list(
    state: State<'_, AppState>,
) -> Result<Vec<WorkspaceEntry>, CommandError> {
    let manager = Arc::clone(&state.workspace);
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let _guard = manager.lock().map_err(CommandError::from)?;
        let (root, _) = configured_root(&store).map_err(CommandError::from)?;
        refresh_cache(&store, &root).map_err(CommandError::from)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn workspace_create_folder(
    state: State<'_, AppState>,
    request: RelativePathRequest,
) -> Result<Vec<WorkspaceEntry>, CommandError> {
    let manager = Arc::clone(&state.workspace);
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let _guard = manager.lock().map_err(CommandError::from)?;
        let (root, _) = configured_root(&store).map_err(CommandError::from)?;
        let relative =
            validate_relative_path(&request.relative_path, false).map_err(CommandError::from)?;
        let mut current = root.clone();
        for component in relative.components() {
            let Component::Normal(name) = component else {
                return Err(CommandError::from(WorkspaceError::InvalidPath(
                    "invalid folder path".into(),
                )));
            };
            let next = current.join(name);
            match fs::symlink_metadata(&next) {
                Ok(metadata) if metadata.file_type().is_symlink() => {
                    return Err(CommandError::from(WorkspaceError::Symlink));
                }
                Ok(metadata) if !metadata.is_dir() => {
                    return Err(CommandError::from(WorkspaceError::NotDirectory));
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir(&next)
                    .map_err(|error| CommandError::from(WorkspaceError::Io(error)))?,
                Err(error) => return Err(CommandError::from(WorkspaceError::Io(error))),
            }
            let canonical = fs::canonicalize(&next)
                .map_err(|error| CommandError::from(WorkspaceError::Io(error)))?;
            if !canonical.starts_with(&root) {
                return Err(CommandError::from(WorkspaceError::OutsideRoot));
            }
            current = canonical;
        }
        refresh_cache(&store, &root).map_err(CommandError::from)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn workspace_read_markdown(
    state: State<'_, AppState>,
    request: RelativePathRequest,
) -> Result<MarkdownDocument, CommandError> {
    let manager = Arc::clone(&state.workspace);
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let _guard = manager.lock().map_err(CommandError::from)?;
        let (root, _) = configured_root(&store).map_err(CommandError::from)?;
        let relative = markdown_path(&request.relative_path).map_err(CommandError::from)?;
        let path = existing_path(&root, &relative).map_err(CommandError::from)?;
        let (content, size, revision) = read_markdown_file(&path).map_err(CommandError::from)?;
        Ok(MarkdownDocument {
            relative_path: request.relative_path,
            content,
            size,
            revision,
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn workspace_write_markdown(
    state: State<'_, AppState>,
    request: WriteMarkdownRequest,
) -> Result<MarkdownDocument, CommandError> {
    let manager = Arc::clone(&state.workspace);
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let _guard = manager.lock().map_err(CommandError::from)?;
        let (root, _) = configured_root(&store).map_err(CommandError::from)?;
        let relative = markdown_path(&request.relative_path).map_err(CommandError::from)?;
        let parent = existing_parent(&root, &relative).map_err(CommandError::from)?;
        let target = parent.join(
            relative
                .file_name()
                .ok_or_else(|| CommandError::from(WorkspaceError::NotMarkdown))?,
        );
        let existing = match fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(CommandError::from(WorkspaceError::Symlink));
            }
            Ok(metadata) if !metadata.is_file() => {
                return Err(CommandError::from(WorkspaceError::NotFile));
            }
            Ok(_) => Some(read_markdown_file(&target).map_err(CommandError::from)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(CommandError::from(WorkspaceError::Io(error))),
        };
        if let Some((_, _, actual)) = &existing {
            if request.expected_revision.as_deref() != Some(actual.as_str()) {
                return Err(CommandError::from(WorkspaceError::RevisionConflict));
            }
        } else if request.expected_revision.is_some() {
            return Err(CommandError::from(WorkspaceError::RevisionConflict));
        }
        let bytes = request.content.as_bytes();
        if bytes.len() > MAX_MARKDOWN_BYTES {
            return Err(CommandError::from(WorkspaceError::TooLarge(
                MAX_MARKDOWN_BYTES,
            )));
        }
        write_atomic(&target, bytes, existing.is_some()).map_err(CommandError::from)?;
        Ok(MarkdownDocument {
            relative_path: request.relative_path,
            content: request.content.clone(),
            size: bytes.len(),
            revision: revision(bytes),
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn workspace_create_markdown(
    state: State<'_, AppState>,
    request: CreateMarkdownRequest,
) -> Result<MarkdownDocument, CommandError> {
    let manager = Arc::clone(&state.workspace);
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let _guard = manager.lock().map_err(CommandError::from)?;
        let (root, _) = configured_root(&store).map_err(CommandError::from)?;
        let relative = markdown_path(&request.relative_path).map_err(CommandError::from)?;
        let parent = existing_parent(&root, &relative).map_err(CommandError::from)?;
        let target = parent.join(
            relative
                .file_name()
                .ok_or_else(|| CommandError::from(WorkspaceError::NotMarkdown))?,
        );
        if fs::symlink_metadata(&target).is_ok() {
            return Err(CommandError::from(WorkspaceError::AlreadyExists));
        }
        let bytes = request.content.as_bytes();
        if bytes.len() > MAX_MARKDOWN_BYTES {
            return Err(CommandError::from(WorkspaceError::TooLarge(
                MAX_MARKDOWN_BYTES,
            )));
        }
        write_atomic(&target, bytes, false).map_err(CommandError::from)?;
        Ok(MarkdownDocument {
            relative_path: request.relative_path,
            content: request.content.clone(),
            size: bytes.len(),
            revision: revision(bytes),
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

fn resolve_entry(root: &Path, relative: &str) -> Result<PathBuf, WorkspaceError> {
    let path = validate_relative_path(relative, false)?;
    let full = existing_path(root, &path)?;
    Ok(full)
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn workspace_rename(
    state: State<'_, AppState>,
    request: RenameRequest,
) -> Result<Vec<WorkspaceEntry>, CommandError> {
    let manager = Arc::clone(&state.workspace);
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let _guard = manager.lock().map_err(CommandError::from)?;
        let (root, _) = configured_root(&store).map_err(CommandError::from)?;
        let source = resolve_entry(&root, &request.relative_path).map_err(CommandError::from)?;
        let name = validate_relative_path(&request.new_name, false).map_err(CommandError::from)?;
        if name.components().count() != 1 {
            return Err(CommandError::from(WorkspaceError::InvalidPath(
                "name must be a single path component".into(),
            )));
        }
        let parent = source.parent().ok_or_else(|| {
            CommandError::from(WorkspaceError::InvalidPath("entry has no parent".into()))
        })?;
        let target = parent.join(&name);
        if fs::symlink_metadata(&target).is_ok() {
            return Err(CommandError::from(WorkspaceError::AlreadyExists));
        }
        fs::rename(&source, &target)
            .map_err(|error| CommandError::from(WorkspaceError::Io(error)))?;
        refresh_cache(&store, &root).map_err(CommandError::from)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn workspace_move(
    state: State<'_, AppState>,
    request: MoveRequest,
) -> Result<Vec<WorkspaceEntry>, CommandError> {
    let manager = Arc::clone(&state.workspace);
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let _guard = manager.lock().map_err(CommandError::from)?;
        let (root, _) = configured_root(&store).map_err(CommandError::from)?;
        let source = resolve_entry(&root, &request.relative_path).map_err(CommandError::from)?;
        let target_directory =
            validate_relative_path(&request.target_directory, true).map_err(CommandError::from)?;
        let target_directory = if target_directory.as_os_str().is_empty() {
            root.clone()
        } else {
            existing_path(&root, &target_directory).map_err(CommandError::from)?
        };
        if !target_directory.is_dir() {
            return Err(CommandError::from(WorkspaceError::NotDirectory));
        }
        let name = source.file_name().ok_or_else(|| {
            CommandError::from(WorkspaceError::InvalidPath("entry has no name".into()))
        })?;
        let target = target_directory.join(name);
        if source.starts_with(&target) {
            return Err(CommandError::from(WorkspaceError::InvalidPath(
                "cannot move an entry into itself".into(),
            )));
        }
        if target.starts_with(&source) {
            return Err(CommandError::from(WorkspaceError::InvalidPath(
                "cannot move an entry into its own subtree".into(),
            )));
        }
        if fs::symlink_metadata(&target).is_ok() {
            return Err(CommandError::from(WorkspaceError::AlreadyExists));
        }
        fs::rename(&source, &target)
            .map_err(|error| CommandError::from(WorkspaceError::Io(error)))?;
        refresh_cache(&store, &root).map_err(CommandError::from)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

// ── 内部目录迁移（2026-10-29 目录治理）：历史数据同步 ──
//
// 启动时未配置的工作区根自动落到 exe 目录 docs/（internal_dirs）。历史
// 用户配置的旧根目录保持不动，由「同步历史数据」按钮一次性把内容拷入
// 内部目录后再切换配置——拷贝为合并语义（目标已存在条目跳过），符号
// 链接一律跳过，与工作区其余安全口径一致。

/// 同步遍历预算（文件+目录总数），超出即报错（宁可失败不可静默截断）。
const LEGACY_SYNC_BUDGET: usize = 20_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacySyncStatus {
    /// 新内部目录。
    pub internal_dir: String,
    /// 当前配置指向的旧目录；等于内部目录 = 无历史（前端隐藏按钮）。
    pub legacy_dir: Option<String>,
    /// 旧目录存在且有待同步条目（按钮置灰依据）。
    pub can_sync: bool,
    /// 待同步条目数（顶层可见条目）。
    pub pending_count: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacySyncOutcome {
    pub copied_count: u64,
    /// 同步后的最新状态（配置已切到内部目录，can_sync 恒为 false）。
    pub status: LegacySyncStatus,
}

/// 递归拷贝目录（合并语义）：目标已存在条目跳过，符号链接跳过；
/// 返回拷贝的条目数（文件+目录）。预算耗尽报错，不静默截断。
pub fn copy_tree_merge(
    source: &Path,
    target: &Path,
    budget: &mut usize,
) -> Result<u64, WorkspaceError> {
    if *budget == 0 {
        return Err(WorkspaceError::InvalidPath("sync budget exhausted".into()));
    }
    *budget -= 1;
    let mut copied = 0u64;
    if !target.is_dir() {
        fs::create_dir(target)?;
        copied += 1;
    }
    let mut children = fs::read_dir(source)?.collect::<Result<Vec<_>, _>>()?;
    children.sort_by_key(|entry| entry.file_name());
    for child in children {
        if *budget == 0 {
            return Err(WorkspaceError::InvalidPath("sync budget exhausted".into()));
        }
        *budget -= 1;
        let path = child.path();
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        let dest = target.join(child.file_name());
        if metadata.is_dir() {
            copied += copy_tree_merge(&path, &dest, budget)?;
        } else if metadata.is_file() && !dest.exists() {
            fs::copy(&path, &dest)?;
            copied += 1;
        }
    }
    Ok(copied)
}

/// 目录内容计数：跳过符号链接；`count` 决定条目口径（文档工作区只数
/// 文件夹与 .md，与 scan_entries 一致；模组根数全部顶层条目）。
pub fn legacy_pending_count(root: &Path, count: impl Fn(&fs::DirEntry, bool) -> bool) -> u64 {
    let Ok(children) = fs::read_dir(root) else {
        return 0;
    };
    children
        .flatten()
        .filter(|entry| {
            fs::symlink_metadata(entry.path())
                .map(|metadata| {
                    !metadata.file_type().is_symlink() && count(entry, metadata.is_dir())
                })
                .unwrap_or(false)
        })
        .count() as u64
}

pub fn legacy_status(
    internal: &Path,
    configured: Option<String>,
    pending_of: impl Fn(&Path) -> u64,
) -> LegacySyncStatus {
    let internal_dir = internal.to_string_lossy().into_owned();
    let Some(legacy) = configured else {
        return LegacySyncStatus {
            internal_dir,
            legacy_dir: None,
            can_sync: false,
            pending_count: 0,
        };
    };
    let legacy_path = PathBuf::from(&legacy);
    // 同目录（已迁移/全新安装）或内部目录嵌在旧目录内（无法安全拷贝）
    // 时都视为无历史；canonical 比对跨大小写/分隔符稳定。
    let same = fs::canonicalize(&legacy_path)
        .map(|canonical| canonical == internal)
        .unwrap_or(false);
    let nested = internal.starts_with(&legacy_path);
    let (can_sync, pending_count) = if same || nested || !legacy_path.is_dir() {
        (false, 0)
    } else {
        let pending = pending_of(&legacy_path);
        (pending > 0, pending)
    };
    LegacySyncStatus {
        internal_dir,
        legacy_dir: Some(legacy),
        can_sync,
        pending_count,
    }
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn workspace_legacy_status(
    state: State<'_, AppState>,
) -> Result<LegacySyncStatus, CommandError> {
    let store = Arc::clone(&state.store);
    let app = state.app.clone();
    crate::host::spawn_blocking(move || {
        let internal = crate::internal_dirs::docs_dir(&app)
            .map_err(|error| CommandError::internal(error.to_string()))?;
        let configured = store
            .workspace_config()
            .map_err(CommandError::from)?
            .map(|config| config.root_path);
        Ok(legacy_status(&internal, configured, |legacy| {
            // 口径与 scan_entries 一致：文件夹 + .md 文件
            let mut entries = Vec::new();
            if fs::canonicalize(legacy)
                .ok()
                .and_then(|canonical| scan_entries(&canonical, &canonical, "", &mut entries).ok())
                .is_some()
            {
                entries.len() as u64
            } else {
                0
            }
        }))
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn workspace_sync_legacy(
    state: State<'_, AppState>,
) -> Result<LegacySyncOutcome, CommandError> {
    let manager = Arc::clone(&state.workspace);
    let store = Arc::clone(&state.store);
    let app = state.app.clone();
    crate::host::spawn_blocking(move || {
        let _guard = manager.lock().map_err(CommandError::from)?;
        let internal = crate::internal_dirs::docs_dir(&app)
            .map_err(|error| CommandError::internal(error.to_string()))?;
        let legacy = store
            .workspace_config()
            .map_err(CommandError::from)?
            .ok_or(CommandError::from(WorkspaceError::NotConfigured))?
            .root_path;
        let canonical_legacy = fs::canonicalize(&legacy)
            .map_err(|error| CommandError::from(WorkspaceError::Io(error)))?;
        if canonical_legacy == internal || internal.starts_with(&canonical_legacy) {
            return Err(CommandError::from(WorkspaceError::InvalidPath(
                "refusing to sync the internal folder into itself".into(),
            )));
        }
        let mut budget = LEGACY_SYNC_BUDGET;
        let copied_count = copy_tree_merge(&canonical_legacy, &internal, &mut budget)
            .map_err(CommandError::from)?;
        store
            .set_workspace_config(&internal.to_string_lossy())
            .map_err(CommandError::from)?;
        refresh_cache(&store, &internal).map_err(CommandError::from)?;
        Ok(LegacySyncOutcome {
            copied_count,
            status: LegacySyncStatus {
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

// ── Code 工作台（M-CM1）：模组项目文件夹的通用文件浏览/读写 ──
//
// root = studio_config.mod_root 下的项目文件夹（模组列表「开发」按钮进入）。
// 安全防护与 Markdown 工作区同源：`validate_relative_path` 拒绝越界分量，
// `existing_path` 逐级校验符号链接并 canonicalize 归属，写入走 `write_atomic`。

/// 项目 root 解析：modRoot（存在、非符号链接、canonicalize）→ 项目相对路径
/// （同一套逐级防护）且必须是目录。供 `code_*` 命令与
/// `asset_dependencies` 同步共用。
/// Windows canonicalize 会带 \\?\ 前缀（UNC 为 \\?\UNC\）；还原常规形式。
fn strip_extended_prefix(text: &str) -> String {
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    text.strip_prefix(r"\\?\")
        .map(str::to_string)
        .unwrap_or_else(|| text.to_string())
}

pub(crate) fn code_root(store: &Store, project: &str) -> Result<PathBuf, WorkspaceError> {
    let config = store.studio_config()?;
    let Some(mod_root) = config.mod_root else {
        return Err(WorkspaceError::ModRootNotConfigured);
    };
    let metadata = fs::symlink_metadata(&mod_root).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            WorkspaceError::RootUnavailable
        } else {
            WorkspaceError::Io(error)
        }
    })?;
    if metadata.file_type().is_symlink() {
        return Err(WorkspaceError::Symlink);
    }
    if !metadata.is_dir() {
        return Err(WorkspaceError::NotDirectory);
    }
    let canonical_root = fs::canonicalize(mod_root)?;
    let project_relative = validate_relative_path(project, false)?;
    let project_dir = existing_path(&canonical_root, &project_relative)?;
    if !project_dir.is_dir() {
        return Err(WorkspaceError::NotFound);
    }
    Ok(project_dir)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeProjectRequest {
    /// 项目文件夹相对 modRoot 的路径（mod_projects.rel_path）。
    pub project: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodePathRequest {
    pub project: String,
    pub relative_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeTreeNode {
    pub name: String,
    pub relative_path: String,
    pub kind: &'static str,
    /// 文件字节大小；folder 为 None。
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub children: Vec<CodeTreeNode>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeTreeResponse {
    pub root_path: String,
    pub file_count: usize,
    pub folder_count: usize,
    /// true = 条目超出预算或深度上限，树被截断。
    pub truncated: bool,
    pub entries: Vec<CodeTreeNode>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeTextDocument {
    pub relative_path: String,
    pub content: String,
    pub size: usize,
    pub revision: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeWriteTextRequest {
    pub project: String,
    pub relative_path: String,
    pub content: String,
    /// 乐观锁：与当前内容的 sha256 不一致即拒绝（None = 允许新建）。
    #[serde(default)]
    pub expected_revision: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodePackageTypeInfo {
    pub type_id: u32,
    /// 语义名（verified 实证表 → s3db 注册表 → hex 回退）。
    pub name: String,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodePackageInfo {
    pub relative_path: String,
    /// 磁盘文件大小。
    pub size: u64,
    pub entry_count: usize,
    /// 条目解压尺寸合计（DBPF index 视角）。
    pub decompressed_total: u64,
    /// 类型直方图（按数量降序，取前 12）。
    pub types: Vec<CodePackageTypeInfo>,
}

#[derive(Default)]
struct CodeScanBudget {
    remaining: usize,
    truncated: bool,
}

fn scan_code_dir(
    root: &Path,
    current: &Path,
    relative: &str,
    depth: usize,
    budget: &mut CodeScanBudget,
) -> Result<Vec<CodeTreeNode>, WorkspaceError> {
    let mut children = fs::read_dir(current)?.collect::<Result<Vec<_>, _>>()?;
    children.sort_by_key(|entry| entry.file_name());
    let mut nodes = Vec::new();
    for child in children {
        if budget.remaining == 0 {
            budget.truncated = true;
            break;
        }
        let path = child.path();
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        let name = child.file_name().to_string_lossy().into_owned();
        let child_relative = if relative.is_empty() {
            name.clone()
        } else {
            format!("{relative}/{name}")
        };
        budget.remaining -= 1;
        if metadata.is_dir() {
            let canonical = fs::canonicalize(&path)?;
            if !canonical.starts_with(root) {
                continue;
            }
            let grandchildren = if depth >= MAX_CODE_TREE_DEPTH {
                budget.truncated = true;
                Vec::new()
            } else {
                scan_code_dir(root, &canonical, &child_relative, depth + 1, budget)?
            };
            nodes.push(CodeTreeNode {
                name,
                relative_path: child_relative,
                kind: "folder",
                size: None,
                children: grandchildren,
            });
        } else if metadata.is_file() {
            nodes.push(CodeTreeNode {
                name,
                relative_path: child_relative,
                kind: "file",
                size: Some(metadata.len()),
                children: Vec::new(),
            });
        }
    }
    // 目录优先、组内按名排序（sort_by_key 稳定，保持既有名序）。
    nodes.sort_by_key(|node| (node.kind != "folder", node.name.clone()));
    Ok(nodes)
}

fn count_code_entries(nodes: &[CodeTreeNode]) -> (usize, usize) {
    let mut files = 0;
    let mut folders = 0;
    for node in nodes {
        if node.kind == "folder" {
            folders += 1;
            let (f, d) = count_code_entries(&node.children);
            files += f;
            folders += d;
        } else {
            files += 1;
        }
    }
    (files, folders)
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn code_tree(
    app: AppHandle,
    state: State<'_, AppState>,
    request: CodeProjectRequest,
) -> Result<CodeTreeResponse, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let root = code_root(&store, &request.project).map_err(CommandError::from)?;
        // asset 协议 scope 是运行时白名单（tauri.conf 仅 $TEMP）：项目目录
        // 动态放行，否则前端 convertFileSrc 预览一律 403（2026-11-07 实证）。
        #[cfg(tauri_host)]
        let _ = app.asset_protocol_scope().allow_directory(&root, true);
        let mut budget = CodeScanBudget {
            remaining: MAX_CODE_TREE_ENTRIES,
            truncated: false,
        };
        let entries =
            scan_code_dir(&root, &root, "", 0, &mut budget).map_err(CommandError::from)?;
        let (file_count, folder_count) = count_code_entries(&entries);
        Ok(CodeTreeResponse {
            root_path: strip_extended_prefix(&root.to_string_lossy()).replace('\\', "/"),
            file_count,
            folder_count,
            truncated: budget.truncated,
            entries,
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn code_read_text(
    state: State<'_, AppState>,
    request: CodePathRequest,
) -> Result<CodeTextDocument, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let root = code_root(&store, &request.project).map_err(CommandError::from)?;
        let relative =
            validate_relative_path(&request.relative_path, false).map_err(CommandError::from)?;
        let path = existing_path(&root, &relative).map_err(CommandError::from)?;
        if !path.is_file() {
            return Err(CommandError::from(WorkspaceError::NotFile));
        }
        let metadata =
            fs::metadata(&path).map_err(|error| CommandError::from(WorkspaceError::Io(error)))?;
        if metadata.len() > MAX_CODE_TEXT_BYTES as u64 {
            return Err(CommandError::from(WorkspaceError::TooLarge(
                MAX_CODE_TEXT_BYTES,
            )));
        }
        let mut bytes = Vec::with_capacity(metadata.len() as usize + 1);
        File::open(&path)
            .map_err(|error| CommandError::from(WorkspaceError::Io(error)))?
            .take((MAX_CODE_TEXT_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|error| CommandError::from(WorkspaceError::Io(error)))?;
        if bytes.len() > MAX_CODE_TEXT_BYTES {
            return Err(CommandError::from(WorkspaceError::TooLarge(
                MAX_CODE_TEXT_BYTES,
            )));
        }
        let content = String::from_utf8(bytes)
            .map_err(|error| CommandError::from(WorkspaceError::InvalidUtf8(error)))?;
        let document_revision = revision(content.as_bytes());
        Ok(CodeTextDocument {
            relative_path: request.relative_path,
            content,
            size: metadata.len() as usize,
            revision: document_revision,
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeExplorerRequest {
    pub project: String,
    pub relative_path: Option<String>,
}

/// 在系统文件管理器中打开项目目录或定位其中的文件。
#[cfg_attr(tauri_host, tauri::command)]
pub async fn code_open_in_explorer(
    state: State<'_, AppState>,
    request: CodeExplorerRequest,
) -> Result<(), CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let root = code_root(&store, &request.project).map_err(CommandError::from)?;
        let result = match request.relative_path {
            None => open_path_in_file_manager(&root),
            Some(relative) => {
                let relative = validate_relative_path(&relative, false).map_err(CommandError::from)?;
                let file = existing_path(&root, &relative).map_err(CommandError::from)?;
                // A map resource build may produce a save directory instead of a file.
                if file.is_dir() {
                    open_path_in_file_manager(&file)
                } else if file.is_file() {
                    reveal_file_in_file_manager(&file)
                } else {
                    Err(WorkspaceError::NotFound)
                }
            }
        };
        result.map_err(CommandError::from)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

fn reveal_file_in_file_manager(path: &Path) -> Result<(), WorkspaceError> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let path = strip_extended_prefix(&path.to_string_lossy());
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{path}\""))
            .spawn()
            .map_err(WorkspaceError::Io)?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map_err(WorkspaceError::Io)?;
        Ok(())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        open_path_in_file_manager(path.parent().ok_or(WorkspaceError::NotFound)?)
    }
}

fn open_path_in_file_manager(path: &Path) -> Result<(), WorkspaceError> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(strip_extended_prefix(&path.to_string_lossy()))
            .spawn()
            .map_err(WorkspaceError::Io)?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map_err(WorkspaceError::Io)?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(WorkspaceError::Io)?;
        return Ok(());
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", unix)))]
    {
        let _ = path;
        Err(WorkspaceError::Io(io::Error::other(
            "open in file manager is not supported on this platform",
        )))
    }
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn code_write_text(
    state: State<'_, AppState>,
    request: CodeWriteTextRequest,
) -> Result<CodeTextDocument, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let root = code_root(&store, &request.project).map_err(CommandError::from)?;
        let relative =
            validate_relative_path(&request.relative_path, false).map_err(CommandError::from)?;
        let parent = existing_parent(&root, &relative).map_err(CommandError::from)?;
        let target = parent.join(
            relative
                .file_name()
                .ok_or_else(|| CommandError::from(WorkspaceError::NotFound))?,
        );
        let existing = match fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(CommandError::from(WorkspaceError::Symlink));
            }
            Ok(metadata) if !metadata.is_file() => {
                return Err(CommandError::from(WorkspaceError::NotFile));
            }
            Ok(_) => {
                let mut bytes = Vec::new();
                File::open(&target)
                    .map_err(|error| CommandError::from(WorkspaceError::Io(error)))?
                    .read_to_end(&mut bytes)
                    .map_err(|error| CommandError::from(WorkspaceError::Io(error)))?;
                Some(revision(&bytes))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(CommandError::from(WorkspaceError::Io(error))),
        };
        if let Some(actual) = &existing {
            if request.expected_revision.as_deref() != Some(actual.as_str()) {
                return Err(CommandError::from(WorkspaceError::RevisionConflict));
            }
        }
        let bytes = request.content.as_bytes();
        if bytes.len() > MAX_CODE_TEXT_BYTES {
            return Err(CommandError::from(WorkspaceError::TooLarge(
                MAX_CODE_TEXT_BYTES,
            )));
        }
        write_atomic(&target, bytes, existing.is_some()).map_err(CommandError::from)?;
        Ok(CodeTextDocument {
            relative_path: request.relative_path,
            content: request.content.clone(),
            size: bytes.len(),
            revision: revision(bytes),
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

/// 删除项目内单个文件（mod 工作台移除导入资产用）。仅允许常规文件，
/// 符号链接/目录一律拒绝；文件不存在视为已删除（幂等）。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeDeleteFileRequest {
    pub project: String,
    pub relative_path: String,
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn code_delete_file(
    state: State<'_, AppState>,
    request: CodeDeleteFileRequest,
) -> Result<(), CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let root = code_root(&store, &request.project).map_err(CommandError::from)?;
        let relative =
            validate_relative_path(&request.relative_path, false).map_err(CommandError::from)?;
        let parent = existing_parent(&root, &relative).map_err(CommandError::from)?;
        let target = parent.join(
            relative
                .file_name()
                .ok_or_else(|| CommandError::from(WorkspaceError::NotFound))?,
        );
        match fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                Err(CommandError::from(WorkspaceError::Symlink))
            }
            Ok(metadata) if !metadata.is_file() => Err(CommandError::from(WorkspaceError::NotFile)),
            Ok(_) => fs::remove_file(&target)
                .map_err(|error| CommandError::from(WorkspaceError::Io(error))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(CommandError::from(WorkspaceError::Io(error))),
        }
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

/// DBPF 容器独立打开统计（不进 PackageManager）：条目数、解压总量、类型直方图。
/// registry 缺省时名称回退 verified 实证表 → hex。
fn code_package_stats(
    path: &Path,
    registry: Option<&sc_registry::Registry>,
) -> Result<(usize, u64, Vec<CodePackageTypeInfo>), WorkspaceError> {
    let package = dbpf::Package::open(path)
        .map_err(|error| WorkspaceError::InvalidPath(error.to_string()))?;
    let mut histogram: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    let mut decompressed_total = 0u64;
    for entry in package.entries() {
        *histogram.entry(entry.id.type_id).or_insert(0) += 1;
        decompressed_total += u64::from(entry.decompressed_size);
    }
    let mut types: Vec<CodePackageTypeInfo> = histogram
        .into_iter()
        .map(|(type_id, count)| {
            let name = crate::package_service::verified_type_name(type_id)
                .map(str::to_string)
                .unwrap_or_else(|| {
                    registry
                        .map(|registry| registry.type_name(type_id))
                        .unwrap_or_else(|| format!("{type_id:08X}"))
                });
            CodePackageTypeInfo {
                type_id,
                name,
                count,
            }
        })
        .collect();
    types.sort_by(|a, b| b.count.cmp(&a.count).then(a.type_id.cmp(&b.type_id)));
    types.truncate(12);
    Ok((package.entries().len(), decompressed_total, types))
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn code_package_info(
    state: State<'_, AppState>,
    request: CodePathRequest,
) -> Result<CodePackageInfo, CommandError> {
    let store = Arc::clone(&state.store);
    let packages = Arc::clone(&state.packages);
    let bundled = crate::package_service::bundled_registry_path(&state.app);
    crate::host::spawn_blocking(move || {
        let root = code_root(&store, &request.project).map_err(CommandError::from)?;
        let relative =
            validate_relative_path(&request.relative_path, false).map_err(CommandError::from)?;
        let path = existing_path(&root, &relative).map_err(CommandError::from)?;
        if !path.is_file() {
            return Err(CommandError::from(WorkspaceError::NotFile));
        }
        let size = fs::metadata(&path)
            .map_err(|error| CommandError::from(WorkspaceError::Io(error)))?
            .len();
        // 临时挂独立包取注册表语义名（不进 PackageManager 常驻）。
        let standalone = dbpf::Package::open(&path)
            .map_err(|error| CommandError::from(WorkspaceError::InvalidPath(error.to_string())))?;
        let registry = crate::package_service::package_registry(
            &store,
            &packages,
            &standalone,
            bundled.as_deref(),
        );
        let (entry_count, decompressed_total, types) =
            code_package_stats(&path, registry.as_deref()).map_err(CommandError::from)?;
        Ok(CodePackageInfo {
            relative_path: request.relative_path,
            size,
            entry_count,
            decompressed_total,
            types,
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

// ── Package 双栏：资源列表 + 资源预览 ──

/// 单包资源列表上限（模组包通常几十条；超出截断并回报）。
const CODE_PACKAGE_ENTRIES_MAX: usize = 1000;
/// 资源预览读取上限。
const CODE_RESOURCE_PREVIEW_MAX: usize = 512 * 1024;
/// hex 预览截取字节数。
const CODE_HEX_PREVIEW_BYTES: usize = 512;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodePackageEntryDto {
    pub type_id: u32,
    pub group_id: u32,
    pub instance_id: u32,
    pub decompressed_size: u64,
    /// property 资源的语义子类型（与包浏览 ResourceSummary.semantic 同源）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic: Option<crate::package_service::SemanticTagDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodePropertyEntryDto {
    pub hash: u32,
    pub type_name: String,
    pub value: String,
    pub array_len: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeResourcePreview {
    /// "property"（property 条目表）| "text"（UTF-8 文本）| "hex"（hex dump）。
    pub kind: &'static str,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<CodePropertyEntryDto>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hex_dump: Option<String>,
    /// true = 内容超出预览上限，仅展示前段。
    pub truncated: bool,
}

fn open_mod_package(path: &Path) -> Result<dbpf::Package, WorkspaceError> {
    dbpf::Package::open(path).map_err(|error| WorkspaceError::InvalidPath(error.to_string()))
}

/// property 条目内容解析的语义判定上限（超出后仅 group 查表，不再读文件）。
const CODE_SEMANTIC_PARSE_MAX: usize = 200;

fn code_package_entry_list(path: &Path) -> Result<Vec<CodePackageEntryDto>, WorkspaceError> {
    let package = open_mod_package(path)?;
    let mut parsed_for_semantic = 0usize;
    let mut entries: Vec<CodePackageEntryDto> = package
        .entries()
        .iter()
        .map(|entry| {
            // 语义标签与包浏览 ResourceSummary.semantic 同口径：
            // group 低 16 位已归属家族直接查表；Other 桶才解析内容判定。
            let semantic = if entry.id.type_id == sc_properties::PROPERTY_RESOURCE_TYPE {
                let by_group = sc_properties::property_semantic_by_group(entry.id.group);
                if by_group != sc_properties::PropertySemantic::Other {
                    Some(crate::package_service::SemanticTagDto::from(by_group))
                } else if parsed_for_semantic < CODE_SEMANTIC_PARSE_MAX {
                    parsed_for_semantic += 1;
                    package
                        .read(entry)
                        .ok()
                        .and_then(|data| sc_properties::PropertyFile::parse(&data).ok())
                        .map(|file| sc_properties::property_semantic(&file, entry.id.group))
                        .map(crate::package_service::SemanticTagDto::from)
                } else {
                    None
                }
            } else {
                None
            };
            CodePackageEntryDto {
                type_id: entry.id.type_id,
                group_id: entry.id.group,
                instance_id: entry.id.instance,
                decompressed_size: u64::from(entry.decompressed_size),
                semantic,
            }
        })
        .collect();
    entries.sort_by(|a, b| {
        a.type_id
            .cmp(&b.type_id)
            .then(a.instance_id.cmp(&b.instance_id))
    });
    entries.truncate(CODE_PACKAGE_ENTRIES_MAX);
    Ok(entries)
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn code_package_entries(
    state: State<'_, AppState>,
    request: CodePathRequest,
) -> Result<Vec<CodePackageEntryDto>, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let root = code_root(&store, &request.project).map_err(CommandError::from)?;
        let relative =
            validate_relative_path(&request.relative_path, false).map_err(CommandError::from)?;
        let path = existing_path(&root, &relative).map_err(CommandError::from)?;
        code_package_entry_list(&path).map_err(CommandError::from)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn code_package_observable_units(
    state: State<'_, AppState>,
    request: CodePathRequest,
    unit_entry: Option<u32>,
) -> Result<Vec<u32>, CommandError> {
    use crate::asset_build_m1::menu::{MENU_GROUP, PROPERTY_TYPE, UNIT_GROUP};
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let root = code_root(&store, &request.project).map_err(CommandError::from)?;
        let relative =
            validate_relative_path(&request.relative_path, false).map_err(CommandError::from)?;
        let path = existing_path(&root, &relative).map_err(CommandError::from)?;
        let package = open_mod_package(&path).map_err(CommandError::from)?;
        let mut ids: Vec<_> = package.entries().iter().filter_map(|entry| {
            let id = entry.id;
            (id.type_id == PROPERTY_TYPE && id.group == UNIT_GROUP
                && package.entry(dbpf::ResourceId { group: MENU_GROUP, ..id }).is_some())
                .then_some(id.instance)
        }).collect();
        ids.sort_unstable();
        ids.dedup();
        if let Some(host) = unit_entry {
            use sc_properties::{Kind, PropertyFile, Value};
            if !ids.contains(&host) {
                return Err(CommandError::new("asset_capture_host_missing", "Build package does not contain the selected building"));
            }
            let mut members = vec![host];
            let mut index = 0;
            while let Some(&instance) = members.get(index) {
                index += 1;
                let id = dbpf::ResourceId { type_id: PROPERTY_TYPE, group: UNIT_GROUP, instance };
                let entry = package.entry(id).expect("member in package");
                let bytes = package.read(entry).map_err(|error| CommandError::internal(error.to_string()))?;
                let unit = PropertyFile::parse(&bytes).map_err(|error| CommandError::internal(error.to_string()))?;
                if let Some(Kind::Array(values)) = unit.get(0x07E0_AD0A).map(|p| &p.kind) {
                    for value in values {
                        if let Value::Key(key) = value
                            && [0, UNIT_GROUP].contains(&key.group)
                            && [0, PROPERTY_TYPE].contains(&key.type_id)
                            && package.entry(dbpf::ResourceId { instance: key.instance, ..id }).is_some()
                            && !members.contains(&key.instance)
                        {
                            members.push(key.instance);
                        }
                    }
                }
                if members.len() > 64 {
                    return Err(CommandError::new("asset_capture_member_limit", "Build package has more than 64 observable components"));
                }
            }
            return Ok(members);
        }
        Ok(ids)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

fn code_resource_preview_data(
    path: &Path,
    target: dbpf::ResourceId,
) -> Result<CodeResourcePreview, WorkspaceError> {
    let package = open_mod_package(path)?;
    // 精确 TGI 优先，退化按 type+instance（与 SCP 定位口径一致）。
    let entry = package
        .entries()
        .iter()
        .find(|entry| {
            entry.id.type_id == target.type_id
                && entry.id.group == target.group
                && entry.id.instance == target.instance
        })
        .or_else(|| {
            package.entries().iter().find(|entry| {
                entry.id.type_id == target.type_id && entry.id.instance == target.instance
            })
        })
        .ok_or(WorkspaceError::NotFound)?;
    let size = u64::from(entry.decompressed_size);
    let data = package
        .read(entry)
        .map_err(|error| WorkspaceError::InvalidPath(error.to_string()))?;
    const PROPERTY_TYPE: u32 = 0x00B1_B104;
    if entry.id.type_id == PROPERTY_TYPE {
        let file = sc_properties::PropertyFile::parse(&data)
            .map_err(|error| WorkspaceError::InvalidPath(error.to_string()))?;
        let entries = file
            .values
            .iter()
            .map(|property| {
                let (value, array_len) =
                    crate::package_service::property_value_text(&property.kind);
                CodePropertyEntryDto {
                    hash: property.hash,
                    type_name: property.prop_type.name().to_string(),
                    value,
                    array_len,
                }
            })
            .collect();
        return Ok(CodeResourcePreview {
            kind: "property",
            size,
            entries: Some(entries),
            content: None,
            hex_dump: None,
            truncated: false,
        });
    }
    // 文本启发：严格 UTF-8 且不含 NUL → 文本预览。
    if data.len() <= CODE_RESOURCE_PREVIEW_MAX {
        if let Ok(text) = std::str::from_utf8(&data) {
            if !text.contains('\0') {
                return Ok(CodeResourcePreview {
                    kind: "text",
                    size,
                    entries: None,
                    content: Some(text.to_owned()),
                    hex_dump: None,
                    truncated: false,
                });
            }
        }
    }
    // hex dump（前 512 字节，16 字节/行：偏移 + hex + ASCII）。
    let take = data.len().min(CODE_HEX_PREVIEW_BYTES);
    let mut dump = String::new();
    for row in (0..take).step_by(16) {
        let end = (row + 16).min(take);
        let chunk = &data[row..end];
        let hex: String = chunk
            .iter()
            .map(|byte| format!("{byte:02x} "))
            .collect::<String>()
            .trim_end()
            .to_string();
        let ascii: String = chunk
            .iter()
            .map(|byte| {
                if (0x20..0x7f).contains(byte) {
                    *byte as char
                } else {
                    '.'
                }
            })
            .collect();
        dump.push_str(&format!("{row:08x}  {hex:<47}  {ascii}\n"));
    }
    Ok(CodeResourcePreview {
        kind: "hex",
        size,
        entries: None,
        content: None,
        hex_dump: Some(dump),
        truncated: data.len() > take,
    })
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn code_resource_preview(
    state: State<'_, AppState>,
    request: CodePathRequest,
    type_id: u32,
    group_id: u32,
    instance_id: u32,
) -> Result<CodeResourcePreview, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let root = code_root(&store, &request.project).map_err(CommandError::from)?;
        let relative =
            validate_relative_path(&request.relative_path, false).map_err(CommandError::from)?;
        let path = existing_path(&root, &relative).map_err(CommandError::from)?;
        code_resource_preview_data(
            &path,
            dbpf::ResourceId {
                type_id,
                group: group_id,
                instance: instance_id,
            },
        )
        .map_err(CommandError::from)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

// ── package.json 模组清单：打开模组时缺失即扫描自动生成 ──

/// TGI 清单收录上限（超出截断并回报 tgiTruncated）。
const CODE_MANIFEST_TGI_MAX: usize = 500;
const CODE_MANIFEST_NAME: &str = "package.json";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeManifestResponse {
    /// 打开前 package.json 是否已存在。
    pub existed: bool,
    /// 本次调用是否新生成了清单。
    pub created: bool,
    pub manifest: serde_json::Value,
}

fn manifest_tgi(type_id: u32, group_id: u32, instance_id: u32) -> String {
    format!("{type_id:08x}:{group_id:08x}:{instance_id:08x}")
}

/// 扫描项目文件夹生成清单：基础信息 + 每包条目统计 + TGI 覆盖清单。
fn build_code_manifest(root: &Path, project: &str) -> Result<serde_json::Value, WorkspaceError> {
    use serde_json::json;

    let mut budget = CodeScanBudget {
        remaining: MAX_CODE_TREE_ENTRIES,
        truncated: false,
    };
    let entries = scan_code_dir(root, root, "", 0, &mut budget)?;
    let (file_count, folder_count) = count_code_entries(&entries);

    fn total_size(nodes: &[CodeTreeNode]) -> u64 {
        nodes
            .iter()
            .map(|node| {
                node.size.unwrap_or(0)
                    + if node.children.is_empty() {
                        0
                    } else {
                        total_size(&node.children)
                    }
            })
            .sum()
    }

    fn collect_files(nodes: &[CodeTreeNode], out: &mut Vec<CodeTreeNode>) {
        for node in nodes {
            if node.kind == "file" {
                out.push(node.clone());
            }
            collect_files(&node.children, out);
        }
    }
    let mut files = Vec::new();
    collect_files(&entries, &mut files);
    files.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));

    let mut packages = Vec::new();
    let mut tgis = std::collections::BTreeSet::new();
    let mut tgi_truncated = false;
    for node in &files {
        if !node.name.to_ascii_lowercase().ends_with(".package") {
            continue;
        }
        let path = root.join(&node.relative_path);
        let Ok((entry_count, _, types)) = code_package_stats(&path, None) else {
            continue;
        };
        // TGI 覆盖清单：完整条目直读。
        if let Ok(package) = open_mod_package(&path) {
            for entry in package.entries().iter() {
                if tgis.len() >= CODE_MANIFEST_TGI_MAX {
                    tgi_truncated = true;
                    break;
                }
                tgis.insert(manifest_tgi(
                    entry.id.type_id,
                    entry.id.group,
                    entry.id.instance,
                ));
            }
        }
        packages.push(json!({
            "path": node.relative_path,
            "size": node.size,
            "entryCount": entry_count,
            "types": types
                .iter()
                .map(|t| format!("{:08x}", t.type_id))
                .collect::<Vec<_>>(),
        }));
    }

    Ok(json!({
        "format": "openscp.mod",
        "manifest_version": 2,
        "origin": "community",
        "type": "nonstandard",
        "description": "",
        "created_at": fs::metadata(root).ok().and_then(|m|m.created().ok()).and_then(|t|t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d|d.as_millis() as u64),
        "engine": {"enabled": false, "version": 1},
        "internal_dependencies": {},
        "outer_dependencies": [],
        "name": project,
        "version": "0.1.0",
        "generator": "openscp",
        "generatedAt": current_time_millis(),
        "stats": {
            "files": file_count,
            "folders": folder_count,
            "totalSize": total_size(&entries),
        },
        "packages": packages,
        "tgiCount": tgis.len(),
        "tgiTruncated": tgi_truncated,
        "tgis": tgis.into_iter().collect::<Vec<_>>(),
    }))
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn code_manifest(
    state: State<'_, AppState>,
    request: CodeProjectRequest,
) -> Result<CodeManifestResponse, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let _guard = crate::mod_flow::FLOW_LOCK
            .lock()
            .map_err(|_| CommandError::internal("Workflow lock failed"))?;
        let root = code_root(&store, &request.project).map_err(CommandError::from)?;
        let manifest_path = crate::mod_flow::safe_path(&root, CODE_MANIFEST_NAME)
            .map_err(CommandError::internal)?;
        let existed = manifest_path.is_file();
        let pending = root.join(crate::asset_build_m1::vanilla_variant::PENDING_PROJECT);
        if !existed && pending.is_file() {
            let bytes = fs::read(&pending).map_err(WorkspaceError::from)?;
            let manifest = serde_json::from_slice(&bytes)
                .map_err(|error| CommandError::internal(error.to_string()))?;
            return Ok(CodeManifestResponse { existed: false, created: false, manifest });
        }
        let mut manifest: serde_json::Value = if existed {
            let bytes = fs::read(&manifest_path).map_err(WorkspaceError::from)?;
            serde_json::from_slice(&bytes).map_err(|error| {
                CommandError::from(WorkspaceError::InvalidPath(error.to_string()))
            })?
        } else {
            let value = build_code_manifest(&root, &request.project).map_err(CommandError::from)?;
            let mut pretty = serde_json::to_vec_pretty(&value).map_err(|error| {
                CommandError::from(WorkspaceError::InvalidPath(error.to_string()))
            })?;
            pretty.push(b'\n');
            write_atomic(&manifest_path, &pretty, false).map_err(CommandError::from)?;
            value
        };
        // Old generated inventories are community imports, not engine projects.
        // Preserve arbitrary third-party fields and never infer engine capability.
        if !manifest.is_object() {
            return Err(CommandError::internal("Manifest must be an object"));
        }
        if manifest["format"] == crate::mod_flow::FORMAT && manifest["origin"] == "openscp" {
            let layout = crate::mod_flow::ensure_project_layout(
                &root,
                manifest["mod_type"].as_str().unwrap_or("assets"),
            )
            .map_err(CommandError::internal)?;
            if manifest["resource_layout"] != layout {
                manifest["resource_layout"] = layout;
                write_atomic(
                    &manifest_path,
                    &serde_json::to_vec_pretty(&manifest)
                        .map_err(|e| CommandError::internal(e.to_string()))?,
                    true,
                )
                .map_err(CommandError::from)?;
            }
        }
        if !crate::mod_flow::engine_manifest(&manifest) && manifest["engine"]["enabled"] != true {
            let inventory =
                build_code_manifest(&root, &request.project).map_err(CommandError::from)?;
            for key in [
                "name",
                "description",
                "created_at",
                "engine",
                "internal_dependencies",
                "outer_dependencies",
            ] {
                if manifest.get(key).is_none() {
                    manifest[key] = inventory[key].clone();
                }
            }
            for key in ["stats", "packages", "tgiCount", "tgiTruncated", "tgis"] {
                manifest[key] = inventory[key].clone();
            }
            if manifest.get("origin").is_none() {
                manifest["origin"] = serde_json::json!("community");
                manifest["type"] = serde_json::json!("nonstandard");
            }
            let game = store
                .app_settings()
                .ok()
                .flatten()
                .and_then(|s| s.game_data_path);
            manifest["override_detection"] =
                crate::mod_flow::detect_overrides(&root, game.as_deref().map(Path::new));
            manifest["outer_dependencies"] = manifest["override_detection"]["mappings"].clone();
            let pretty = serde_json::to_vec_pretty(&manifest)
                .map_err(|e| CommandError::internal(e.to_string()))?;
            write_atomic(&manifest_path, &pretty, true).map_err(CommandError::from)?;
        }
        Ok(CodeManifestResponse {
            existed,
            created: !existed,
            manifest,
        })
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[derive(Deserialize)]
pub struct FlowRequest {
    pub project: String,
    pub action: String,
    #[serde(default)]
    pub payload: serde_json::Value,
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn code_flow(
    state: State<'_, AppState>,
    request: FlowRequest,
) -> Result<serde_json::Value, CommandError> {
    let store = Arc::clone(&state.store);
    let blend_atlas = crate::host::resource(&state.app, "resources/blend-atlas");
    crate::host::spawn_blocking(move || {
        let root = code_root(&store, &request.project).map_err(CommandError::from)?;
        let game_data = store.app_settings().map_err(CommandError::from)?
            .and_then(|settings| settings.game_data_path).map(std::path::PathBuf::from);
        crate::mod_flow::map_sources::with_installation(game_data.as_deref(), || crate::mod_flow::dispatch(
            &root,
            &request.project,
            &request.action,
            request.payload,
            blend_atlas.as_deref(),
        ))
        .map_err(|e| CommandError::new("flow_error", e))
    })
    .await
    .map_err(|e| CommandError::internal(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_tree_merge_skips_existing_and_counts() {
        let base = std::env::temp_dir().join(format!("openscp-sync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let source = base.join("legacy");
        let target = base.join("internal");
        fs::create_dir_all(source.join("nested")).unwrap();
        fs::write(source.join("a.md"), b"a").unwrap();
        fs::write(source.join("nested/b.md"), b"b").unwrap();
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("a.md"), b"existing").unwrap();
        let mut budget = LEGACY_SYNC_BUDGET;
        let copied = copy_tree_merge(&source, &target, &mut budget).unwrap();
        // a.md 已存在跳过；nested/ 目录 + nested/b.md 计 2 条
        assert_eq!(copied, 2);
        assert_eq!(fs::read(target.join("a.md")).unwrap(), b"existing");
        assert_eq!(fs::read(target.join("nested/b.md")).unwrap(), b"b");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn copy_tree_merge_errors_when_budget_exhausted() {
        let base = std::env::temp_dir().join(format!("openscp-sync-cap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let source = base.join("legacy");
        fs::create_dir_all(&source).unwrap();
        for index in 0..5 {
            fs::write(source.join(format!("f{index}.md")), b"x").unwrap();
        }
        let target = base.join("internal");
        let mut budget = 3;
        assert!(copy_tree_merge(&source, &target, &mut budget).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn legacy_status_flags_only_syncable_history() {
        let base = std::env::temp_dir().join(format!("openscp-legacy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let internal = base.join("internal");
        fs::create_dir_all(&internal).unwrap();
        let empty_legacy = base.join("empty-legacy");
        fs::create_dir_all(&empty_legacy).unwrap();
        let ready_legacy = base.join("ready-legacy");
        fs::create_dir_all(ready_legacy.join("nested")).unwrap();
        fs::write(ready_legacy.join("nested/a.md"), b"a").unwrap();
        // 未配置 = 无历史
        let none = legacy_status(&internal, None, |_| 7);
        assert!(none.legacy_dir.is_none() && !none.can_sync);
        // 同目录 = 已迁移/全新安装
        let same = legacy_status(
            &internal,
            Some(internal.to_string_lossy().into_owned()),
            |_| 7,
        );
        assert!(!same.can_sync && same.pending_count == 0);
        // 内部目录嵌在旧目录内 = 无法安全拷贝
        let nested = legacy_status(&internal, Some(base.to_string_lossy().into_owned()), |_| 7);
        assert!(!nested.can_sync);
        // 正常历史：有待同步条目
        let ready = legacy_status(
            &internal,
            Some(ready_legacy.to_string_lossy().into_owned()),
            |_| 2,
        );
        assert!(ready.can_sync && ready.pending_count == 2);
        // 有目录但无条目 = 置灰
        let empty = legacy_status(
            &internal,
            Some(empty_legacy.to_string_lossy().into_owned()),
            |_| 0,
        );
        assert!(!empty.can_sync && empty.pending_count == 0);
        // 目录不存在 = 置灰
        let missing = legacy_status(
            &internal,
            Some(base.join("gone").to_string_lossy().into_owned()),
            |_| 9,
        );
        assert!(!missing.can_sync);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_traversal_and_non_markdown_paths() {
        assert!(validate_relative_path("../escape", false).is_err());
        assert!(validate_relative_path(r"mods\escape", false).is_err());
        assert!(markdown_path("mods/readme.txt").is_err());
        assert!(markdown_path("mods/README.md").is_ok());
    }

    #[test]
    fn revisions_are_stable_sha256() {
        assert_eq!(
            revision(b"hello"),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }

    #[test]
    fn rename_names_must_be_single_components() {
        assert!(validate_relative_path("ok-name", false).is_ok());
        assert_eq!(Path::new("single").components().count(), 1);
        assert!(Path::new("nested/name").components().count() > 1);
    }

    #[test]
    fn move_into_own_subtree_is_detected() {
        let root = std::env::temp_dir().join(format!("openscp-move-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let source = root.join("mods");
        fs::create_dir_all(source.join("inner")).unwrap();
        let moved_to = source.join("inner");
        let target = moved_to.join("mods");
        assert!(target.starts_with(&source));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_lists_folders_and_markdown_files() {
        let raw = std::env::temp_dir().join(format!("openscp-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&raw);
        fs::create_dir_all(raw.join("mods/inner")).unwrap();
        fs::write(raw.join("mods/notes.md"), b"# notes").unwrap();
        fs::write(raw.join("root.md"), b"root").unwrap();
        fs::write(raw.join("mods/ignore.txt"), b"x").unwrap();
        let root = fs::canonicalize(&raw).unwrap();
        let mut entries = Vec::new();
        scan_entries(&root, &root, "", &mut entries).unwrap();
        let found: Vec<_> = entries
            .iter()
            .map(|entry| (entry.relative_path.as_str(), entry.kind))
            .collect();
        assert!(found.contains(&("mods", "folder")));
        assert!(found.contains(&("mods/inner", "folder")));
        assert!(found.contains(&("mods/notes.md", "file")));
        assert!(found.contains(&("root.md", "file")));
        assert!(!found.iter().any(|(path, _)| *path == "mods/ignore.txt"));
        let _ = fs::remove_dir_all(&raw);
    }

    #[test]
    fn root_level_documents_resolve_to_root_parent() {
        let raw = std::env::temp_dir().join(format!("openscp-parent-{}", std::process::id()));
        let _ = fs::remove_dir_all(&raw);
        fs::create_dir_all(&raw).unwrap();
        let root = fs::canonicalize(&raw).unwrap();
        assert_eq!(existing_parent(&root, Path::new("root.md")).unwrap(), root);
        let _ = fs::remove_dir_all(&raw);
    }

    #[test]
    fn code_tree_lists_folders_first_with_sizes() {
        let raw = std::env::temp_dir().join(format!("openscp-code-tree-{}", std::process::id()));
        let _ = fs::remove_dir_all(&raw);
        fs::create_dir_all(raw.join("Mod/SimCityData")).unwrap();
        fs::write(raw.join("Mod/readme.txt"), b"hello").unwrap();
        fs::write(raw.join("Mod/SimCityData/a.package"), vec![0u8; 10]).unwrap();
        let root = fs::canonicalize(&raw).unwrap();
        let mut budget = CodeScanBudget {
            remaining: MAX_CODE_TREE_ENTRIES,
            truncated: false,
        };
        let entries = scan_code_dir(&root, &root, "", 0, &mut budget).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].kind, "folder");
        let children = &entries[0].children;
        assert_eq!(children.len(), 2);
        assert_eq!(children[0].kind, "folder");
        assert_eq!(children[0].relative_path, "Mod/SimCityData");
        assert_eq!(children[1].kind, "file");
        assert_eq!(children[1].size, Some(5));
        assert!(!budget.truncated);
        let (files, folders) = count_code_entries(&entries);
        assert_eq!((files, folders), (2, 2));
        let _ = fs::remove_dir_all(&raw);
    }

    #[test]
    fn code_tree_budget_truncates_and_reports() {
        let raw = std::env::temp_dir().join(format!("openscp-code-cap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&raw);
        fs::create_dir_all(&raw).unwrap();
        for index in 0..5 {
            fs::write(raw.join(format!("f{index}.txt")), b"x").unwrap();
        }
        let root = fs::canonicalize(&raw).unwrap();
        let mut budget = CodeScanBudget {
            remaining: 3,
            truncated: false,
        };
        let entries = scan_code_dir(&root, &root, "", 0, &mut budget).unwrap();
        assert_eq!(entries.len(), 3);
        assert!(budget.truncated);
        let _ = fs::remove_dir_all(&raw);
    }

    #[test]
    fn code_package_stats_counts_entries_by_type() {
        use dbpf::{OverlayEntry, ResourceId, write_uncompressed_overlay};
        let path =
            std::env::temp_dir().join(format!("openscp-code-pkg-{}.package", std::process::id()));
        let entries = [
            OverlayEntry::new(
                ResourceId {
                    type_id: 0x00B1_B104,
                    group: 0,
                    instance: 1,
                },
                b"abcd",
            ),
            OverlayEntry::new(
                ResourceId {
                    type_id: 0x00B1_B104,
                    group: 0,
                    instance: 2,
                },
                b"efgh",
            ),
            OverlayEntry::new(
                ResourceId {
                    type_id: 0x2F4E_681C,
                    group: 0,
                    instance: 3,
                },
                b"ijkl",
            ),
        ];
        fs::write(&path, write_uncompressed_overlay(&entries).unwrap()).unwrap();
        let (count, total, types) = code_package_stats(&path, None).unwrap();
        assert_eq!(count, 3);
        assert_eq!(total, 12);
        assert_eq!(types[0].type_id, 0x00B1_B104);
        assert_eq!(types[0].count, 2);
        assert_eq!(types[1].type_id, 0x2F4E_681C);
        fs::remove_file(&path).unwrap();
    }
}

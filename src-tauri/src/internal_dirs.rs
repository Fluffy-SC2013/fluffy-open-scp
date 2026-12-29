//! Keep user data independent of the MSI installation directory.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sc_store::Store;
use crate::host::AppHandle;
#[cfg(tauri_host)]
use tauri::Manager;

pub const DOCS_DIR_NAME: &str = "docs";
pub const MODS_DIR_NAME: &str = "mods";
#[cfg(windows)]
fn windows_data_root(local: PathBuf, legacy: &Path) -> io::Result<PathBuf> {
    // Never switch databases on a permission error. D: may be an empty card reader.
    if !local.join("openscp.db").try_exists()? {
        match legacy.join("openscp.db").try_exists() {
            Ok(true) => return Ok(legacy.to_owned()),
            Ok(false) => {}
            Err(e) if matches!(e.raw_os_error(), Some(15 | 21)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(local)
}

fn normalize_mod_root_to(store: &Store, root: &Path) -> Result<(), sc_store::StoreError> {
    let studio = store.studio_config()?;
    let expected = root.to_string_lossy();
    if studio.mod_root.as_deref() != Some(expected.as_ref()) {
        store.set_studio_config(Some(expected.as_ref()), studio.onboarding_completed)?;
    }
    Ok(())
}
const WRITE_PROBE_NAME: &str = ".openscp-write-probe";

fn dir_is_writable(dir: &Path) -> bool {
    let probe = dir.join(WRITE_PROBE_NAME);
    match fs::write(&probe, b"") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// 内部根目录：exe 目录优先（需可写），否则退回应用数据目录。目录会被创建。
fn internal_base(app: &AppHandle) -> io::Result<PathBuf> {
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
    {
        if exe_dir.is_dir() && dir_is_writable(&exe_dir) {
            return Ok(exe_dir);
        }
    }
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| io::Error::other(error.to_string()))?;
    fs::create_dir_all(&data_dir)?;
    Ok(data_dir)
}

pub fn persistent_root(app: &AppHandle) -> io::Result<PathBuf> {
    #[cfg(windows)]
    let root = windows_data_root(
        app.path().app_local_data_dir().map_err(io::Error::other)?,
        Path::new(r"D:\openscp"),
    )?;
    #[cfg(not(windows))]
    let root = app.path().app_data_dir().map_err(io::Error::other)?;
    fs::create_dir_all(&root)?;
    Ok(root)
}

fn ensure_subdir(app: &AppHandle, name: &str) -> io::Result<PathBuf> {
    let dir = internal_base(app)?.join(name);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn copy_directory_contents(source: &Path, destination: &Path) -> io::Result<()> {
    if !source.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        if destination_path.exists() {
            continue;
        }
        if source_path.is_dir() {
            copy_directory_contents(&source_path, &destination_path)?;
        } else {
            // Copy instead of moving.  The legacy app-data directory may be
            // protected by Windows ACLs that allow reads but deny deletion.
            // Keeping the source also makes migration recoverable if startup
            // is interrupted halfway through.
            fs::copy(&source_path, &destination_path)?;
        }
    }
    Ok(())
}

/// 内部文档工作区目录（不存在则创建）。
pub fn docs_dir(app: &AppHandle) -> io::Result<PathBuf> {
    ensure_subdir(app, DOCS_DIR_NAME)
}

/// 唯一模组项目目录（不随可执行文件位置或历史配置改变）。
pub fn mods_dir(app: &AppHandle) -> io::Result<PathBuf> {
    let root = persistent_root(app)?.join(MODS_DIR_NAME);
    fs::create_dir_all(&root)?;
    Ok(root)
}

/// 初始化文档目录，并强制纠正历史 mod 配置到唯一受管目录。
pub fn ensure_internal_roots(app: &AppHandle, store: &Store) -> Result<(), sc_store::StoreError> {
    let docs = docs_dir(app)?;
    let mods = mods_dir(app)?;
    let legacy_root = app
        .path()
        .app_data_dir()
        .map_err(|error| io::Error::other(error.to_string()))?;
    let legacy_docs = legacy_root.join(DOCS_DIR_NAME);
    if store.workspace_config()?.is_none() {
        store.set_workspace_config(&docs.to_string_lossy())?;
    } else if store
        .workspace_config()?
        .is_some_and(|config| config.root_path == legacy_docs.to_string_lossy())
    {
        copy_directory_contents(&legacy_docs, &docs)?;
        store.set_workspace_config(&docs.to_string_lossy())?;
    }
    // Repair stale roots without merging non-authoritative project folders.
    normalize_mod_root_to(store, &mods)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_mod_root_repairs_debug_and_legacy_configuration_without_resetting_onboarding() {
        let expected = PathBuf::from("user-data").join(MODS_DIR_NAME);
        let expected_str = expected.to_string_lossy().into_owned();
        for wrong in [
            r"D:\rust\packages\fluffy-open-scp\target\debug\mods",
            r"C:\legacy\mods",
        ] {
            let store = Store::open(":memory:").unwrap();
            store.set_studio_config(Some(wrong), true).unwrap();
            normalize_mod_root_to(&store, &expected).unwrap();
            let config = store.studio_config().unwrap();
            assert_eq!(config.mod_root.as_deref(), Some(expected_str.as_str()));
            assert!(config.onboarding_completed);
            normalize_mod_root_to(&store, &expected).unwrap();
            assert_eq!(store.studio_config().unwrap().mod_root, config.mod_root);
        }
    }

    #[cfg(windows)]
    #[test]
    fn fresh_install_and_upgrade_select_the_same_root_for_database_and_mods() {
        let base = std::env::temp_dir().join(format!("openscp-root-{}", std::process::id()));
        let local = base.join("用户 Data");
        let legacy = base.join("legacy");
        let select = || windows_data_root(local.clone(), &legacy).unwrap();
        assert_eq!(select(), local);
        assert!(!legacy.exists());
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("openscp.db"), b"existing").unwrap();
        assert_eq!(select().join(MODS_DIR_NAME), legacy.join("mods"));
        fs::create_dir_all(&local).unwrap();
        fs::write(local.join("openscp.db"), b"current").unwrap();
        assert_eq!(select(), local);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn write_probe_detects_writable_dir() {
        let dir = std::env::temp_dir().join(format!("openscp-probe-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert!(dir_is_writable(&dir));
        assert!(!dir.join(WRITE_PROBE_NAME).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}

/// Shared after the existing target-exists check, including sidecar handling.
pub(crate) fn copy_legacy_database(legacy:&Path, target:&Path) -> Result<(),Box<dyn std::error::Error>> {
    if !legacy.is_file() {
        return Ok(());
    }
    std::fs::copy(&legacy, target)?;
    for suffix in ["-wal", "-shm"] {
        let source = legacy.with_file_name(format!("openscp.db{suffix}"));
        let destination = target.with_file_name(format!("openscp.db{suffix}"));
        if source.is_file() {
            let _ = std::fs::copy(source, destination);
        }
    }
    Ok(())
}

//! Resolve empty recipe inputs from the build host's installation directory.
//! Explicit existing configurations retain their paths; drafts are never rewritten.
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
};

thread_local! { static HOST: RefCell<Option<PathBuf>> = const { RefCell::new(None) }; }

/// Installation context belongs to one synchronous workflow, including validation
/// and writeback. Never mutate the process environment across concurrent jobs.
pub(crate) fn with_installation<T>(root: Option<&Path>, work: impl FnOnce() -> T) -> T {
    struct Restore(Option<PathBuf>);
    impl Drop for Restore {
        fn drop(&mut self) {
            HOST.with(|host| {
                host.replace(self.0.take());
            });
        }
    }
    let _restore = Restore(HOST.with(|host| host.replace(root.map(Path::to_path_buf))));
    work()
}

pub(super) fn installation() -> Option<PathBuf> {
    HOST.with(|host| host.borrow().clone())
        .or_else(|| std::env::var_os("OPENSCP_MAP_SOURCE_DIR").map(PathBuf::from))
        .map(|path| crate::game_paths::simcity_data(&path).unwrap_or(path))
}

pub(super) fn resolve(explicit: Option<&str>, filename: &str) -> Result<PathBuf, String> {
    if let Some(path) = explicit.filter(|path| !path.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    let root = installation()
        .ok_or("Map build host has no game source directory")?;
    let path = root.join(filename);
    if !path.is_file() {
        let fallback = match filename {
            "000_LauncherTweak.package" => Some("SimCity_App.package"),
            "openscp-panel-runtime-v1.package" => Some("SimCity_Game.package"),
            _ => None,
        };
        if let Some(fallback) = fallback {
            let stock = root.join(fallback);
            if stock.is_file() {
                return Ok(stock);
            }
        }
    }
    if !path.is_file() {
        return Err(format!("Missing map build dependency {}", path.display()));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installation_context_is_scoped_and_explicit_sources_win() {
        let root = std::env::temp_dir().join("map-source-host-context");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("App.package"), b"fixture").unwrap();
        std::fs::write(root.join("SimCity_App.package"), b"stock").unwrap();
        with_installation(Some(&root), || {
            assert_eq!(
                resolve(None, "App.package").unwrap(),
                root.join("App.package")
            );
            assert_eq!(
                resolve(Some("custom.package"), "App.package").unwrap(),
                PathBuf::from("custom.package")
            );
            assert_eq!(
                resolve(None, "000_LauncherTweak.package").unwrap(),
                root.join("SimCity_App.package")
            );
            assert!(
                resolve(None, "Missing.package")
                    .unwrap_err()
                    .contains("Missing map build dependency")
            );
            let panic = std::panic::catch_unwind(|| {
                with_installation(Some(Path::new("nested")), || panic!("restore"))
            });
            assert!(panic.is_err());
            assert_eq!(
                resolve(None, "App.package").unwrap(),
                root.join("App.package")
            );
        });
        HOST.with(|host| assert!(host.borrow().is_none()));
        std::fs::remove_dir_all(root).unwrap();
    }
}

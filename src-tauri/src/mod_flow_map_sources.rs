//! Resolve empty recipe inputs from the build host's installation directory.
//! Explicit existing configurations retain their paths; drafts are never rewritten.
use std::path::PathBuf;

pub(super) fn resolve(explicit: Option<&str>, filename: &str) -> Result<PathBuf, String> {
    if let Some(path) = explicit.filter(|path| !path.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    let root=std::env::var_os("OPENSCP_MAP_SOURCE_DIR")
        .map(PathBuf::from).ok_or("Map build host has no game source directory")?;
    let path=root.join(filename);
    if !path.is_file() { return Err(format!("Missing map build dependency {}",path.display())); }
    Ok(path)
}

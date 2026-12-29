pub fn safe_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    if relative.is_empty() || relative.contains(['\\', ':', '\0']) {
        return Err("Invalid project path".into());
    }
    let mut path = root.to_path_buf();
    for part in relative.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err("Path escapes project".into());
        }
        path.push(part);
        if let Ok(m) = fs::symlink_metadata(&path) {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if m.file_attributes() & 0x400 != 0 {
                    return Err("Reparse point is not allowed".into());
                }
            }
            if m.file_type().is_symlink() {
                return Err("Symbolic link is not allowed".into());
            }
        }
    }
    Ok(path)
}
fn read_json(path: &Path) -> Result<Value, String> {
    if fs::metadata(path).map_err(|e| e.to_string())?.len() > 4 * 1024 * 1024 {
        return Err("JSON exceeds 4 MiB".into());
    }
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
fn save_json(root: &Path, relative: &str, v: &Value, replace: bool) -> Result<(), String> {
    let path = safe_path(root, relative)?;
    let bytes = serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?;
    crate::atomic_fs::write_atomic(&path, &bytes, replace).map_err(|e| e.to_string())
}

//! Only generated project output is eligible for removal. Queue/ledger history stays intact.
use super::*;
fn validate_tree(root: &Path, path: &Path, depth: usize) -> Result<(), String> {
    if depth > 20 {
        return Err("Build cleanup nesting limit".into());
    }
    let relative = path
        .strip_prefix(root)
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .replace('\\', "/");
    crate::mod_flow::safe_path(root, &relative)?;
    if !path
        .canonicalize()
        .map_err(|e| e.to_string())?
        .starts_with(root.canonicalize().map_err(|e| e.to_string())?)
    {
        return Err("Build cleanup escapes project".into());
    }
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if meta.is_dir() {
        for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
            validate_tree(root, &entry.map_err(|e| e.to_string())?.path(), depth + 1)?;
        }
    }
    Ok(())
}
fn remove(root: &Path, targets: &[PathBuf]) -> Result<(), String> {
    let build = crate::mod_flow::safe_path(root, ".build")?;
    for path in targets {
        if path.parent() != Some(build.as_path()) {
            return Err("Cleanup target must be a direct child of .build".into());
        }
        validate_tree(root, path, 0)?;
    }
    for path in targets {
        if path.is_dir() {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        }
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}
pub(crate) fn prepare(root: &Path) -> Result<(), String> {
    let build = crate::mod_flow::safe_path(root, ".build")?;
    if !build.exists() {
        return Ok(());
    }
    let mut targets = vec![];
    for entry in fs::read_dir(build).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "releases" || name == "runtime" || (name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit())) {
            targets.push(entry.path());
        }
    }
    remove(root, &targets)
}
pub(super) fn releases(root: &Path) -> Result<(), CommandError> {
    let path = crate::mod_flow::safe_path(root, ".build/releases").map_err(error)?;
    if path.exists() {
        remove(root, &[path]).map_err(error)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rebuild_removes_native_and_scmod_outputs_but_preserves_sources_and_history() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("tmp/settings-feedback-20261204")
            .join(format!(
                "cleanup-{}-{}",
                std::process::id(),
                crate::asset_build_m1::events::now_ms()
            ));
        for relative in [
            format!(".build/{}/old.package", "a".repeat(64)),
            ".build/releases/old.scmod".into(),
            ".build/releases/latest.json".into(),
            ".build/queue/job.json".into(),
            ".build/ledger/build.json".into(),
            "assets/input.package".into(),
        ] {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"fixture").unwrap();
        }
        prepare(&root).unwrap();
        assert!(!root.join(".build/releases").exists());
        assert!(!root.join(".build").join("a".repeat(64)).exists());
        for path in [
            "assets/input.package",
            ".build/queue/job.json",
            ".build/ledger/build.json",
        ] {
            assert!(root.join(path).is_file());
        }
        assert!(remove(&root, &[root.join("assets")]).is_err());
        assert!(root.join("assets/input.package").is_file());
    }
}

use super::*;
/// Local preferences may name an unavailable installation; access is checked when installing.
pub(super) fn validate_local_directory(path: &Path) -> Result<(), CommandError> {
    if !path.is_absolute() {
        return Err(error("deployment_directory_absolute"));
    }
    Ok(())
}

pub(super) fn validate_directory(path: &Path) -> Result<PathBuf, CommandError> {
    validate_local_directory(path)?;
    for part in path.ancestors() {
        let meta = fs::symlink_metadata(part).map_err(error)?;
        if meta.file_type().is_symlink() {
            return Err(error("deployment_directory_link"));
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err(error("deployment_directory_link"));
            }
        }
    }
    if !path.is_dir() {
        return Err(error("deployment_directory_unavailable"));
    }
    fs::canonicalize(path).map_err(error)
}

#[cfg(test)]
pub(super) fn install_with_preflight(
    root: &Path,
    default: &str,
    expected: &str,
    preflight: impl Fn(&Path, &Path) -> Result<(), CommandError>,
) -> Result<Value, CommandError> {
    project(
        root,
        default,
        expected,
        root,
        &InstallReview::default(),
        preflight,
    )
}

pub(super) fn project(
    root: &Path,
    default: &str,
    expected: &str,
    cache: &Path,
    review: &InstallReview,
    preflight: impl Fn(&Path, &Path) -> Result<(), CommandError>,
) -> Result<Value, CommandError> {
    let current = status(root, default)?;
    if !current.enabled {
        return Err(error("scmod_disabled"));
    }
    if current.artifact.as_deref() != Some(expected) {
        return Err(error("scmod_artifact_changed"));
    }
    let release = latest(root)?.ok_or_else(|| error("scmod_missing"))?;
    let directory = validate_directory(Path::new(&current.deployment_directory))?;
    let artifact = crate::mod_flow::safe_path(root, &release.path).map_err(error)?;
    managed::install(
        root,
        cache,
        &directory,
        &artifact,
        &release.sha256,
        Some(&release.project_id),
        Some(&current.save_directory),
        review,
        preflight,
    )
}

#[cfg(test)]
pub(super) fn install_archive(
    root: &Path,
    directory: &Path,
    artifact: &Path,
    expected_sha256: &str,
    expected_id: Option<&str>,
    preflight: impl Fn(&Path, &Path) -> Result<(), CommandError>,
) -> Result<Value, CommandError> {
    managed::install(
        root,
        root,
        directory,
        artifact,
        expected_sha256,
        expected_id,
        None,
        &InstallReview::default(),
        preflight,
    )
}

/// Adopt only exact bytes from this project's build history (or the incoming
/// package). Ambiguous unmanaged TGI overlaps must not create a second version.
pub(super) fn legacy_packages(
    root: &Path,
    directory: &Path,
    id: &str,
    incoming: &[Value],
) -> Result<Vec<Value>, CommandError> {
    legacy_packages_for_filter(root, directory, id, incoming, None)
}
pub(super) fn legacy_packages_for_filter(
    root: &Path,
    directory: &Path,
    id: &str,
    incoming: &[Value],
    filter: Option<&Value>,
) -> Result<Vec<Value>, CommandError> {
    use std::collections::{HashMap, HashSet};
    let mut known: HashSet<String> = incoming
        .iter()
        .filter_map(|f| f["sha256"].as_str().map(str::to_owned))
        .collect();
    let inventory = directory.join(".openscp-installations.json");
    if inventory.exists() {
        let value: Value =
            serde_json::from_slice(&fs::read(inventory).map_err(error)?).map_err(error)?;
        if let Some(files) = value[id]["files"].as_array() {
            known.extend(
                files
                    .iter()
                    .filter_map(|f| f["sha256"].as_str().map(str::to_owned)),
            );
        }
    }
    if let Ok(entries) = fs::read_dir(root.join(".build/queue")) {
        for entry in entries.take(5000).flatten() {
            if entry.path().extension().is_some_and(|v| v == "json")
                && let Ok(bytes) = fs::read(entry.path())
                && let Ok(value) = serde_json::from_slice::<Value>(&bytes)
                && let Some(hash) = value.pointer("/result/sha256").and_then(Value::as_str)
            {
                known.insert(hash.into());
            }
        }
    }
    let mut keys = HashSet::new();
    let mut shared = HashMap::new();
    for file in incoming {
        let package = dbpf::Package::open(Path::new(
            file["source"]
                .as_str()
                .ok_or_else(|| error("invalid_source"))?,
        ))
        .map_err(error)?;
        keys.extend(package.entries().iter().map(|e| e.id));
        if !sc_properties::region_3d::parse_region_templates(&package).is_empty() {
            for row in package
                .entries()
                .iter()
                .filter(|r| sc_map::runtime_contract::shared_resource(r.id))
            {
                let hash = crate::mod_flow::digest(&package.read(row).map_err(error)?);
                if shared
                    .insert(row.id, hash.clone())
                    .is_some_and(|previous| previous != hash)
                {
                    return Err(error("mapEditor.runtimeContractInvalid"));
                }
            }
        }
    }
    let mut legacy = Vec::new();
    for entry in fs::read_dir(directory).map_err(error)? {
        let entry = entry.map_err(error)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".package")
            || !(name.starts_with("OpenSCP_") || name.starts_with("000_"))
        {
            continue;
        }
        if incoming
            .iter()
            .any(|f| f["name"].as_str() == Some(name.as_str()))
        {
            continue;
        }
        let metadata = fs::symlink_metadata(entry.path()).map_err(error)?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                return Err(error("linked_deployed_package"));
            }
        }
        if metadata.file_type().is_symlink() {
            return Err(error("linked_deployed_package"));
        }
        let hash = crate::mod_flow::digest(&fs::read(entry.path()).map_err(error)?);
        if known.contains(&hash) {
            legacy.push(json!({"name":name,"sha256":hash}));
            continue;
        }
        let package = dbpf::Package::open(entry.path()).map_err(error)?;
        for row in package.entries().iter().filter(|e| keys.contains(&e.id)) {
            let compatible = shared.get(&row.id).is_some_and(|hash| {
                package
                    .read(row)
                    .is_ok_and(|data| crate::mod_flow::digest(&data) == *hash)
            });
            let imported_filter_menu = filter.is_some_and(|contract| {
                incoming
                    .iter()
                    .filter_map(|file| file["source"].as_str())
                    .any(|path| {
                        crate::picture_filter::compatible_menu(
                            Path::new(path),
                            &entry.path(),
                            row.id,
                            contract,
                        )
                    })
            });
            if !compatible && !imported_filter_menu {
                return Err(error(format!("unmanaged_package_overlap: {name}")));
            }
        }
    }
    Ok(legacy)
}

// Only pre-SDK, positively identified orphan packages need the legacy
// archive ledger. Manager deployments never pass through the Python copier.
pub(super) fn retire_legacy(
    directory: &Path,
    old: &std::collections::BTreeMap<String, Value>,
    inventory: &Value,
) -> Result<(), CommandError> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let mut command = Command::new("python");
    command
        .args([
            "-c",
            include_str!("../../../scripts/archive_test_package.py"),
            "retire-scmod-legacy",
        ])
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command.spawn().map_err(error)?;
    let plan = json!({"directory":directory,"legacy":old,"inventory":inventory});
    child
        .stdin
        .take()
        .ok_or_else(|| error("archive_script_stdin"))?
        .write_all(&serde_json::to_vec(&plan).map_err(error)?)
        .map_err(error)?;
    let output = child.wait_with_output().map_err(error)?;
    if !output.status.success() {
        return Err(error(String::from_utf8_lossy(&output.stderr)));
    }
    Ok(())
}

//! Update preflight and receipt compatibility for the shared archive installer.
use super::*;
use scmod::{
    Sha256Digest,
    update::{ModChange, ModInstallEvent, ModRevision, classify_change},
};
use std::collections::BTreeSet;

pub(super) struct PreparedUpdate {
    pub event: ModInstallEvent,
    pub previous: Option<serde_json::Value>,
    pub shared_native: BTreeSet<PathBuf>,
    registry: PathBuf,
    fingerprint: String,
}

fn records(registry: &Path) -> Result<Vec<(PathBuf, Vec<u8>, serde_json::Value)>, String> {
    for ancestor in registry.ancestors() {
        check_file(ancestor)?;
    }
    if !registry.exists() {
        return Ok(Vec::new());
    }
    let mut rows = Vec::new();
    let mut total_bytes = 0u64;
    for entry in fs::read_dir(registry).map_err(error)? {
        let path = entry.map_err(error)?.path();
        check_file(&path)?;
        if path.extension().is_none_or(|s| s != "json") {
            continue;
        }
        let size = fs::metadata(&path).map_err(error)?.len();
        total_bytes = total_bytes
            .checked_add(size)
            .ok_or("Installation registry limit exceeded")?;
        if rows.len() >= 4096 || size > 4 << 20 || total_bytes > 64 << 20 {
            return Err("Installation registry limit exceeded".into());
        }
        let bytes = fs::read(&path).map_err(error)?;
        let row: serde_json::Value = serde_json::from_slice(&bytes).map_err(error)?;
        if row["format"] != "openscp.installed-scmod/1" || row["files"].as_array().is_none() {
            return Err("Invalid installation receipt".into());
        }
        let id = row["id"].as_str().ok_or("Missing installed identity")?;
        if !scmod::manifest::validate_id(id)
            || path.file_name()
                != Some(std::ffi::OsStr::new(&format!(
                    "{}.json",
                    digest(id.as_bytes())
                )))
        {
            return Err("Installed identity changed".into());
        }
        semver::Version::parse(row["version"].as_str().ok_or("Missing installed version")?)
            .map_err(error)?;
        rows.push((path, bytes, row));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(rows)
}

fn fingerprint(rows: &[(PathBuf, Vec<u8>, serde_json::Value)]) -> Result<String, String> {
    let rows = rows
        .iter()
        .map(|(path, bytes, _)| (path.file_name().unwrap().to_string_lossy(), digest(bytes)))
        .collect::<Vec<_>>();
    Ok(digest(&serde_json::to_vec(&rows).map_err(error)?))
}

pub(super) fn prepare(
    game: &Path,
    manifest: &Manifest,
    hash: &str,
    limits: &Limits,
    resolved: bool,
) -> Result<PreparedUpdate, String> {
    let registry = game
        .parent()
        .ok_or("Missing game root")?
        .join(".openscp/scmod");
    let rows = records(&registry)?;
    let previous = rows
        .iter()
        .find(|(_, _, row)| row["id"] == manifest.id)
        .map(|(_, _, row)| row.clone());
    let current =
        ModRevision::from_manifest(manifest, Sha256Digest::try_from(hash.to_owned())?, limits)
            .map_err(error)?;
    let old = previous
        .as_ref()
        .map(|row| {
            if let Some(value) = row.get("revision") {
                let revision: ModRevision = serde_json::from_value(value.clone()).map_err(error)?;
                if revision.id != manifest.id
                    || row["version"] != revision.version
                    || row["archiveSha256"] != revision.archive_sha256.as_str()
                {
                    return Err("Installed revision changed".to_string());
                }
                Ok(revision)
            } else {
                Ok(ModRevision {
                    id: manifest.id.clone(),
                    version: row["version"].as_str().unwrap().to_owned(),
                    archive_sha256: Sha256Digest::try_from(
                        row["archiveSha256"]
                            .as_str()
                            .ok_or("Missing installed archive hash")?
                            .to_owned(),
                    )?,
                    content_sha256: None,
                })
            }
        })
        .transpose()?;
    let change = classify_change(old.as_ref(), &current).map_err(error)?;
    let mut shared_native = BTreeSet::new();
    let version = semver::Version::parse(&manifest.version).map_err(error)?;
    for (_, _, row) in &rows {
        if row["id"] == manifest.id {
            continue;
        }
        let id = row["id"].as_str().unwrap();
        let installed_version =
            semver::Version::parse(row["version"].as_str().unwrap()).map_err(error)?;
        if !resolved {
        for conflict in &manifest.runtime.conflicts {
            if conflict.id == id
                && scmod::VersionRange::parse(&conflict.version)
                    .map_err(error)?
                    .matches(&installed_version)
            {
                return Err(format!("declared_conflict: {id}"));
            }
        }
        for conflict in row
            .pointer("/runtime/conflicts")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            if conflict["id"] == manifest.id
                && scmod::VersionRange::parse(
                    conflict["version"]
                        .as_str()
                        .ok_or("Invalid conflict range")?,
                )
                .map_err(error)?
                .matches(&version)
            {
                return Err(format!("declared_conflict: {id}"));
            }
        }
        if matches!(change, ModChange::Update { .. }) {
            for field in ["requires", "optional"] {
                for dependency in row
                    .get("runtime")
                    .and_then(|r| r.get(field))
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                {
                    if dependency["id"] == manifest.id
                        && !scmod::VersionRange::parse(
                            dependency["version"]
                                .as_str()
                                .ok_or("Invalid installed dependency")?,
                        )
                        .map_err(error)?
                        .matches(&version)
                    {
                        return Err(format!(
                            "installed_dependency_version_mismatch: {id} -> {}",
                            manifest.id
                        ));
                    }
                }
            }
        }
        }
        for file in row["files"].as_array().unwrap() {
            if file["target"] == "game-data" {
                let path = PathBuf::from(
                    file["destination"]
                        .as_str()
                        .ok_or("Missing installed path")?,
                );
                safe_destination(game, &path)?;
                shared_native.insert(path);
            }
        }
    }
    Ok(PreparedUpdate {
        event: ModInstallEvent {
            change,
            previous: old,
            current,
        },
        previous,
        shared_native,
        fingerprint: fingerprint(&rows)?,
        registry,
    })
}

impl PreparedUpdate {
    pub fn revalidate(&self) -> Result<(), String> {
        if fingerprint(&records(&self.registry)?)? != self.fingerprint {
            return Err("Installation registry changed".into());
        }
        Ok(())
    }
}

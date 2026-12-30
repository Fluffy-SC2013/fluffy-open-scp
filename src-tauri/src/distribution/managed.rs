//! Dawn's verified catalog -> pinned resolution -> one SDK transaction.
//! Host metadata is committed last. The SDK owns deployment, receipts and rollback.
use super::*;
use openscp_sdk::distribution::install::{
    archive_install::Targets,
    bundled,
    manager::{self, Catalog, Environment},
    security,
};
use scmod::{
    Limits, OperationContext,
    manifest::{Dependency, Target},
};
use std::{collections::BTreeMap, io::Read};

pub(super) fn limits() -> Limits {
    Limits {
        max_archive_bytes: 2 << 30,
        max_total_bytes: 4 << 30,
        max_file_bytes: 1 << 30,
        max_files: 4096,
        ..Default::default()
    }
}

// dawn-platform/src/game.rs: installation_products and installation_build.
// Never substitute a mod's requested build for an unobserved game version.
fn environment(data: &Path) -> Environment {
    let mut products = std::collections::BTreeSet::from(["base".to_owned()]);
    for (file, id) in [
        ("SimCityDataEP1.package", "ep1"),
        ("SimCityDataDeluxe.package", "deluxe"),
    ] {
        if data.join(file).is_file() {
            products.insert(id.into());
        }
    }
    let build = || -> Option<String> {
        let mut bytes = vec![];
        fs::File::open(data.join("version_data.txt"))
            .ok()?
            .take(65537)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > 65536 {
            return None;
        }
        let text = String::from_utf8_lossy(&bytes);
        let mut rows = text
            .trim_start_matches('\u{feff}')
            .lines()
            .filter_map(|line| {
                let (key, value) = line.split_once(':')?;
                if !key.trim().eq_ignore_ascii_case("Build Version") {
                    return None;
                }
                value.split_whitespace().next()
            });
        let build = rows.next()?;
        (build.len() <= 128 && !build.contains(char::is_control) && rows.all(|s| s == build))
            .then(|| build.to_owned())
    };
    Environment {
        platform: "windows-x86".into(),
        build_id: build().unwrap_or_default(),
        products,
    }
}

pub(super) fn cache_candidate(
    root: &Path,
    preview: &library::ArchivePreview,
) -> Result<(), CommandError> {
    // Cache discovery hints only. resolve_cached will re-verify selected bytes.
    security::inspect(&preview.manifest, &preview.sha256).map_err(error)?;
    let folder = root.join("catalog").join(&preview.sha256);
    fs::create_dir_all(&folder).map_err(error)?;
    install::validate_directory(&folder)?;
    let dest = folder.join("content.scmod");
    if !dest.exists() {
        let tmp = folder.join(format!(
            ".{}-{}.part",
            std::process::id(),
            crate::asset_build_m1::events::now_ms()
        ));
        let mut target = fs::File::create_new(&tmp).map_err(error)?;
        let result = (|| {
            let mut source = fs::File::open(&preview.path)
                .map_err(error)?
                .take(preview.size + 1);
            if std::io::copy(&mut source, &mut target).map_err(error)? != preview.size {
                return Err(error("archive_changed"));
            }
            drop(target);
            let copy = scmod::verify(
                fs::File::open(&tmp).map_err(error)?,
                &limits(),
                &OperationContext::default(),
            )
            .map_err(error)?;
            if copy.report().archive_sha256.as_str() != preview.sha256 {
                return Err(error("archive_changed"));
            }
            drop(copy);
            if !dest.exists() {
                fs::rename(&tmp, &dest).map_err(error)?;
            }
            Ok(())
        })();
        let _ = fs::remove_file(tmp);
        result?;
    }
    let panel = preview
        .manifest
        .extensions
        .get(bundled::EXTENSION)
        .and_then(bundled::panel_candidate)
        .is_some();
    let hint = serde_json::to_vec(&(&preview.manifest.id, panel)).map_err(error)?;
    crate::atomic_fs::write_atomic(&folder.join("index.json"), &hint, true).map_err(error)
}

fn index(cache: &Path) -> Vec<(String, String, PathBuf, bool)> {
    let Ok(entries) = fs::read_dir(cache.join("catalog")) else {
        return vec![];
    };
    entries
        .flatten()
        .filter_map(|e| {
            let digest = e.file_name().into_string().ok()?;
            scmod::Sha256Digest::try_from(digest.clone()).ok()?;
            let source = library::source_path(&e.path().join("content.scmod")).ok()?;
            let mut bytes = Vec::new();
            fs::File::open(e.path().join("index.json"))
                .ok()?
                .take(1024)
                .read_to_end(&mut bytes)
                .ok()?;
            let (id, panel): (String, bool) = serde_json::from_slice(&bytes).ok()?;
            Some((id, digest, source, panel))
        })
        .take(4097)
        .collect()
}

#[derive(Default, Clone)]
pub struct InstallReview {
    pub approved: BTreeMap<String, String>,
    pub preserve: Option<String>,
    pub replace: Option<String>,
}

fn configure_runtime(
    graph: &mut manager::Resolution,
    cache: &Path,
    directory: &Path,
    review: &InstallReview,
) -> Result<(), CommandError> {
    let Some(runtime) = graph.native_releases() else {
        return Ok(());
    };
    for (contract, digest) in &review.approved {
        runtime.trust_release(contract, digest).map_err(error)?;
    }
    if let Some(hash) = review.preserve.as_ref().or(review.replace.as_ref()) {
        let dll = directory
            .parent()
            .ok_or_else(|| error("game_root"))?
            .join("SimCity/d3d9.dll");
        let bytes = fs::read(&dll).map_err(error)?;
        if crate::mod_flow::digest(&bytes) != *hash {
            return Err(error("graphics_file_changed"));
        }
        if review.preserve.is_some() {
            runtime.preserve_existing(hash);
        } else {
            let folder = cache.join("graphics-backups");
            fs::create_dir_all(&folder).map_err(error)?;
            install::validate_directory(&folder)?;
            let backup = folder.join(format!("{hash}.dll"));
            if !backup.exists() {
                crate::atomic_fs::write_atomic(&backup, &bytes, false).map_err(error)?;
            }
            if fs::read(&backup).map_err(error)? != bytes {
                return Err(error("graphics_backup_changed"));
            }
            runtime.replace_existing(hash);
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn install(
    root: &Path,
    cache: &Path,
    directory: &Path,
    artifact: &Path,
    hash: &str,
    expected_id: Option<&str>,
    save_root: Option<&str>,
    review: &InstallReview,
    preflight: impl Fn(&Path, &Path) -> Result<(), CommandError>,
) -> Result<Value, CommandError> {
    static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _writer = WRITER.try_lock().map_err(|_| error("instance_busy"))?;
    let game_data = install::validate_directory(directory)?;
    let artifact = library::source_path(artifact)?;
    let limits = limits();
    let ctx = OperationContext::default();
    let read = |path: &Path| {
        scmod::read_manifest(fs::File::open(path).map_err(error)?, &limits)
            .map(|m| m.manifest)
            .map_err(error)
    };
    let manifest = read(&artifact)?;
    if expected_id.is_some_and(|id| id != manifest.id) {
        return Err(error("scmod_hash_mismatch"));
    }
    let environment = environment(&game_data);
    let mut catalog = Catalog::default();
    catalog
        .add(&artifact, &environment, &limits, &ctx)
        .map_err(error)?;
    catalog
        .pin(&manifest.id, hash)
        .map_err(|_| error("scmod_hash_mismatch"))?;
    let request = Dependency {
        id: manifest.id.clone(),
        version: format!("={}", manifest.version),
    };
    let mut targets = Targets {
        game_data,
        saves: PathBuf::new(),
        updates: Default::default(),
    };
    let hints = index(cache);
    let mut graph = catalog
        .resolve_cached(
            request,
            &targets,
            &environment,
            &limits,
            &ctx,
            hints.iter().cloned(),
        )
        .map_err(error)?;
    let mut sources = BTreeMap::new();
    for (id, digest) in graph.deployments() {
        let path = if hash == digest {
            artifact.clone()
        } else {
            hints
                .iter()
                .find(|row| row.0 == id && row.1 == digest)
                .ok_or_else(|| error("archive_changed"))?
                .2
                .clone()
        };
        let m = read(&path)?;
        if m.id != id {
            return Err(error("archive_changed"));
        }
        if m.files.iter().any(|f| f.target == Target::SaveFamily) {
            let saves = save_root
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| error("save_destination_required"))?;
            targets.saves = install::validate_directory(Path::new(saves))?;
        }
        if let Some(contract) = m.extensions.get("org.openscp.picture-filters") {
            crate::picture_filter::verify_game_menu(&targets.game_data, contract).map_err(error)?;
        }
        sources.insert(id.to_owned(), (path, m));
    }
    configure_runtime(&mut graph, cache, &targets.game_data, review)?;
    let stage = crate::mod_flow::safe_path(
        root,
        &format!(
            ".build/install/{}-{}-{}",
            hash,
            std::process::id(),
            crate::asset_build_m1::events::now_ms()
        ),
    )
    .map_err(error)?;
    let result = manager::install(
        &graph,
        &targets,
        &stage,
        &limits,
        &ctx,
        |lock, events, files| {
            for file in files.iter().filter(|f| f.target == Target::GameData) {
                preflight(&file.destination, &targets.game_data).map_err(|e| e.message)?;
            }
            let installed: Vec<_> = files
                .iter()
                .filter(|file| file.target != Target::None)
                .map(|f| f.destination.to_string_lossy().into_owned())
                .collect();
            let destination = if targets.saves.as_os_str().is_empty() {
                &targets.game_data
            } else {
                &targets.saves
            };
            let result = json!({"directory":convert::display(destination),"installed":installed,"archive":hash,"events":events});
            library::commit(root, &targets.game_data, &sources, lock).map_err(|e| e.message)?;
            Ok(result)
        },
    );
    if let Err(reason) = result {
        if let Some(catalog) = graph.native_releases() {
            if let Some(pending) = catalog.pending() {
                return Err(CommandError::new(
                    "scmod_release_review",
                    json!({"id":pending.mod_id,"contract":pending.contract,"sha":pending.sha256})
                        .to_string(),
                ));
            }
            if let Some(hash) = catalog.unknown_installed() {
                return Err(CommandError::new("scmod_graphics_review", hash));
            }
        }
        return Err(error(reason));
    }
    result.map_err(error)
}

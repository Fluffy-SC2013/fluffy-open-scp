//! Instance-scoped, offline package management. Hosts supply archives, never verdicts.
use crate::{archive_install::*, check_file, digest, error};
use scmod::{
    Limits, OperationContext,
    manifest::{Dependency, Runtime},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackageLock {
    pub format: String,
    pub packages: BTreeMap<String, LockedPackage>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LockedPackage {
    pub version: String,
    pub archive_sha256: String,
}
/// Observed target facts; an unknown build must be resolved by the host scanner.
pub struct Environment {
    pub platform: String,
    pub build_id: String,
    pub products: BTreeSet<String>,
}
#[derive(Clone)]
struct Candidate {
    id: String,
    version: String,
    hash: String,
    runtime: Runtime,
    archive: Option<PathBuf>,
}
/// Verified local registry. HTTP/authentication/cache fetching can supply files here.
#[derive(Default)]
pub struct Catalog {
    candidates: BTreeMap<String, Vec<Candidate>>,
}
impl Catalog {
    pub fn add(
        &mut self,
        path: &Path,
        environment: &Environment,
        limits: &Limits,
        context: &OperationContext,
    ) -> Result<(), String> {
        let archive =
            scmod::verify(fs::File::open(path).map_err(error)?, limits, context).map_err(error)?;
        let manifest = archive.manifest();
        let game = &manifest.runtime.game;
        if !game.platforms.contains(&environment.platform)
            || !game.build_ids.contains(&environment.build_id)
            || game
                .required_products
                .iter()
                .any(|p| !environment.products.contains(p))
        {
            return Err(format!("game_incompatible: {}", manifest.id));
        }
        self.candidates
            .entry(manifest.id.clone())
            .or_default()
            .push(Candidate {
                id: manifest.id.clone(),
                version: manifest.version.clone(),
                hash: archive.report().archive_sha256.as_str().into(),
                runtime: manifest.runtime.clone(),
                archive: Some(path.canonicalize().map_err(error)?),
            });
        Ok(())
    }
}
pub struct Resolution {
    lock: PackageLock,
    order: Vec<Candidate>,
    registry: Vec<(PathBuf, String)>,
    game: PathBuf,
}
impl Resolution {
    pub fn lock(&self) -> &PackageLock {
        &self.lock
    }
}
fn registry(game: &Path) -> Result<Vec<(PathBuf, String)>, String> {
    let root = game
        .parent()
        .ok_or("Missing game root")?
        .join(".openscp/scmod");
    for p in root.ancestors() {
        check_file(p)?;
    }
    if !root.exists() {
        return Ok(vec![]);
    }
    let mut rows = Vec::new();
    let mut total = 0;
    for entry in fs::read_dir(root).map_err(error)? {
        let path = entry.map_err(error)?.path();
        check_file(&path)?;
        if path.extension().is_none_or(|v| v != "json") {
            continue;
        }
        let size = fs::metadata(&path).map_err(error)?.len();
        total += size;
        if rows.len() >= 4096 || size > 4 << 20 || total > 64 << 20 {
            return Err("registry_limit".into());
        }
        rows.push((path.clone(), digest(&fs::read(path).map_err(error)?)));
    }
    rows.sort();
    Ok(rows)
}
fn installed(
    game: &Path,
    rows: &[(PathBuf, String)],
) -> Result<BTreeMap<String, Candidate>, String> {
    let mut out = BTreeMap::new();
    for (path, hash) in rows {
        let bytes = fs::read(path).map_err(error)?;
        if digest(&bytes) != *hash {
            return Err("registry_changed".into());
        }
        let row: serde_json::Value = serde_json::from_slice(&bytes).map_err(error)?;
        let id = row["id"].as_str().ok_or("Invalid installed identity")?;
        let archive_hash = row["archiveSha256"]
            .as_str()
            .ok_or("Invalid installed hash")?;
        scmod::Sha256Digest::try_from(archive_hash.to_owned())?;
        if !scmod::manifest::validate_id(id)
            || *path != installed_receipt(game, id)
            || !is_installed(game, id, archive_hash)
        {
            return Err(format!("installed_integrity: {id}"));
        }
        let version = row["version"].as_str().ok_or("Invalid installed version")?;
        semver::Version::parse(version).map_err(error)?;
        out.insert(
            id.into(),
            Candidate {
                id: id.into(),
                version: version.into(),
                hash: archive_hash.into(),
                runtime: serde_json::from_value(row["runtime"].clone()).map_err(error)?,
                archive: None,
            },
        );
    }
    Ok(out)
}
fn matches(dep: &Dependency, version: &str) -> Result<bool, String> {
    Ok(scmod::VersionRange::parse(&dep.version)
        .map_err(error)?
        .matches(&semver::Version::parse(version).map_err(error)?))
}
fn valid(selected: &BTreeMap<String, Candidate>) -> Result<bool, String> {
    for package in selected.values() {
        for dep in package
            .runtime
            .requires
            .iter()
            .chain(&package.runtime.optional)
        {
            if let Some(version) = crate::capability_version(&dep.id) {
                if !matches(dep, version)? {
                    return Ok(false);
                }
            } else if let Some(other) = selected.get(&dep.id) {
                if !matches(dep, &other.version)? {
                    return Ok(false);
                }
            }
        }
        for dep in &package.runtime.conflicts {
            if let Some(other) = selected.get(&dep.id) {
                if matches(dep, &other.version)? {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}
fn solve(
    catalog: &Catalog,
    selected: BTreeMap<String, Candidate>,
    pending: BTreeSet<String>,
    budget: &mut usize,
) -> Result<Option<BTreeMap<String, Candidate>>, String> {
    if *budget == 0 || selected.len() + pending.len() > 256 {
        return Err("resolution_limit".into());
    }
    *budget -= 1;
    if !valid(&selected)? {
        return Ok(None);
    }
    let mut pending = pending;
    for package in selected.values() {
        for dep in &package.runtime.requires {
            if crate::capability_version(&dep.id).is_none() && !selected.contains_key(&dep.id) {
                pending.insert(dep.id.clone());
            }
        }
    }
    let Some(id) = pending.pop_first() else {
        return Ok(Some(selected));
    };
    if selected.contains_key(&id) {
        return solve(catalog, selected, pending, budget);
    }
    let mut choices = catalog.candidates.get(&id).cloned().unwrap_or_default();
    choices.sort_by(|a, b| {
        a.archive
            .is_some()
            .cmp(&b.archive.is_some())
            .then_with(|| {
                semver::Version::parse(&b.version)
                    .unwrap()
                    .cmp(&semver::Version::parse(&a.version).unwrap())
            })
            .then(a.hash.cmp(&b.hash))
    });
    for candidate in choices {
        let mut next = selected.clone();
        next.insert(id.clone(), candidate);
        if let Some(result) = solve(catalog, next, pending.clone(), budget)? {
            return Ok(Some(result));
        }
    }
    Ok(None)
}
/// Resolve the whole instance, preserving installed packages unless explicitly requested.
/// One version per ID is required because SimCity has one shared resource namespace.
pub fn resolve(
    catalog: &Catalog,
    roots: &[Dependency],
    targets: &Targets,
    frozen: Option<&PackageLock>,
) -> Result<Resolution, String> {
    if roots.is_empty()
        || roots.len() > 256
        || catalog.candidates.values().map(Vec::len).sum::<usize>() > 4096
    {
        return Err("resolution_limit".into());
    }
    let game = targets.game_data.canonicalize().map_err(error)?;
    let registry = registry(&game)?;
    let installed = installed(&game, &registry)?;
    let mut catalog = Catalog {
        candidates: catalog.candidates.clone(),
    };
    for candidate in installed.values() {
        catalog
            .candidates
            .entry(candidate.id.clone())
            .or_default()
            .push(candidate.clone());
    }
    for root in roots {
        scmod::VersionRange::parse(&root.version).map_err(error)?;
        // Explicit roots may upgrade; dependencies otherwise prefer installed versions.
        if let Some(choices) = catalog.candidates.get_mut(&root.id) {
            choices.retain(|c| c.archive.is_some());
        }
    }
    // Root constraints must participate in every branch of the solver.
    for root in roots {
        if let Some(choices) = catalog.candidates.get_mut(&root.id) {
            let mut allowed = Vec::new();
            for choice in choices.drain(..) {
                if matches(root, &choice.version)? {
                    allowed.push(choice);
                }
            }
            *choices = allowed;
        }
    }
    if let Some(lock) = frozen {
        if lock.format != "openscp.mod-lock/1" {
            return Err("invalid_lock".into());
        }
        for (id, choices) in &mut catalog.candidates {
            choices.retain(|c| {
                lock.packages
                    .get(id)
                    .is_some_and(|p| p.version == c.version && p.archive_sha256 == c.hash)
            });
        }
    }
    let selected = solve(
        &catalog,
        BTreeMap::new(),
        roots
            .iter()
            .map(|r| r.id.clone())
            .chain(installed.keys().cloned())
            .collect(),
        &mut 100_000,
    )?
    .ok_or("dependency_unsatisfiable")?;
    let lock = PackageLock {
        format: "openscp.mod-lock/1".into(),
        packages: selected
            .iter()
            .map(|(id, c)| {
                (
                    id.clone(),
                    LockedPackage {
                        version: c.version.clone(),
                        archive_sha256: c.hash.clone(),
                    },
                )
            })
            .collect(),
    };
    if frozen.is_some_and(|old| *old != lock) {
        return Err("frozen_lock_changed".into());
    }
    fn visit(
        id: &str,
        selected: &BTreeMap<String, Candidate>,
        active: &mut BTreeSet<String>,
        done: &mut BTreeSet<String>,
        order: &mut Vec<Candidate>,
    ) -> Result<(), String> {
        if done.contains(id) {
            return Ok(());
        }
        if !active.insert(id.into()) {
            return Err(format!("dependency_cycle: {id}"));
        }
        let package = &selected[id];
        for dep in &package.runtime.requires {
            if selected.contains_key(&dep.id) {
                visit(&dep.id, selected, active, done, order)?;
            }
        }
        active.remove(id);
        done.insert(id.into());
        if package.archive.is_some() {
            order.push(package.clone());
        }
        Ok(())
    }
    let mut order = Vec::new();
    let mut done = BTreeSet::new();
    for id in selected.keys() {
        visit(id, &selected, &mut BTreeSet::new(), &mut done, &mut order)?;
    }
    Ok(Resolution {
        lock,
        order,
        registry,
        game,
    })
}
/// Install dependency-first. Nested existing transactions roll back the complete graph
/// when a later package, capability, or the host inventory callback fails.
pub fn install<T>(
    resolution: &Resolution,
    targets: &Targets,
    staging: &Path,
    limits: &Limits,
    context: &OperationContext,
    commit: impl FnOnce(
        &PackageLock,
        &[scmod::update::ModInstallEvent],
        &[InstalledFile],
    ) -> Result<T, String>,
) -> Result<T, String> {
    let root = resolution.game.parent().ok_or("Missing game root")?;
    crate::ensure_installation_closed(root)?;
    let guard_path = root.join(".openscp-manager.lock");
    let guard_file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&guard_path)
        .map_err(|e| format!("instance_busy: {e}"))?;
    struct Guard(PathBuf, Option<fs::File>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.1.take();
            let _ = fs::remove_file(&self.0);
        }
    }
    let _guard = Guard(guard_path, Some(guard_file));
    if targets.game_data.canonicalize().map_err(error)? != resolution.game
        || registry(&resolution.game)? != resolution.registry
    {
        return Err("registry_changed".into());
    }
    installed(&resolution.game, &resolution.registry)?;
    // Verify every selected archive again before the first target write.
    for candidate in &resolution.order {
        let archive = scmod::verify(
            fs::File::open(candidate.archive.as_ref().unwrap()).map_err(error)?,
            limits,
            context,
        )
        .map_err(error)?;
        if archive.report().archive_sha256.as_str() != candidate.hash {
            return Err("archive_changed".into());
        }
    }
    fn apply<
        T,
        F: FnOnce(
            &PackageLock,
            &[scmod::update::ModInstallEvent],
            &[InstalledFile],
        ) -> Result<T, String>,
    >(
        resolution: &Resolution,
        index: usize,
        targets: &Targets,
        staging: &Path,
        limits: &Limits,
        context: &OperationContext,
        mut events: Vec<scmod::update::ModInstallEvent>,
        mut files: Vec<InstalledFile>,
        commit: F,
    ) -> Result<T, String> {
        if index == resolution.order.len() {
            return commit(&resolution.lock, &events, &files);
        }
        let candidate = &resolution.order[index];
        let stage = staging.join(index.to_string());
        let plan = crate::archive_install::prepare_archive_graph(
            candidate.archive.as_ref().unwrap(),
            targets,
            &stage,
            limits,
            context,
            true,
        )?;
        if plan.archive_sha256 != candidate.hash {
            return Err("archive_changed".into());
        }
        events.push(plan.event().clone());
        files.extend(plan.files.clone());
        install_archive(&plan, &stage, |_| {
            apply(
                resolution,
                index + 1,
                targets,
                staging,
                limits,
                context,
                events,
                files,
                commit,
            )
        })
    }
    apply(
        resolution,
        0,
        targets,
        staging,
        limits,
        context,
        vec![],
        vec![],
        |lock, events, files| {
            let path = root.join(".openscp/mod-lock.json");
            for p in path.ancestors() {
                check_file(p)?;
            }
            let bytes = serde_json::to_vec_pretty(lock).map_err(error)?;
            let previous = if path.exists() {
                Some(digest(&fs::read(&path).map_err(error)?))
            } else {
                None
            };
            let plan = crate::InstallPlan {
                runtime: serde_json::Value::Null,
                ui: serde_json::Value::Null,
                backups: vec![crate::backup(
                    path.clone(),
                    previous.as_deref(),
                    &digest(&bytes),
                )?],
                receipt: None,
                game_root: root.to_owned(),
            };
            crate::transaction(&plan, staging, || {
                crate::write_atomic(&path, &bytes, path.exists())?;
                commit(lock, events, files)
            })
        },
    )
}

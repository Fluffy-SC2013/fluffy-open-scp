//! Batch-local counterpart of resolve_all. The native editor consumes package
//! handles directly and must not register them in a different page's session.
use super::*;

pub struct Catalog {
    packages: Vec<(u64, Arc<Package>)>,
}

pub struct Candidate {
    pub package: Arc<Package>,
    pub id: dbpf::ResourceId,
    pub tree: bool,
}

impl Catalog {
    /// Explorer sessions already own their source and its editor dependencies.
    /// Keep the selected package first and exclude parallel game installations.
    pub fn from_state(state: &crate::activity::AppState, source_id: u64) -> Option<Self> {
        let current = state.packages.get(source_id).ok()?;
        let directory = current.path().parent()?;
        let scripts = ecogame_dirs(&[(source_id, current.clone())])
            .iter()
            .flat_map(|dir| ecogame_packages(dir))
            .filter_map(|path| path.canonicalize().ok())
            .collect::<std::collections::HashSet<_>>();
        let mut packages = state.packages.all_packages_with_ids().ok()?;
        packages.retain(|(_, pkg)| {
            pkg.path().parent() == Some(directory) || scripts.contains(pkg.path())
        });
        packages.sort_by_key(|(id, pkg)| (*id != source_id, pkg.path().to_owned(), *id));
        packages.dedup_by(|a, b| a.1.path() == b.1.path());
        Some(Self { packages })
    }

    pub fn open(root: &Path) -> Option<Self> {
        let root = crate::game_paths::simcity_data(root)
            .ok()?
            .canonicalize()
            .ok()?;
        let mut packages = Vec::new();
        for name in [
            "SimCity_Game.package",
            "SimCity_Graphics.package",
            "SimCity_App.package",
            "SimCityDataEP1.package",
            "SimCity_DLC0.package",
        ] {
            let path = root.join(name);
            if !path.is_file() {
                continue;
            }
            if !std::fs::symlink_metadata(&path).ok()?.is_file()
                || path.canonicalize().ok()?.parent() != Some(root.as_path())
            {
                return None;
            }
            if let Ok(package) = Package::open(path) {
                packages.push((packages.len() as u64 + 1, Arc::new(package)));
            }
        }
        // Same latest-per-family script sources as the editor, with no global
        // registration. Opening a scene never closes a live browser handle.
        for dir in ecogame_dirs(&packages) {
            for path in ecogame_packages(&dir) {
                if packages.len() + 2 >= crate::package_service::MAX_OPEN_PACKAGES {
                    break;
                }
                if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
                    && let Ok(package) = Package::open(path)
                {
                    packages.push((packages.len() as u64 + 1, Arc::new(package)));
                }
            }
        }
        Some(Self { packages })
    }

    pub fn direct(&self, id: dbpf::ResourceId) -> Option<Candidate> {
        if id.type_id != RW4_MODEL_TYPE {
            return None;
        }
        let (_, package) = self.packages.iter().find(|(_, p)| p.entry(id).is_some())?;
        Some(Candidate {
            package: package.clone(),
            id,
            tree: TREE_PART_MODELS.contains(&id.instance),
        })
    }

    pub fn resolve(&self, resource_id: u32) -> Vec<Candidate> {
        let packages = &self.packages;
        let Some(result) = resolve_one(packages, resource_id)
            .or_else(|| inheritance::resolve_inherited(packages, resource_id))
            .or_else(|| resolve_direct_model(packages, resource_id))
        else {
            return vec![];
        };
        let tree = matches!(result.source.as_str(), "tree" | "tree_model");
        result
            .models
            .into_iter()
            .filter_map(|model| {
                if model.type_id != RW4_MODEL_TYPE {
                    return None;
                }
                // finish() sorts candidates by detail. Each LOD may belong to
                // another package, and zero group is a wildcard for resources.
                packages.iter().find_map(|(_, p)| {
                    let e = p.entries().iter().find(|e| {
                        e.id.type_id == model.type_id
                            && e.id.instance == model.instance
                            && (model.group == 0 || model.group == e.id.group)
                    })?;
                    Some(Candidate {
                        package: p.clone(),
                        id: e.id,
                        tree,
                    })
                })
            })
            .collect()
    }
}

//! Actor preview IO: discover source packages and register only resolved mesh owners.
use crate::host::State;
use crate::{
    activity::{AppState, CommandError},
    package_service::TgiDto,
};
use dbpf::Package;
use sc_properties::actor_model_chain::{ModelKey, Resolution, trace};
use serde::Deserialize;
use std::sync::Arc;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    package_id: u64,
    references: Vec<TgiDto>,
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn resolve_actor_models(
    state: State<'_, AppState>,
    request: Request,
) -> Result<Resolution, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        if request.references.len() > 32 {
            return Err(CommandError::internal("actor reference limit exceeded"));
        }
        let preferred = manager
            .get(request.package_id)
            .map_err(CommandError::from)?;
        let mut packages = manager
            .all_packages_with_ids()
            .map_err(CommandError::from)?;
        packages.sort_by_key(|(id, _)| (*id != request.package_id, *id));
        let mut dirs = vec![];
        if let Some(dir) = preferred.path().parent() {
            dirs.push(dir.to_path_buf());
        }
        if let Ok(Some(settings)) = store.app_settings() {
            if let Some(path) = settings.game_data_path {
                dirs.push(path.into());
            }
        }
        let mut paths = vec![];
        for dir in dirs {
            paths.extend(crate::game_assets::package_paths(&dir));
        }
        paths.sort();
        paths.dedup();
        // Keep unopened sources transient. Only packages owning resolved meshes are registered.
        let mut transient = vec![];
        for path in paths {
            if packages.iter().any(|(_, p)| p.path() == path) {
                continue;
            }
            if let Ok(pkg) = Package::open(&path) {
                transient.push(Arc::new(pkg));
            }
        }
        let base_len = packages.len();
        for (i, pkg) in transient.iter().enumerate() {
            packages.push((u64::MAX - i as u64, Arc::clone(pkg)));
        }
        let mut result = trace(
            &packages,
            request
                .references
                .into_iter()
                .map(|k| ModelKey {
                    type_id: k.type_id,
                    group: k.group,
                    instance: k.instance,
                })
                .collect(),
        );
        for model in &mut result.models {
            if let Some((_, pkg)) = packages[base_len..]
                .iter()
                .find(|(id, _)| *id == model.package_id)
            {
                model.package_id = manager
                    .open_reusable(pkg.path())
                    .map_err(CommandError::from)?;
            }
        }
        Ok(result)
    })
    .await
    .map_err(|e| CommandError::internal(e.to_string()))?
}

// cVignetteGame::FillEntryFromProps (0x70A7F0), lines 233–241,
// 525–529 and 664–674. The inherited default applies to actor rows
// without a per-palette template. An explicit null does not fall through.
pub(crate) fn station_templates(
    card: &mut crate::package_service::PropertyPreviewData,
    data: &[u8],
    package: &Package,
    manager: &crate::package_service::PackageManager,
    store: &sc_store::Store,
) {
    use crate::package_service::{SemanticCardData, locate_sim_source_packages};
    use sc_properties::{PropertyFile, Value, actor_graphics, vignette::Reference};
    let Some(SemanticCardData::ResourceEntry { scene, .. }) = &mut card.card else {
        return;
    };
    if !scene.actors.iter().any(|actor| actor.templates.is_empty()) {
        return;
    }
    let Ok(mut props) = PropertyFile::parse(data) else {
        return;
    };
    let ids: std::collections::HashSet<_> = actor_graphics::keys(&props, 0x0D64_9949)
        .into_iter()
        .map(|r| r.instance_id)
        .collect();
    if ids.is_empty() {
        return;
    }
    let mut seen = std::collections::HashSet::new();
    let mut sources = None;
    let mut open = None;
    while props.get(0x0DDC_8146).is_none() {
        let Some(Value::Key(parent)) = props.get(0x00B2_CCCB).and_then(|p| p.scalar()) else {
            return;
        };
        if !matches!(parent.type_id, 0 | 0x00B1_B104) {
            return;
        }
        let key = dbpf::ResourceId {
            type_id: 0x00B1_B104,
            group: parent.group,
            instance: parent.instance,
        };
        if seen.len() >= 32 || !seen.insert(key) {
            return;
        }
        let read = |pkg: &Package| {
            let entry = pkg.entry(key)?;
            if entry.decompressed_size > 16 * 1024 * 1024 {
                return None;
            }
            PropertyFile::parse(&pkg.read(entry).ok()?).ok()
        };
        let Some(parent) = read(package)
            .or_else(|| {
                open.get_or_insert_with(|| manager.all_packages_with_ids().unwrap_or_default())
                    .iter()
                    .find_map(|(_, p)| read(p))
            })
            .or_else(|| {
                sources
                    .get_or_insert_with(|| {
                        locate_sim_source_packages(manager, store).unwrap_or_default()
                    })
                    .iter()
                    .find_map(|(_, p)| read(p))
            })
        else {
            return;
        };
        props = parent;
    }
    let Some(Value::Key(k)) = props.get(0x0DDC_8146).and_then(|p| p.scalar()) else {
        return;
    };
    if matches!(k.instance, 0 | 0x2CA3_3BDB) {
        return;
    }
    for actor in &mut scene.actors {
        if actor.templates.is_empty() && ids.contains(&actor.id) {
            actor.templates.push(Reference {
                type_id: k.type_id,
                group_id: k.group,
                instance_id: k.instance,
            });
        }
    }
}

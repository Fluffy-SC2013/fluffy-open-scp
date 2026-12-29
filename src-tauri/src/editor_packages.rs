use crate::{
    activity::{AppState, CommandError},
    package_service::PackageManager,
};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Arc};
use crate::host::State;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorPackagesRequest {
    directory: String,
    kind: EditorPackageKind,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum EditorPackageKind {
    Assets,
    Terrain,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorPackage {
    package_id: u64,
    path: String,
}
#[derive(Serialize)]
pub struct EditorPackagesResult {
    packages: Vec<EditorPackage>,
    missing: Vec<String>,
}

const ASSET_PACKAGES: &[&str] = &[
    "SimCity_App.package",
    "SimCity_Game.package",
    "SimCityDataEP1.package",
    "SimCity_Graphics.package",
    "SimCity_DLC0.package",
];

fn acquire(
    manager: &PackageManager,
    directory: &str,
    kind: EditorPackageKind,
) -> EditorPackagesResult {
    let resolved = crate::game_paths::simcity_data(std::path::Path::new(directory)).ok();
    let directory = resolved.as_deref().unwrap_or(std::path::Path::new(directory));
    let names: &[&str] = match kind {
        EditorPackageKind::Assets => ASSET_PACKAGES,
        EditorPackageKind::Terrain => &[
            "SimCity_RegionTerrain0.package",
            "SimCity_RegionTerrain1.package",
        ],
    };
    let mut result = EditorPackagesResult {
        packages: vec![],
        missing: vec![],
    };
    for name in names {
        match manager.acquire_editor_package(&directory.join(name)) {
            Ok((package_id, package)) => result.packages.push(EditorPackage {
                package_id,
                path: package.path().to_string_lossy().into_owned(),
            }),
            Err(_) => result.missing.push((*name).into()),
        }
    }
    result
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn acquire_editor_packages(
    state: State<'_, AppState>,
    request: EditorPackagesRequest,
) -> Result<EditorPackagesResult, CommandError> {
    let manager = Arc::clone(&state.packages);
    crate::host::spawn_blocking(move || {
        let directory = crate::game_paths::simcity_data(std::path::Path::new(&request.directory))
            .map_err(|message| CommandError::new("simcity_data_required", message))?;
        Ok(acquire(&manager, &directory.to_string_lossy(), request.kind))
    })
    .await
    .map_err(|e| CommandError::internal(e.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn release_editor_packages(
    state: State<'_, AppState>,
    package_ids: Vec<u64>,
) -> Result<(), CommandError> {
    for id in package_ids {
        state
            .packages
            .release_editor_package(id)
            .map_err(CommandError::from)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use dbpf::{OverlayEntry, Package, ResourceId, write_uncompressed_overlay};
    fn fixture() -> PathBuf {
        let root = crate::test_scratch::scratch_base().join(format!(
            "editor-packages-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let bytes = write_uncompressed_overlay(&[OverlayEntry::new(
            ResourceId {
                type_id: 1,
                group: 2,
                instance: 3,
            },
            b"resource",
        )])
        .unwrap();
        std::fs::write(root.join("SimCity_Game.package"), bytes).unwrap();
        root
    }
    #[test]
    fn editor_packages_keep_explorer_and_other_pages_alive() {
        let root = fixture();
        let path = root.join("SimCity_Game.package");
        let manager = PackageManager::new();
        let first = acquire(&manager, root.to_str().unwrap(), EditorPackageKind::Assets);
        assert_eq!(first.packages.len(), 1);
        assert_eq!(first.missing.len(), 4);
        let editor = first.packages[0].package_id;
        let (explorer, _) = manager.insert(Package::open(&path).unwrap()).unwrap();
        let (second, _) = manager.acquire_editor_package(&path).unwrap();
        assert_ne!(editor, explorer);
        assert_ne!(editor, second);
        manager.release_editor_package(editor).unwrap();
        assert!(manager.get(editor).is_err());
        assert!(manager.get(explorer).is_ok());
        assert!(manager.get(second).is_ok());
        manager.close(explorer).unwrap();
        assert!(manager.get(second).is_ok());
        manager.release_editor_package(explorer).unwrap();
        manager.release_editor_package(second).unwrap();
        assert!(manager.all_packages_with_ids().unwrap().is_empty());
    }
    #[test]
    fn editor_packages_missing_directory_is_non_blocking() {
        let manager = PackageManager::new();
        let result = acquire(
            &manager,
            "nonexistent-directory-for-editor-test",
            EditorPackageKind::Terrain,
        );
        assert!(result.packages.is_empty());
        assert_eq!(
            result.missing,
            [
                "SimCity_RegionTerrain0.package",
                "SimCity_RegionTerrain1.package"
            ]
        );
    }
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn acquire_editor_file(
    state: State<'_, AppState>,
    path: String,
) -> Result<EditorPackage, CommandError> {
    let manager = Arc::clone(&state.packages);
    crate::host::spawn_blocking(move || {
        let (package_id, package) = manager.acquire_editor_package(&PathBuf::from(path))?;
        Ok::<_, crate::package_service::PackageError>(EditorPackage {
            package_id,
            path: package.path().to_string_lossy().into_owned(),
        })
    })
    .await
    .map_err(|e| CommandError::internal(e.to_string()))?
    .map_err(CommandError::from)
}

// Native editors keep the encoded texture and decoded pixels locally. Use the
// same package scope and atlas as raster_catalog::read_lot_preview_atlases,
// without the command's intermediate PNG, base64 and normal-map readback.
#[cfg(not(tauri_host))]
pub fn lot_surface(state: &AppState, directory: &str) -> Option<Vec<u8>> {
    let manager = &state.packages;
    let read = |p: &dbpf::Package| {
        let entry = p.entries().iter().find(|e| {
            e.id.instance == 0xA0DA9E6C && e.id.type_id == 0x2F4E681B
        })?;
        p.read(entry).ok()
    };
    if !directory.is_empty() {
        let dir = crate::game_paths::simcity_data(std::path::Path::new(directory)).ok()?;
        for name in ASSET_PACKAGES {
            let Ok((id, p)) = manager.acquire_editor_package(&dir.join(name)) else { continue };
            let bytes = read(&p);
            let _ = manager.release_editor_package(id);
            if bytes.is_some() {
                return bytes;
            }
        }
        return None;
    }
    manager.all_packages_with_ids().ok()?.iter().find_map(|(_, p)| read(p))
}

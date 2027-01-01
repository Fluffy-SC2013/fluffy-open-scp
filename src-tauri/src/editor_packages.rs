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

pub(crate) const ASSET_PACKAGES: &[&str] = &[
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
// without the command's intermediate PNG and base64 encoding.
#[cfg(not(tauri_host))]
pub fn lot_surface(state: &AppState, directory: &str) -> Option<Vec<u8>> {
    lot_sheet(state, directory, 0xA0DA9E6C)
}

#[cfg(not(tauri_host))]
pub fn lot_normal(state: &AppState, directory: &str) -> Option<Vec<u8>> {
    lot_sheet(state, directory, 0x60E7805D)
}

#[cfg(not(tauri_host))]
fn lot_sheet(state: &AppState, directory: &str, instance: u32) -> Option<Vec<u8>> {
    let manager = &state.packages;
    let read = |p: &dbpf::Package| {
        let entry = p.entries().iter().find(|e| {
            e.id.instance == instance && e.id.type_id == 0x2F4E681B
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

/// Read the authored LotMask weights for a native scene. Directory is the
/// host's game setting. The scene supplies only a property TGI. Keep the
/// editor handles local, even on missing, malformed or compressed inputs.
#[cfg(not(tauri_host))]
pub fn scene_ground(
    state: &AppState,
    directory: &str,
    tgi: dbpf::ResourceId,
) -> Option<(u32, u32, Vec<u8>)> {
    scene_ground_with_center(state, directory, tgi).map(|(w, h, raw, _)| (w, h, raw))
}

/// Also resolve the overlay anchor in the same property read as the mask.
/// See package_service::read_lot_editor_session and groundStage.ts.
#[cfg(not(tauri_host))]
pub fn scene_ground_with_center(
    state: &AppState,
    directory: &str,
    tgi: dbpf::ResourceId,
) -> Option<(u32, u32, Vec<u8>, Option<[f32; 2]>)> {
    use crate::package_service::{RESOURCE_DATA_MAX, find_raster_entry, resolve_lot_properties};

    if tgi.type_id != sc_properties::PROPERTY_RESOURCE_TYPE || directory.trim().is_empty() {
        return None;
    }
    let dir = crate::game_paths::simcity_data(std::path::Path::new(directory)).ok()?;
    // A preview scope borrows existing open mappings, but its temporary editor
    // identities never enter the Explorer or a concurrent scene's package pool.
    let manager = state.packages.preview_scope(Vec::new()).ok()?;
    let acquired = acquire(&manager, dir.to_str()?, EditorPackageKind::Assets);
    let result = (|| {
        let packages: Vec<_> = acquired
            .packages
            .iter()
            .filter_map(|p| manager.get(p.package_id).ok())
            .collect();
        let current = packages.iter().find(|p| p.entry(tgi).is_some())?;
        let read = |package: &dbpf::Package, id| {
            let entry = package.entry(id)?;
            if u64::from(entry.decompressed_size) > RESOURCE_DATA_MAX {
                return None;
            }
            package.read(entry).ok()
        };
        let root = sc_properties::PropertyFile::parse(&read(current, tgi)?).ok()?;
        let properties = resolve_lot_properties(root, current, &manager, &state.store);
        let document = sc_properties::LotEditorDocument::from_property_file(properties);
        let key = document.lot_mask?;
        let center = document.lot_offset.or_else(|| {
            let p = document.properties.get(0x00F9_EFBA)?;
            match p.scalar().or_else(|| p.array()?.first())? {
                sc_properties::Value::BoundingBox { min, max } => {
                    Some([(min[0] + max[0]) / 2., (min[1] + max[1]) / 2.])
                }
                _ => None,
            }
        });
        let (package, id) = std::iter::once(current)
            .chain(packages.iter())
            .find_map(|p| find_raster_entry(p, key).map(|id| (p, id)))?;
        let raster = rw4::RasterImage::parse(&read(package, id)?).ok()?;
        if !raster.is_raw_rgba() || !(1..=8192).contains(&raster.width)
            || !(1..=8192).contains(&raster.height)
        {
            return None;
        }
        // Same raw channel order and Y flip as decode_lot_mask_entry. In
        // particular, preserve RGB under zero alpha and partial brush weights.
        let mut rgba = raster.decode_top_mip_rgba().ok()?;
        let stride = raster.width as usize * 4;
        let rows = raster.height as usize;
        for y in 0..rows / 2 {
            let (above, below) = rgba.split_at_mut((rows - 1 - y) * stride);
            above[y * stride..(y + 1) * stride].swap_with_slice(&mut below[..stride]);
        }
        Some((raster.width, raster.height, rgba, center))
    })();
    for package in acquired.packages {
        let _ = manager.release_editor_package(package.package_id);
    }
    result
}

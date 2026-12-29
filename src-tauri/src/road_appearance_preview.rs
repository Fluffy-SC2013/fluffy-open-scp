use crate::activity::{AppState, CommandError};
use crate::package_service::{TgiDto, locate_sim_source_packages};
use sc_properties::map_assets::{RoadAssets, composed_road_appearance, road_appearance};
use std::sync::Arc;
use crate::host::State;

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_road_appearance(
    state: State<'_, AppState>,
    package_id: u64,
    tgi: TgiDto,
) -> Result<RoadAssets, CommandError> {
    if tgi.type_id != 0x00B1_B104 || tgi.group != 0x0955_8B7E {
        return Err(CommandError::internal("road_appearance_type"));
    }
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let selected = manager.get(package_id)?;
        if selected.entry(tgi.clone().into()).is_none() {
            return Err(CommandError::internal("road_appearance_missing"));
        }
        let installed = locate_sim_source_packages(&manager, &store).unwrap_or_default();
        let mut opened = manager.all_packages_with_ids()?;
        opened.sort_by_key(|(id, _)| *id);
        let dependencies = opened
            .iter()
            .filter(|(id, _)| *id != package_id)
            .map(|(_, package)| package.as_ref())
            .chain(installed.iter().map(|(_, package)| package))
            .collect::<Vec<_>>();
        road_appearance(&selected, tgi.group, tgi.instance, &dependencies)
            .ok_or_else(|| CommandError::internal("road_appearance_invalid"))
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_road_recipe_appearance(
    state: State<'_, AppState>,
    project: String,
    game_package: String,
    recipe: crate::road_asset::Recipe,
    future: bool,
    streetlights: crate::road_asset::Streetlights,
    composition: Option<crate::road_asset::composition::Composition>,
    draft_assets: Option<bool>,
    structure: Option<String>,
    scripts_package: Option<String>,
) -> Result<(u32, RoadAssets), CommandError> {
    use crate::road_asset::{Recipe, Streetlights};
    use dbpf::{Package, ResourceId};
    use sc_properties::{PropertyFile, Value};
    const PROP: u32 = 0x00B1_B104;

    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let root = crate::workspace::code_root(&store, &project)?;
        let game =
            crate::road_asset::open_source(&root, &game_package).map_err(CommandError::internal)?;
        let missing = || CommandError::internal("road_recipe_appearance_missing");
        let (_, instance) = recipe.donor();
        let instance = if let Some(view) = structure.as_deref() {
            let scripts =
                crate::road_asset::open_source(&root, scripts_package.as_deref().unwrap_or(""))
                    .map_err(CommandError::internal)?;
            crate::road_asset::series::preview_piece(&scripts, instance, view)
                .map_err(CommandError::internal)?
        } else {
            instance
        };
        let path_id = ResourceId {
            type_id: PROP,
            group: 0x40E1_C400,
            instance,
        };
        let bytes = game
            .read(game.entry(path_id).ok_or_else(missing)?)
            .map_err(|error| CommandError::internal(error.to_string()))?;
        let path = PropertyFile::parse(&bytes)
            .map_err(|error| CommandError::internal(error.to_string()))?;
        // Ground appearances: the futuristic column uses the separate CoT
        // material and excludes the below-grade wall rows in 0x10248904.
        let column = if future && !matches!(recipe, Recipe::Dirt) {
            0x107E_2B61
        } else {
            0x0953_2375
        };
        let path = if structure.is_some() {
            structure_path(&game, path, path_id.group, column)
        } else {
            path
        };
        let Some(Value::Key(key)) = path.get(column).and_then(|property| property.scalar()) else {
            return Err(missing());
        };
        let siblings = [
            "SimCity_Graphics.package",
            "SimCity_App.package",
            "SimCityDataEP1.package",
            "SimCity_DLC0.package",
        ]
        .into_iter()
        .filter_map(|name| Package::open(game.path().with_file_name(name)).ok())
        .collect::<Vec<_>>();
        let dependencies = siblings.iter().collect::<Vec<_>>();
        if structure.is_some() {
            return road_appearance(&game, key.group, key.instance, &dependencies)
                .map(|assets| (key.instance, assets))
                .ok_or_else(missing);
        }
        let composition = composition.unwrap_or_default();
        let mut assets = if composition.active() {
            let appearance = crate::road_asset::property(
                &game,
                crate::road_asset::property_id(key.group, key.instance),
            )
            .and_then(|base| {
                crate::road_asset::composition::appearance(&game, recipe, composition, future, base)
            })
            .map_err(CommandError::internal)?;
            composed_road_appearance(&game, key.instance, appearance, &dependencies)
        } else {
            road_appearance(&game, key.group, key.instance, &dependencies).ok_or_else(missing)?
        };
        // Develop shows an at-grade sample. The resource inspector still
        // exposes the entire extrusion, including below-grade wall panels.
        if let Some(ribbons) = assets.ribbons.get_mut(&key.instance) {
            ribbons.retain(|part| part.offset[2] >= -1.0);
        }
        if let Some(sweeps) = assets.sweeps.get_mut(&key.instance) {
            sweeps.retain(|part| {
                if part.offset[2] < -1.0 {
                    return false;
                }
                if future || !matches!(recipe, Recipe::HighStreet) || part.model != 0x4542_BF83 {
                    return true;
                }
                match streetlights {
                    Streetlights::Original | Streetlights::Both => true,
                    Streetlights::Left => part.offset[0] < 0.0,
                    Streetlights::Right => part.offset[0] > 0.0,
                    Streetlights::None => false,
                }
            });
        }
        if draft_assets.unwrap_or_default() {
            crate::road_asset::draft_preview::append(
                &game,
                &dependencies,
                future,
                streetlights,
                &mut assets,
            )
            .map_err(CommandError::internal)?;
        }
        Ok((key.instance, assets))
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

fn structure_path(
    game: &dbpf::Package,
    path: sc_properties::PropertyFile,
    group: u32,
    column: u32,
) -> sc_properties::PropertyFile {
    if path.get(column).is_some() {
        return path;
    }
    // Retail tunnel PathEntries can inherit the futuristic appearance; a zero
    // parent group references the current PathEntry group.
    sc_properties::flatten_parent_inheritance(path, |key| {
        crate::road_asset::property(
            game,
            crate::road_asset::property_id(
                if key.group == 0 { group } else { key.group },
                key.instance,
            ),
        )
        .ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tunnel_preview_resolves_normal_and_inherited_future_models() {
        let Some(root) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
            return;
        };
        let root = std::path::Path::new(&root);
        let game = dbpf::Package::open(root.join("SimCity_Game.package")).unwrap();
        let packages = [
            "SimCity_Graphics.package",
            "SimCity_App.package",
            "SimCityDataEP1.package",
            "SimCity_DLC0.package",
        ]
        .map(|name| dbpf::Package::open(root.join(name)).unwrap());
        for (column, expected) in [(0x0953_2375, 0x1F04_AFA4), (0x107E_2B61, 0xA93C_1579)] {
            let group = 0x40E1_C400;
            let file = crate::road_asset::property(
                &game,
                crate::road_asset::property_id(group, 0x1F04_AFA4),
            )
            .unwrap();
            let file = structure_path(&game, file, group, column);
            let Some(sc_properties::Value::Key(key)) = file.get(column).and_then(|p| p.scalar())
            else {
                panic!("missing tunnel appearance")
            };
            assert_eq!(key.instance, expected);
            let assets = road_appearance(
                &game,
                key.group,
                key.instance,
                &packages.iter().collect::<Vec<_>>(),
            )
            .unwrap();
            assert!(!assets.models.is_empty() && !assets.sweeps[&key.instance].is_empty());
        }
    }
}

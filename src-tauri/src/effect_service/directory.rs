use super::*;
use crate::package_service::{PackageError, RESOURCE_DATA_MAX, TgiDto};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Visual {
    index: usize,
    names: Vec<u32>,
    blocks: usize,
    emitters: usize,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum DirectoryPreview {
    Index {
        visuals: Vec<Visual>,
        imports: usize,
        exports: usize,
        partial: bool,
    },
    Selection(EffectDefinition),
}

fn parse_directory(
    bytes: &[u8],
    visual: Option<usize>,
    sources: impl FnOnce() -> Vec<Arc<dbpf::Package>>,
) -> Result<DirectoryPreview, PackageError> {
    let collection =
        SwarmCollection::parse(bytes).map_err(|e| PackageError::InvalidArgument(e.to_string()))?;
    let (particles, error) = decode_particle_components_prefix(&collection, bytes);
    let metas = decode_meta_particle_components(&collection, bytes);
    let partial = error.is_some() || metas.is_err();
    let metas = metas.unwrap_or_default();
    let candidates = |index| {
        let mut emitters = Vec::new();
        let mut unsupported = 0;
        collect_emitter_candidates(
            &collection,
            index,
            &particles,
            &metas,
            None,
            None,
            &mut Vec::new(),
            &mut emitters,
            &mut unsupported,
        );
        (emitters, unsupported)
    };
    if let Some(index) = visual {
        if index >= collection.visual_effects.len() {
            return Err(PackageError::InvalidArgument("invalid visual index".into()));
        }
        let (candidates, mut unsupported_blocks) = candidates(index);
        let materials = decode_effect_materials(&collection, bytes).unwrap_or_default();
        let packages = sources();
        let mut cache = HashMap::new();
        let emitters = candidates
            .into_iter()
            .filter_map(|candidate| {
                materialize_emitter(
                    candidate,
                    &packages,
                    &materials,
                    &mut cache,
                    &mut unsupported_blocks,
                )
            })
            .collect();
        return Ok(DirectoryPreview::Selection(EffectDefinition {
            effect_id: collection
                .exports
                .iter()
                .find(|e| e.effect_index == Some(index))
                .map_or(index as u32, |e| e.name_hash),
            emitters,
            unsupported_blocks,
        }));
    }
    // Keep internal visuals as well as aliases. Texture lookup is deferred to selection.
    let mut visuals: Vec<_> = collection
        .visual_effects
        .iter()
        .enumerate()
        .map(|(index, v)| Visual {
            index,
            names: Vec::new(),
            blocks: v.blocks.len(),
            emitters: candidates(index).0.len(),
        })
        .collect();
    for export in &collection.exports {
        if let Some(index) = export.effect_index {
            visuals[index].names.push(export.name_hash);
        }
    }
    Ok(DirectoryPreview::Index {
        visuals,
        imports: collection.imports.len(),
        exports: collection.exports.len(),
        partial,
    })
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn read_effect_directory(
    state: State<'_, AppState>,
    package_id: u64,
    tgi: TgiDto,
    visual: Option<usize>,
) -> Result<DirectoryPreview, CommandError> {
    let manager = Arc::clone(&state.packages);
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        if tgi.type_id != EFFECT_COLLECTION_TYPE {
            return Err(CommandError::new(
                "invalid_argument",
                "expected effect directory",
            ));
        }
        let current = manager.get(package_id).map_err(CommandError::from)?;
        let id = tgi.into();
        let entry = current
            .entry(id)
            .ok_or_else(|| CommandError::from(PackageError::ResourceNotFound(id)))?;
        if u64::from(entry.decompressed_size) > RESOURCE_DATA_MAX {
            return Err(CommandError::from(PackageError::LimitExceeded(
                RESOURCE_DATA_MAX as usize,
            )));
        }
        let bytes = current
            .read(entry)
            .map_err(PackageError::Dbpf)
            .map_err(CommandError::from)?;
        parse_directory(&bytes, visual, || {
            locate_effect_packages(&current, &manager, &store)
        })
        .map_err(CommandError::from)
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_directory_is_rejected() {
        assert!(parse_directory(&[0, 4, 0], None, || unreachable!()).is_err());
    }

    #[test]
    fn retail_directories() {
        let Some(root) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
            return;
        };
        let mut count = 0;
        let mut rendered = 0;
        for name in [
            "SimCity_App.package",
            "SimCity_DLC0.package",
            "SimCity_Graphics.package",
            "SimCity_Game.package",
            "SimCityDataEP1.package",
        ] {
            let Ok(package) = dbpf::Package::open(&std::path::PathBuf::from(&root).join(name))
            else {
                continue;
            };
            let package = Arc::new(package);
            for entry in package
                .entries()
                .iter()
                .filter(|e| e.id.type_id == EFFECT_COLLECTION_TYPE)
            {
                let bytes = package.read(entry).unwrap();
                let DirectoryPreview::Index {
                    visuals, partial, ..
                } = parse_directory(&bytes, None, || unreachable!()).unwrap()
                else {
                    panic!()
                };
                count += 1;
                println!(
                    "{name} {:08X}/{:08X} visuals={} playable={} partial={partial}",
                    entry.id.group, entry.id.instance,
                    visuals.len(),
                    visuals.iter().filter(|v| v.emitters > 0).count()
                );
                assert!(parse_directory(&bytes, Some(visuals.len()), || unreachable!()).is_err());
                if let Some(v) = visuals.iter().find(|v| v.emitters > 0) {
                    let DirectoryPreview::Selection(effect) =
                        parse_directory(&bytes, Some(v.index), || vec![package.clone()]).unwrap()
                    else {
                        panic!()
                    };
                    assert!(!effect.emitters.is_empty());
                    rendered += 1;
                }
            }
        }
        assert!(count > 0 && rendered > 0);
    }
}

//! Source preview only. The building shown in an individual graphics state
//! can have no placement of its own. Its owner explicitly lists the state
//! in 0CA5CF4A and supplies the transform for the whole set.
use super::{PROPERTY_RESOURCE_TYPE, Package, PackageManager, RESOURCE_DATA_MAX, ResourceId};
use rayon::prelude::*;
use sc_properties::{LotEditorDocument, PropertyFile};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

const STATES: u32 = 0x0CA5_CF4A;
#[path = "viewer_lot_check.rs"]
mod check;
pub use check::{Check, Frame, Local, Overflow, Owner, anchors, inspect};
pub type Matrix = [f32; 12];
pub type Index = HashMap<ResourceId, Option<Owner>>;

#[derive(Debug, Default)]
pub(super) struct Cache(Mutex<Option<Snapshot>>);

#[derive(Debug)]
struct Snapshot {
    files: Vec<(PathBuf, u64, SystemTime)>,
    // Do not keep mapped packages alive after a viewer is closed.
    states: Arc<OnceLock<Index>>,
}

impl Cache {
    pub(super) fn owner(
        &self,
        manager: &PackageManager,
        current: &Package,
        id: ResourceId,
    ) -> Option<Owner> {
        let mut opened = manager.all_packages().ok()?;
        opened.retain(|p| {
            p.path().parent() == current.path().parent()
                && (p.path() == current.path()
                    || p.path().file_name().is_some_and(|name| {
                        crate::editor_packages::ASSET_PACKAGES
                            .iter()
                            .any(|n| name.eq_ignore_ascii_case(n))
                    }))
        });
        opened.sort_unstable_by(|a, b| a.path().cmp(b.path()));
        opened.dedup_by(|a, b| a.path() == b.path());
        let files = opened
            .iter()
            .map(|p| {
                let meta = p.path().metadata().ok()?;
                Some((p.path().to_owned(), meta.len(), meta.modified().ok()?))
            })
            .collect::<Option<Vec<_>>>()?;
        let cache = {
            let mut guard = self.0.lock().ok()?;
            if guard.as_ref().is_none_or(|s| s.files != files) {
                *guard = Some(Snapshot {
                    files,
                    states: Arc::default(),
                });
            }
            guard.as_ref()?.states.clone()
        };
        cache
            .get_or_init(|| build(&opened))
            .get(&id)
            .copied()
            .flatten()
    }
}

pub fn build(packages: &[Arc<Package>]) -> Index {
    // Decode property lists once per set of source files on the existing worker
    // pool. Keep the merge deterministic even if two lists name the same state.
    let entries: Vec<_> = packages
        .iter()
        .flat_map(|package| {
            package
                .entries()
                .iter()
                .filter(|entry| {
                    entry.id.type_id == PROPERTY_RESOURCE_TYPE
                        && u64::from(entry.decompressed_size) <= RESOURCE_DATA_MAX
                })
                .map(move |entry| (package, entry))
        })
        .collect();
    let owners: Vec<_> = entries
        .into_par_iter()
        .filter_map(|(package, entry)| {
            let props = PropertyFile::parse(&package.read(entry).ok()?).ok()?;
            props.get(STATES)?;
            let owner = LotEditorDocument::from_property_file(props);
            let placement = owner
                .placement
                .as_ref()
                .and_then(|t| Matrix::try_from(t.matrix.as_slice()).ok())
                .filter(|m| {
                    m.iter().all(|x| x.is_finite())
                        && (m[0] * m[4] - m[1] * m[3]).abs() >= f32::EPSILON
                });
            let frame = Owner {
                parcel: check::parcel(&owner.properties),
                placement,
                size: owner
                    .lot_size
                    .filter(|v| v.iter().all(|x| x.is_finite() && *x > 0.)),
                offset: owner.lot_offset.filter(|v| v.iter().all(|x| x.is_finite())),
                mask: owner.lot_mask.map(|k| k.instance),
            };
            let states = owner
                .properties
                .get(STATES)?
                .keys()
                .filter(|key| {
                    key.instance != 0
                        && key.group != 0
                        && matches!(key.type_id, 0 | PROPERTY_RESOURCE_TYPE)
                })
                .map(|key| ResourceId {
                    type_id: PROPERTY_RESOURCE_TYPE,
                    group: key.group,
                    instance: key.instance,
                })
                .collect::<Vec<_>>();
            Some((states, frame))
        })
        .collect();
    let mut states = Index::new();
    for (targets, frame) in owners {
        for state in targets {
            // Conflicting owners have no single correct placement.
            states
                .entry(state)
                .and_modify(|value| {
                    if *value != Some(frame) {
                        *value = None;
                    }
                })
                .or_insert(Some(frame));
        }
    }
    states
}

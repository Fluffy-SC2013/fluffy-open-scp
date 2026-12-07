//! Evidence-based building identity. A shared inheritance root is NOT a building.
//! Hosts supply creation anchors from their catalog and resolve exact, effective
//! TGIs using their package precedence. No instance-only search or file mutation.
use crate::{
    ResourceId,
    properties::{Key, Kind, PropertyFile, Value},
};
use std::collections::HashSet;

pub const PROPERTY_TYPE: u32 = 0x00B1_B104;
pub const PARENT: u32 = 0x00B2_CCCB;
/// Menu2 creation target, also consumed by the existing application menu builder.
pub const MENU_UNIT: u32 = 0x0975_695F;
pub const MAX_CHAIN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreationAnchor {
    pub unit: ResourceId,
    /// Catalog/menu resource establishing that this Unit is a creation target.
    pub source: ResourceId,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreStatus {
    Resolved(CreationAnchor),
    Unanchored,
    Missing(ResourceId),
    Cycle(ResourceId),
    InvalidParent(ResourceId),
    UnsupportedRoot,
    DepthLimit,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreResolution {
    pub status: CoreStatus,
    /// Successfully loaded resources, leaf first. Never flattened or rewritten.
    pub chain: Vec<ResourceId>,
}
fn key(file: &PropertyFile, hash: u32) -> Result<Option<ResourceId>, ()> {
    let Some(property) = file.get(hash) else {
        return Ok(None);
    };
    let value = match &property.kind {
        Kind::Scalar(value) => value,
        Kind::Array(values) if values.len() == 1 => &values[0],
        _ => return Err(()),
    };
    let Value::Key(Key {
        type_id,
        group,
        instance,
    }) = value
    else {
        return Err(());
    };
    Ok(Some(ResourceId {
        type_id: if *type_id == 0 {
            PROPERTY_TYPE
        } else {
            *type_id
        },
        group: *group,
        instance: *instance,
    }))
}
/// Call only on a resource already identified as a Menu2 by the host's catalog.
/// Missing/malformed targets are not evidence. Type-zero PROP keys are normalized;
/// group and instance remain exact, including a zero group if explicitly present.
pub fn menu_anchor(menu: ResourceId, file: &PropertyFile) -> Option<CreationAnchor> {
    let unit = key(file, MENU_UNIT).ok()??;
    (menu.type_id == PROPERTY_TYPE && unit.type_id == PROPERTY_TYPE)
        .then_some(CreationAnchor { unit, source: menu })
}
/// Find the nearest proven creation identity along a leaf's parent chain.
/// No anchor means unresolved, even when a generic root has been reached.
/// Resolver errors propagate unchanged; missing resources, malformed parents,
/// cycles and depth limits are distinct from a successful identification.
pub fn resolve_core<E>(
    leaf: ResourceId,
    anchors: &[CreationAnchor],
    mut resolve: impl FnMut(ResourceId) -> Result<Option<PropertyFile>, E>,
) -> Result<CoreResolution, E> {
    let mut chain = Vec::new();
    let mut seen = HashSet::new();
    let mut current = leaf;
    let status = loop {
        if current.type_id != PROPERTY_TYPE {
            break CoreStatus::UnsupportedRoot;
        }
        if !seen.insert(current) {
            break CoreStatus::Cycle(current);
        }
        if chain.len() == MAX_CHAIN {
            break CoreStatus::DepthLimit;
        }
        let Some(file) = resolve(current)? else {
            break CoreStatus::Missing(current);
        };
        chain.push(current);
        if let Some(anchor) = anchors.iter().find(|anchor| anchor.unit == current) {
            break CoreStatus::Resolved(anchor.clone());
        }
        match key(&file, PARENT) {
            Ok(Some(parent)) if parent.type_id == PROPERTY_TYPE => current = parent,
            Ok(None) => break CoreStatus::Unanchored,
            _ => break CoreStatus::InvalidParent(current),
        }
    };
    Ok(CoreResolution { status, chain })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::properties::{PropType, Property, PropertyEncoding};
    fn id(group: u32, instance: u32) -> ResourceId {
        ResourceId {
            type_id: PROPERTY_TYPE,
            group,
            instance,
        }
    }
    fn file(hash: u32, target: ResourceId) -> PropertyFile {
        PropertyFile {
            claimed_count: 1,
            values: vec![Property {
                hash,
                prop_type: PropType::Key,
                kind: Kind::Scalar(Value::Key(Key {
                    type_id: target.type_id,
                    group: target.group,
                    instance: target.instance,
                })),
                encoding: PropertyEncoding::default(),
            }],
        }
    }
    #[test]
    fn resolves_derived_children_without_promoting_the_shared_template() {
        let (leaf, core, template, menu) = (id(1, 1), id(2, 2), id(3, 3), id(4, 4));
        let anchor = menu_anchor(menu, &file(MENU_UNIT, core)).unwrap();
        let result = resolve_core(leaf, &[anchor.clone()], |key| {
            Ok::<_, ()>(Some(if key == leaf {
                file(PARENT, core)
            } else {
                file(PARENT, template)
            }))
        })
        .unwrap();
        assert_eq!(result.status, CoreStatus::Resolved(anchor));
        assert_eq!(result.chain, [leaf, core]);
        let unanchored = resolve_core(template, &[], |_| {
            Ok::<_, ()>(Some(PropertyFile::default()))
        })
        .unwrap();
        assert_eq!(unanchored.status, CoreStatus::Unanchored);
    }
    #[test]
    fn preserves_full_tgis_and_normalizes_only_parent_property_type() {
        let leaf = id(1, 7);
        let core = id(2, 7);
        let anchor = CreationAnchor {
            unit: core,
            source: id(4, 1),
        };
        let mut partial = core;
        partial.type_id = 0;
        let result = resolve_core(leaf, &[anchor], |key| {
            Ok::<_, ()>(Some(if key == leaf {
                file(PARENT, partial)
            } else {
                PropertyFile::default()
            }))
        })
        .unwrap();
        assert_eq!(result.chain, [leaf, core]);
    }
    #[test]
    fn distinguishes_missing_cycles_invalid_parents_and_resolver_errors() {
        let leaf = id(1, 1);
        assert_eq!(
            resolve_core(leaf, &[], |_| Ok::<_, ()>(None))
                .unwrap()
                .status,
            CoreStatus::Missing(leaf)
        );
        assert_eq!(
            resolve_core(leaf, &[], |_| Ok::<_, ()>(Some(file(PARENT, leaf))))
                .unwrap()
                .status,
            CoreStatus::Cycle(leaf)
        );
        let mut invalid = file(PARENT, leaf);
        invalid.values[0].kind = Kind::Empty;
        assert_eq!(
            resolve_core(leaf, &[], |_| Ok::<_, ()>(Some(invalid.clone())))
                .unwrap()
                .status,
            CoreStatus::InvalidParent(leaf)
        );
        assert_eq!(
            resolve_core(leaf, &[], |_| Err::<Option<PropertyFile>, _>(
                "read failure"
            )),
            Err("read failure")
        );
    }
    #[test]
    fn bounds_untrusted_chains_and_rejects_non_property_roots() {
        assert_eq!(
            resolve_core(id(1, 0), &[], |key| Ok::<_, ()>(Some(file(
                PARENT,
                id(1, key.instance + 1)
            ))))
            .unwrap()
            .status,
            CoreStatus::DepthLimit
        );
        let mut invalid = id(1, 1);
        invalid.type_id = 12;
        assert_eq!(
            resolve_core(invalid, &[], |_| Ok::<_, ()>(None))
                .unwrap()
                .status,
            CoreStatus::UnsupportedRoot
        );
    }
}

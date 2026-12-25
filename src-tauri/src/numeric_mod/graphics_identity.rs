//! Application adapter only. All relationship semantics live in the SDK.
use super::*;
use openscp_building_sdk::building::{
    MENU_UNIT, MenuResolution,
    related::{RelatedIndex, Resolution},
    resolve_menu_anchor,
};
pub(super) fn index(
    ids: &[ResourceId],
    simulation: &std::collections::HashSet<ResourceId>,
    read: impl Fn(ResourceId) -> Result<Vec<u8>, String>,
) -> RelatedIndex {
    let units = ids
        .iter()
        .filter(|id| simulation.contains(id) && id.group & 0xffff == 0xC000)
        .copied()
        .collect::<Vec<_>>();
    let files = ids
        .iter()
        .filter_map(|id| {
            read(*id)
                .ok()
                .and_then(|b| PropertyFile::parse(&b).ok())
                .map(|f| (*id, f))
        })
        .collect::<Vec<_>>();
    let anchors = files
        .iter()
        .filter(|(_, f)| f.get(MENU_UNIT).is_some())
        .filter_map(|(id, f)| match resolve_menu_anchor(*id, f, &units) {
            MenuResolution::Resolved(anchor) => Some(anchor),
            _ => None,
        })
        .collect::<Vec<_>>();
    RelatedIndex::new(files, &units, &anchors)
}
pub(super) fn resolve(
    input: ResourceId,
    ids: &[ResourceId],
    simulation: &std::collections::HashSet<ResourceId>,
    read: impl Fn(ResourceId) -> Result<Vec<u8>, String>,
) -> Result<Option<(ResourceId, Vec<ResourceId>)>, String> {
    owner(index(ids, simulation, read).resolve(input))
}
pub(super) fn owner(result: Resolution) -> Result<Option<(ResourceId, Vec<ResourceId>)>, String> {
    match result {
        Resolution::Resolved { unit, witness, .. } => Ok(Some((unit, witness))),
        Resolution::Ambiguous { .. } => Err("numericStudio.errors.ambiguous".into()),
        Resolution::Missing(_) => Err("numericStudio.errors.notFound".into()),
        Resolution::InvalidInheritance(_) => Err("numericStudio.errors.inheritance".into()),
        Resolution::Unmapped => Ok(None),
    }
}

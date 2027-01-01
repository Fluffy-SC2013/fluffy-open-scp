//! Application adapter only. All relationship semantics live in the SDK.
use super::ResourceId;
use openscp_sdk::building::{
    MENU_UNIT, MenuResolution,
    related::{RelatedIndex, Resolution},
    resolve_menu_anchor,
};
use openscp_sdk::{ResourceId as SdkId, properties::PropertyFile};

// The editor and the published SDK use different DBPF crates. Preserve all
// three identity fields and parse the original bytes directly in the SDK.
fn sdk_id(
    ResourceId {
        type_id,
        group,
        instance,
    }: ResourceId,
) -> SdkId {
    SdkId {
        type_id,
        group,
        instance,
    }
}

fn editor_id(
    SdkId {
        type_id,
        group,
        instance,
    }: SdkId,
) -> ResourceId {
    ResourceId {
        type_id,
        group,
        instance,
    }
}

pub(super) fn lookup(
    input: ResourceId,
    ids: &[ResourceId],
    simulation: &std::collections::HashSet<ResourceId>,
    read: impl Fn(ResourceId) -> Result<Vec<u8>, String>,
) -> Resolution {
    let units = ids
        .iter()
        .filter(|id| simulation.contains(id) && id.group & 0xffff == 0xC000)
        .map(|&id| sdk_id(id))
        .collect::<Vec<_>>();
    let files = ids
        .iter()
        .filter_map(|id| {
            read(*id)
                .ok()
                .and_then(|b| PropertyFile::parse(&b).ok())
                .map(|f| (sdk_id(*id), f))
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
    RelatedIndex::new(files, &units, &anchors).resolve(sdk_id(input))
}
pub(super) fn resolve(
    input: ResourceId,
    ids: &[ResourceId],
    simulation: &std::collections::HashSet<ResourceId>,
    read: impl Fn(ResourceId) -> Result<Vec<u8>, String>,
) -> Result<Option<(ResourceId, Vec<ResourceId>)>, String> {
    owner(lookup(input, ids, simulation, read))
}
pub(super) fn owner(result: Resolution) -> Result<Option<(ResourceId, Vec<ResourceId>)>, String> {
    match result {
        Resolution::Resolved { unit, witness, .. } => Ok(Some((
            editor_id(unit),
            witness.into_iter().map(editor_id).collect(),
        ))),
        Resolution::Ambiguous { .. } => Err("numericStudio.errors.ambiguous".into()),
        Resolution::Missing(_) => Err("numericStudio.errors.notFound".into()),
        Resolution::InvalidInheritance(_) => Err("numericStudio.errors.inheritance".into()),
        Resolution::Unmapped => Ok(None),
    }
}

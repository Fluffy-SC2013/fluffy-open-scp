//! Existing resource-editor primitives through the SDK. Brush and wind behavior
//! retains the original implementation/type identity. No game/package discovery.
pub use sc_properties::region_state::edit::{CellEdit, feathered_stamp, round_stamp};
pub use sc_properties::region_state::wind::{
    WIND_DIRECTION_ID, read_wind_direction, set_wind_direction,
};

/// Bounded surgical map patching with the existing editor's CellEdit type.
/// Returns decoded bytes; the caller owns compression and publication.
pub fn patch_maps(
    source: &[u8],
    environment: u32,
    edits: &std::collections::BTreeMap<u32, Vec<CellEdit>>,
    limits: sc_save::Limits,
) -> crate::Result<Vec<u8>> {
    let total = edits
        .values()
        .try_fold(0usize, |n, v| n.checked_add(v.len()))
        .ok_or(sc_save::Error::Limit("edits"))?;
    if total > limits.max_total_cells {
        return Err(sc_save::Error::Limit("edits").into());
    }
    let changes = edits
        .iter()
        .map(|(&id, list)| {
            (
                id,
                list.iter()
                    .map(|e| sc_save::edit::CellEdit {
                        x: e.x,
                        y: e.y,
                        value: e.value,
                    })
                    .collect(),
            )
        })
        .collect();
    Ok(sc_save::edit::patch_maps(
        source,
        environment,
        &changes,
        limits,
    )?)
}

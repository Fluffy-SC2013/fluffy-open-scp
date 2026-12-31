//! Shared by map authoring and both production recipes. Only a working draft
//! and working terrain may be passed in. Never persist resolved control points.
use super::{map_boundary, map_editor, map_editor_terrain, map_ground_routes, map_shore};
use map_editor::Draft;
use map_ground_routes::CompiledRoute;
use sc_map::transport::Route;

pub(super) fn prepare(
    draft: &mut Draft,
    heights: &mut [u16],
) -> Result<Vec<CompiledRoute>, String> {
    map_boundary::connect_shipping(draft, heights);
    map_editor_terrain::apply_coastal_freeboard(draft, heights)?;
    let mut compiled = map_ground_routes::compile(draft, heights)?;
    map_ground_routes::roadbed_compiled(draft, &mut compiled, heights);
    if map_editor::is_expanded_8k(draft) {
        sc_map::native_8k::release::finish_water(heights, draft.sea_level)?;
    }
    Ok(compiled)
}

pub(super) fn resolve_shipping(
    draft: &Draft,
    heights: &[u16],
    routes: &mut Vec<Route>,
) -> Result<(), String> {
    routes.sort_by_key(|r| !sc_map::transport::is_highway_entry(r.entry_id));
    map_shore::append(draft, heights, routes)?;
    if draft.auto_shore == Some(true) {
        map_shore::split_junctions(routes);
        map_shore::guard_curves(draft, heights, routes);
    }
    Ok(())
}

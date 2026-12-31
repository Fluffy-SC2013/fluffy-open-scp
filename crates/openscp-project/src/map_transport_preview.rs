//! Preview the very same EcoPath spans and interchange instances that will
//! go into the package. Keep the live controls, undo state and height data
//! separate from boundary clipping, grading and generated coast geometry.
use super::{
    MapProject, map_boundary, map_editor::Draft, map_exits, map_ground_routes, map_transport,
};
use sc_map::{interchange::Placement, transport::Route};

#[derive(Default)]
pub struct MapTransport {
    pub routes: Vec<Route>,
    /// Graded centerlines before interchange cut-outs. Exit fractions are
    /// measured along these lines, including extension to the region limits.
    pub highway_paths: Vec<(String, Vec<[f32; 3]>)>,
    pub exits: Vec<Placement>,
    pub warning: Option<String>,
}

/// Lightweight project snapshot for background compilation. Do not clone the
/// project itself: it may also hold several MB of resource brush layers.
pub struct TransportInput {
    draft: Draft,
    heights: Vec<u16>,
    drawing_highway: Option<String>,
}

impl MapProject {
    pub fn transport_input(&self, heights: &[u16]) -> TransportInput {
        let draft = self.draft.clone();
        let heights = if draft.routes.iter().any(|r| r.vertices.len() >= 2) {
            heights.to_vec()
        } else {
            Vec::new()
        };
        TransportInput {
            draft,
            heights,
            drawing_highway: None,
        }
    }
}

impl TransportInput {
    /// While laying a road, only its authored span is visible. Exit placement
    /// and finished previews use the full production centreline.
    pub fn drawing_highway(mut self, id: Option<&str>) -> Self {
        self.drawing_highway = id.map(str::to_owned);
        self
    }

    pub fn compile(self) -> Result<MapTransport, String> {
        let Self {
            mut draft,
            mut heights,
            drawing_highway,
        } = self;
        draft
            .routes
            .retain(|r| r.vertices.len() >= 2 && r.kind != "air");
        if draft.routes.is_empty() {
            return Ok(MapTransport::default());
        }
        let side = (draft.side_meters / 8.).round() as usize;
        if side < 2 || heights.len() != side * side {
            return Err("map.terrain.invalidGrid".into());
        }

        // Skip a broken control polygon only in the display copy. Re-resolve
        // from the original points: a rejected route is no longer a junction.
        // Resolve the existing network without the unfinished highway so it
        // cannot shorten another road by acting as a premature junction.
        let drawing = drawing_highway.and_then(|id| {
            let i = draft
                .routes
                .iter()
                .position(|r| r.kind == "highway" && r.id == id)?;
            Some((i, draft.routes.remove(i)))
        });
        let mut warning = None;
        let mut work = draft.clone();
        while let Err(error) = map_boundary::snap_route_ends(&mut work) {
            let Some((_, id)) = error.split_once(": ") else {
                return Err(error);
            };
            let Some(i) = draft.routes.iter().position(|r| r.id == id) else {
                return Err(error);
            };
            draft.routes.remove(i);
            warning.get_or_insert(error);
            work.clone_from(&draft);
        }

        if let Some((index, route)) = drawing {
            work.routes.insert(index.min(work.routes.len()), route);
        }
        let compiled = map_transport::prepare(&mut work, &mut heights)?;
        let mut routes = map_ground_routes::transport_spans(&work, &compiled, &heights)?;
        let mut exits = Vec::new();
        if !work.highway_exits.is_empty() {
            // build() splits its argument in place. A failed exit must not
            // leave holes where the original road used to be.
            let mut split = routes.clone();
            match map_exits::build(&work, &compiled, &heights, &mut split) {
                Ok(placements) => {
                    routes = split;
                    exits = placements;
                }
                Err(error) => {
                    warning.get_or_insert(error);
                }
            }
        }
        map_transport::resolve_shipping(&work, &heights, &mut routes)?;
        for &site in &work.great_works {
            if let Err(error) =
                sc_map::great_works::connect(&mut routes, site, work.sea_level as f32, |x, y| {
                    map_ground_routes::sample_height(&work, &heights, side, x, y)
                })
            {
                warning.get_or_insert(error);
            }
        }
        if work.auto_shore == Some(true)
            && routes
                .iter()
                .any(|r| r.entry_id == sc_map::transport::SHIPPING_MAIN)
            && !routes
                .iter()
                .any(|r| r.entry_id == sc_map::transport::SHIPPING_SHORE)
        {
            warning.get_or_insert_with(|| "mapEditor.noConnectedShore".into());
        }
        // roadbed_compiled already concatenated each lane's spans and
        // deduplicated transition vertices. map_exits only mutates the
        // separate transport copy, so move the intact centerlines out here.
        let highway_paths = compiled
            .into_iter()
            .filter(|c| c.route.kind == "highway" && c.route.vertices.len() >= 2)
            .map(|c| (c.route.id, c.route.vertices))
            .collect();
        Ok(MapTransport {
            routes,
            highway_paths,
            exits,
            warning,
        })
    }
}

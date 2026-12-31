//! Generated elevation only. No package IO, road compilation, brush replay,
//! image encoding or six unrelated resource layers while browsing seeds.
use super::{map_editor, map_editor_terrain};
use sc_map::native_height::world;
use serde_json::Value;

pub struct LandformPreview {
    pub heights: Vec<u16>,
    pub side: usize,
    pub water: f64,
    pub flat: f64,
    pub range: (f64, f64),
    pub sea_level: f64,
}

impl LandformPreview {
    pub fn generate(value: Value) -> Result<Self, String> {
        Self::render(value, false)
    }

    /// Same normalized coordinates and elevation fit at 256². Omit expensive
    /// post-processing while dragging; only the final pass supplies UI stats.
    pub fn thumbnail(value: Value) -> Result<Self, String> {
        Self::render(value, true)
    }

    fn render(value: Value, thumbnail: bool) -> Result<Self, String> {
        let mut draft: map_editor::Draft =
            serde_json::from_value(value).map_err(|e| e.to_string())?;
        if draft.generation.landform.is_none() {
            return Err("mapEditor.invalidDraft".into());
        }
        draft.strokes.clear();
        map_editor::validate(&draft)?;
        if thumbnail {
            draft.side_meters = 2048.;
            draft.generation.processing = Some(map_editor::Processing {
                coast: 0,
                leveling: 0,
                erosion: 0,
            });
        }
        let side = map_editor_terrain::dims(&draft)?.0;
        let heights = map_editor_terrain::height_field(std::path::Path::new(""), &draft)?;
        let sea_level = draft.sea_level;
        // Count complete 64 m squares of dry land with at most 2 m relief.
        // This is an area estimate, not a zoning or road placement check.
        let mut water = 0;
        let mut flat = 0;
        let mut lo = u16::MAX;
        let mut hi = 0;
        for rows in heights.chunks(side * 8) {
            for x in (0..side).step_by(8) {
                let mut low = u16::MAX;
                let mut high = 0;
                for row in rows.chunks_exact(side) {
                    for &v in &row[x..(x + 8).min(side)] {
                        low = low.min(v);
                        high = high.max(v);
                        water += usize::from(world(v) <= sea_level);
                    }
                }
                if rows.len() == side * 8
                    && x + 8 <= side
                    && world(low) > sea_level
                    && world(high) - world(low) <= 2.
                {
                    flat += 64;
                }
                lo = lo.min(low);
                hi = hi.max(high);
            }
        }
        let percent = 100. / heights.len() as f64;
        Ok(Self {
            heights,
            side,
            range: (world(lo), world(hi)),
            sea_level,
            water: water as f64 * percent,
            flat: flat as f64 * percent,
        })
    }
}

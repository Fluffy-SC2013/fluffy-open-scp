//! Expansion planning from SharePack docs/01 sections 1–7 and its coordinate tool.
//! Pure offline planning; engine patches and runtime acceptance are separate.
//! Reuses the established World/Eco/Region frames without changing their semantics.
use crate::map_frames::{EcoGrid, RegionFrame, RegionTileFrame};
use crate::play_area::PlayArea;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExpansionRequest {
    /// City center in OpenSCP's region world frame, not image pixel coordinates.
    pub city_origin: [f32; 2],
    pub side_meters: f32,
    pub eco_size: u32,
    pub terrain_tex_size: u32,
    /// Existing vertical limits must be supplied; never invent them.
    pub vertical_bounds: [f32; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TileCoverage {
    pub tile: [i32; 2],
    /// Half-open pixel interval in a 256² mip0 height tile.
    pub min_pixel: [f32; 2],
    pub max_pixel: [f32; 2],
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpansionPlan {
    pub play_area: PlayArea,
    pub flat_scale: f32,
    pub eco_cell_meters: f32,
    pub terrain_texel_multiplier: u32,
    pub terrain_sample_spacing_meters: f32,
    pub lawn_uv_world_multiplier: f32,
    pub height_tiles: Vec<TileCoverage>,
    /// Relative to retail 128², per 32-bit simulation layer, excluding headers.
    pub extra_cell_bytes_per_layer: i64,
    /// Machine-readable contract IDs, not localized UI prose or proof of execution.
    pub required_contracts: Vec<&'static str>,
    pub runtime_verified: bool,
}

/// Explicit finite, bounded input gate before indexing or float-to-integer casts.
/// Planning currently targets the retail 32768 m region and square power-of-two maps.
pub fn plan(request: &ExpansionRequest) -> Result<ExpansionPlan, &'static str> {
    let r = request;
    if !r.side_meters.is_finite() || r.side_meters < 2048.0 || r.side_meters > 32768.0 {
        return Err("map.expansion.invalidSide");
    }
    if !r.city_origin.iter().all(|v| v.is_finite()) {
        return Err("map.expansion.invalidOrigin");
    }
    if !r.vertical_bounds.iter().all(|v| v.is_finite())
        || r.vertical_bounds[0] >= r.vertical_bounds[1]
    {
        return Err("map.expansion.invalidVerticalBounds");
    }
    // Morton phase/mask math needs powers of two; 65536 is the 16-bit domain.
    if !r.eco_size.is_power_of_two() || !(128..=65536).contains(&r.eco_size) {
        return Err("map.expansion.invalidEcoSize");
    }
    if !matches!(r.terrain_tex_size, 256 | 512) {
        return Err("map.expansion.unsupportedTerrainSize");
    }
    let half = r.side_meters * 0.5;
    let region = RegionFrame::retail();
    let min = r.city_origin.map(|v| v - half);
    let max = r.city_origin.map(|v| v + half);
    if !region.contains(min) || !region.contains(max) {
        return Err("map.expansion.outsideRegion");
    }
    let frame = RegionTileFrame::retail();
    let (first, _) = frame.locate(min);
    // Ceil minus one excludes the next tile when max lies exactly on a seam.
    let last = [0, 1].map(|a| ((max[a] - frame.origin[a]) / frame.tile_units()).ceil() as i32 - 1);
    let mut height_tiles = Vec::new();
    for y in first[1]..=last[1] {
        for x in first[0]..=last[0] {
            let tile = [x, y];
            let origin = [0, 1].map(|a| frame.origin[a] + tile[a] as f32 * frame.tile_units());
            height_tiles.push(TileCoverage {
                tile,
                min_pixel: [0, 1].map(|a| ((min[a] - origin[a]) / frame.meters_per_pixel).max(0.0)),
                max_pixel: [0, 1].map(|a| {
                    ((max[a] - origin[a]) / frame.meters_per_pixel).min(frame.tile_px as f32)
                }),
            });
        }
    }
    let mut required_contracts = vec![
        "play-area-before-road-and-zoning-init",
        "terrain-flat-scale",
        "region-height-and-ecology-pyramids",
        "simulation-map-images-and-graphics-map-bindings",
        "camera-all-constraint-layers",
        "save-reload-coordinate-identity",
    ];
    if half != 1024.0 {
        required_contracts.extend([
            "parcel-index-storage-and-full-lifecycle",
            "parcel-handle-stride-and-query-cleanup",
            "lawn-shader-world-uv-scale",
            "world-to-eco-lower-bound-guard",
            "transport-lifetime-and-sink-runtime-check",
        ]);
    }
    if r.terrain_tex_size != 256 {
        required_contracts.push("terrain-texel-engine-multiplier");
    }
    Ok(ExpansionPlan {
        play_area: PlayArea::city_box(
            [0.0; 2],
            half,
            Some(r.vertical_bounds),
            [r.eco_size as i32; 2],
        ),
        flat_scale: half,
        eco_cell_meters: EcoGrid::new(r.eco_size, half).cell(),
        terrain_texel_multiplier: r.terrain_tex_size - 1,
        terrain_sample_spacing_meters: r.side_meters / (r.terrain_tex_size - 1) as f32,
        lawn_uv_world_multiplier: 1.0 / r.side_meters,
        height_tiles,
        extra_cell_bytes_per_layer: (i64::from(r.eco_size).pow(2) - 128_i64.pow(2)) * 4,
        required_contracts,
        runtime_verified: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> ExpansionRequest {
        ExpansionRequest {
            city_origin: [0.0; 2],
            side_meters: 4096.0,
            eco_size: 256,
            terrain_tex_size: 256,
            vertical_bounds: [-1024.0, 1024.0],
        }
    }

    #[test]
    fn expanded_frames_agree_and_old_boundary_is_interior() {
        let p = plan(&request()).unwrap();
        assert_eq!(p.flat_scale, 2048.0);
        assert_eq!(p.eco_cell_meters, 16.0);
        assert_eq!(p.play_area.play_cell().size_xy(), [16.0; 2]);
        assert_eq!(p.terrain_texel_multiplier, 255);
        assert_eq!(p.lawn_uv_world_multiplier, 0.000244140625);
        let grid = EcoGrid::new(256, p.flat_scale);
        let s = grid.sample([1600.0, -1500.0]);
        assert_eq!((s.x, s.y), (228, 34));
        assert!(s.in_grid());
        assert_eq!(grid.world(&s), [1600.0, -1500.0]);
        assert_eq!(p.extra_cell_bytes_per_layer, 196608);
        assert!(!p.runtime_verified);
    }

    #[test]
    fn tile_coverage_is_half_open_and_origin_is_applied_once() {
        let p = plan(&request()).unwrap();
        assert_eq!(p.height_tiles.len(), 4);
        assert_eq!(p.height_tiles[0].tile, [7, 7]);
        assert_eq!(p.height_tiles[3].tile, [8, 8]);
        for t in &p.height_tiles {
            assert_eq!(t.min_pixel, [0.0; 2]);
            assert_eq!(t.max_pixel, [256.0; 2]);
        }
        let mut r = request();
        r.city_origin = [100.0, -300.0];
        let p = plan(&r).unwrap();
        assert_eq!(p.height_tiles.len(), 9);
        let pixels: f32 = p
            .height_tiles
            .iter()
            .map(|t| (t.max_pixel[0] - t.min_pixel[0]) * (t.max_pixel[1] - t.min_pixel[1]))
            .sum();
        assert_eq!(pixels, 512.0 * 512.0);
        assert_eq!(p.play_area.center_xy(), [0.0; 2]);
    }

    #[test]
    fn retail_and_high_resolution_keep_distinct_engine_requirements() {
        let mut r = request();
        r.side_meters = 2048.0;
        r.eco_size = 128;
        let p = plan(&r).unwrap();
        assert_eq!(p.flat_scale, 1024.0);
        assert_eq!(p.extra_cell_bytes_per_layer, 0);
        assert!(!p.required_contracts.contains(&"lawn-shader-world-uv-scale"));
        r.terrain_tex_size = 512;
        let p = plan(&r).unwrap();
        assert_eq!(p.terrain_texel_multiplier, 511);
        assert!(
            p.required_contracts
                .contains(&"terrain-texel-engine-multiplier")
        );
    }

    #[test]
    fn invalid_input_fails_before_coverage_or_sampling() {
        let mut r = request();
        r.eco_size = 300;
        assert_eq!(plan(&r).unwrap_err(), "map.expansion.invalidEcoSize");
        r = request();
        r.city_origin = [16000.0, 0.0];
        assert_eq!(plan(&r).unwrap_err(), "map.expansion.outsideRegion");
        r = request();
        r.side_meters = f32::NAN;
        assert_eq!(plan(&r).unwrap_err(), "map.expansion.invalidSide");
        r = request();
        r.vertical_bounds = [1.0, 1.0];
        assert_eq!(plan(&r).unwrap_err(), "map.expansion.invalidVerticalBounds");
    }

    #[test]
    fn entire_region_does_not_request_a_seventeenth_tile() {
        let mut r = request();
        r.side_meters = 32768.0;
        let p = plan(&r).unwrap();
        assert_eq!(p.height_tiles.len(), 256);
        assert_eq!(p.height_tiles.last().unwrap().tile, [15, 15]);
    }
}

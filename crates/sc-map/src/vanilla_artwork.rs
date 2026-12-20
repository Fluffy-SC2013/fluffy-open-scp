//! Offline Vanilla-style isometric artwork for region selection and city tiles.
//!
//! The renderer is deterministic and offline: it paints an isometric terrain
//! block (textured top face, brown cut sides and a soft drop shadow) from the
//! same authored fields used by the map editor. The region selection image is
//! 1280x720 and the city zoom icon is 350x245; both are RGBA PNGs with a fully
//! transparent background. Native terrain detail textures, beach foam and retail
//! forest models are used when supplied through [`ArtworkAssets`]; missing or
//! invalid assets fall back to a procedural palette and canopy clumps. Native
//! trees are textured, depth-tested triangles placed from the authored forest
//! density mask, with a decimated region LOD and full zoom meshes.
//!
//! Conventions: world X is east, world Y is north and both are centred on the
//! region origin ([-side_meters/2, side_meters/2]). Heights are native unsigned
//! samples `(z + 1024) * raw_per_meter`, row zero south. The top face is an
//! isometric diamond in the Vanilla/launcher orientation (top = NE, right = SE,
//! bottom = SW, left = NW): with normalized `east`/`north` in 0..=1,
//! `u = east - north`, `v = 1 - east - north`, `px = cx + half_w * u` and
//! `py = cy + half_h * v`.

use crate::authored_environment::Biome;

use crate::transport::{Route, is_rail_entry};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use sc_properties::map_assets::MapModel;
use std::io::Cursor;
use std::path::Path;

/// Region selection artwork width in pixels (stock IsometricMap slot).
pub const REGION_WIDTH: u32 = 1280;
/// Region selection artwork height in pixels.
pub const REGION_HEIGHT: u32 = 720;
/// City zoom icon width in pixels.
pub const CITY_ZOOM_WIDTH: u32 = 350;
/// City zoom icon height in pixels.
pub const CITY_ZOOM_HEIGHT: u32 = 245;

const SUPERSAMPLE: u32 = 3;
const ROAD_COLOR: [u8; 3] = [255, 234, 0];
const RAIL_COLOR: [u8; 3] = [255, 255, 255];
const LIGHT: [f64; 3] = [-0.32, 0.54, 0.78];
/// Retail water foam texture (`cWaterTextureSet::Init` beach_foam, group zero).
const WATER_FOAM_ID: u32 = 0xA8EA_F18E;
/// Native detail texture mean colour targets in slot order grass, dirt, cliff, sand.
const TEXTURE_TARGETS: [[f32; 3]; 4] = [
    [102.0, 152.0, 47.0],
    [158.0, 136.0, 102.0],
    [210.0, 202.0, 184.0],
    [214.0, 188.0, 118.0],
];

/// Optional retail appearance assets for the isometric renderer.
///
/// Every byte vector is an **encoded PNG**, not decoded RGBA: the renderer decodes
/// and tiles the images once per frame. This matches the payloads of the Tauri
/// `map-editor-assets` command (`terrainTextures`, `waterFoamPngBase64`,
/// `forestModels`). All fields are optional or may be empty: missing or invalid
/// assets silently fall back to the procedural palette, so a render never depends
/// on a game installation. [`ArtworkAssets::default()`] is the procedural fallback.
#[derive(Debug, Clone, Default)]
pub struct ArtworkAssets {
    /// Four 256x256 native terrain detail PNGs in slot order **grass, dirt, cliff,
    /// sand** (indices 0..=3). Missing slots (or a `None` array) use the
    /// procedural palette.
    pub terrain: Option<[Vec<u8>; 4]>,
    /// Native `beach_foam` PNG (RGBA; alpha is foam coverage). Missing or invalid
    /// falls back to the procedural foam pattern.
    pub water_foam: Option<Vec<u8>>,
    /// Native forest models (decoded by `sc_properties::map_assets`). Valid models
    /// with PNG textures are rasterised as depth-tested textured trees placed from
    /// the forest density mask; empty or invalid models fall back to procedural
    /// canopy clumps.
    pub forest_models: Vec<MapModel>,
}

/// Load native terrain detail textures, beach foam and forest models from an
/// OpenSCP-compatible `SimCityData` directory. Missing packages or assets degrade
/// to [`ArtworkAssets::default()`] where possible; only a missing/unreadable
/// `SimCity_App.package` is an error.
///
/// # Errors
///
/// Returns a short error string when `SimCity_App.package` cannot be opened.
pub fn load_native_assets_from_game_dir(dir: &Path, biome: Biome) -> Result<ArtworkAssets, String> {
    let app = dbpf::Package::open(dir.join("SimCity_App.package"))
        .map_err(|_| "vanilla_artwork.gameDataMissing".to_string())?;
    let faces = if biome == Biome::Temperate {
        sc_properties::region_3d::terrain_detail_pngs(&app)
    } else {
        sc_properties::region_3d::terrain_cubemap_pngs(&app, biome.diffuse_cubemap())
            .unwrap_or_else(|| sc_properties::region_3d::terrain_detail_pngs(&app))
    };
    let terrain = ["grass", "dirt", "cliff", "sand"]
        .map(|slot| faces.get(slot).cloned())
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .and_then(|slots| <[Vec<u8>; 4]>::try_from(slots).ok());
    let water_foam = sc_properties::map_assets::texture_png(&[&app], WATER_FOAM_ID)
        .and_then(|encoded| decode_base64(&encoded));
    let forest_models = dbpf::Package::open(dir.join("SimCity_Graphics.package"))
        .ok()
        .map(|gfx| sc_properties::map_assets::forest_models_for_ids(&gfx, &biome.tree_model_ids()))
        .unwrap_or_default();
    Ok(ArtworkAssets {
        terrain,
        water_foam,
        forest_models,
    })
}

/// Decode standard base64 into bytes (used only to unwrap the PNG payload from
/// [\`sc_properties::map_assets::texture_png\`], which returns base64 text).
fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let mut accumulator = 0u32;
    let mut bits = 0u32;
    for byte in input.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return None,
        };
        accumulator = (accumulator << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((accumulator >> bits) as u8);
            accumulator &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// One city plot in region metres.
///
/// `x` and `y` are the plot centre in the same world space as [`Route`]
/// vertices; `width_meters` and `height_meters` are the full plot extents. A
/// single-city 8 km region is one city at `(0, 0)` with 8192 m on both axes,
/// which maps to the whole field.
#[derive(Debug, Clone, PartialEq)]
pub struct ArtworkCity {
    /// Native city UID as a decimal string ("1026").
    pub uid: String,
    /// Plot centre X in region metres (east positive).
    pub x: f32,
    /// Plot centre Y in region metres (north positive).
    pub y: f32,
    /// Full plot width in metres (east-west).
    pub width_meters: f32,
    /// Full plot height in metres (north-south).
    pub height_meters: f32,
}

/// Authored fields sampled by the offline artwork renderer.
///
/// `heights` are native unsigned samples, row zero south. `forest` and `soil`,
/// when present, are `side * side` 0..=255 channels in the same row order:
/// forest is tree density and soil is grass/vegetation cover (low values read
/// as sand/rock). Routes use region metres; roads paint yellow and
/// rails paint white, while shipping and unknown entries are ignored.
#[derive(Debug, Clone, Copy)]
pub struct ArtworkField<'a> {
    /// Native height samples, `side * side`, row zero south.
    pub heights: &'a [u16],
    /// Grid side length in samples (2..=8192).
    pub side: usize,
    /// Full region edge length in metres.
    pub side_meters: f32,
    /// Sea level in world metres; land below it is water.
    pub sea_level: f32,
    /// Raw samples per metre, conventionally 65535 / 2048.
    pub raw_per_meter: f32,
    /// Regional biome palette.
    pub biome: Biome,
    /// Optional forest density, 0..=255, `side * side`.
    pub forest: Option<&'a [u8]>,
    /// Optional soil/vegetation cover, 0..=255, `side * side`.
    pub soil: Option<&'a [u8]>,
    /// Routes drawn on the region image; ignored by the city zoom.
    pub routes: &'a [Route],
    /// City plots in region metres.
    pub cities: &'a [ArtworkCity],
}

impl ArtworkField<'_> {
    /// Validate grid shapes, extents, scalar settings, cities and route geometry.
    ///
    /// # Errors
    ///
    /// Returns a stable code string when a field, city or route is invalid.
    pub fn validate(&self) -> Result<(), String> {
        let cells = self.side.saturating_mul(self.side);
        if !(2..=8192).contains(&self.side)
            || self.heights.len() != cells
            || !self.side_meters.is_finite()
            || self.side_meters <= 0.0
            || !self.raw_per_meter.is_finite()
            || self.raw_per_meter <= 0.0
            || !self.sea_level.is_finite()
        {
            return Err("vanilla_artwork.invalidField".into());
        }
        for layer in [self.forest, self.soil].into_iter().flatten() {
            if layer.len() != cells {
                return Err("vanilla_artwork.invalidField".into());
            }
        }
        for city in self.cities {
            if !city.x.is_finite()
                || !city.y.is_finite()
                || !city.width_meters.is_finite()
                || !city.height_meters.is_finite()
                || city.width_meters <= 0.0
                || city.height_meters <= 0.0
            {
                return Err("vanilla_artwork.invalidCity".into());
            }
        }
        crate::transport::encode_paths_smooth(self.routes)
            .map_err(|_| "vanilla_artwork.invalidRoutes".to_string())?;
        Ok(())
    }
}

/// Render the 1280x720 region-selection isometric block as an RGBA PNG.
///
/// The background is fully transparent. The top face spans the whole field,
/// roads are yellow and rails white; shipping and unknown route
/// entries are not drawn.
///
/// # Errors
///
/// Returns a validation or PNG encoding error string.
pub fn render_region_png(
    field: &ArtworkField<'_>,
    assets: &ArtworkAssets,
) -> Result<Vec<u8>, String> {
    field.validate()?;
    let viewport = Viewport {
        block: REGION_BLOCK,
        east0: 0.0,
        north0: 0.0,
        east_span: 1.0,
        north_span: 1.0,
    };
    render(field, &viewport, true, assets)
}

/// Render the 350x245 city zoom icon for `field.cities[city_index]` as an RGBA PNG.
///
/// The selected plot is projected onto the city block with the same projection
/// as the region image. Only terrain, water and forest are painted; roads and
/// city markers are omitted, matching the stock city tile.
///
/// # Errors
///
/// Returns a validation, city index or PNG encoding error string.
pub fn render_city_zoom_png(
    field: &ArtworkField<'_>,
    city_index: usize,
    assets: &ArtworkAssets,
) -> Result<Vec<u8>, String> {
    field.validate()?;
    let city = field
        .cities
        .get(city_index)
        .ok_or("vanilla_artwork.invalidCityIndex")?;
    let side = f64::from(field.side_meters);
    let width = f64::from(city.width_meters);
    let height = f64::from(city.height_meters);
    let (center_x, center_y) = coastward_zoom_center(field, city);
    let viewport = Viewport {
        block: ZOOM_BLOCK,
        east0: 0.5 + (center_x - width * 0.5) / side,
        north0: 0.5 + (center_y - height * 0.5) / side,
        east_span: width / side,
        north_span: height / side,
    };
    render(field, &viewport, false, assets)
}

/// Nudge the Zoom crop up to 240 m toward lower ground when the plot straddles a
/// coast. Vanilla Zoom tiles read sandier than the matching region box; the shift
/// is derived from the terrain gradient, so it is principled and never keyed to
/// city ids. Inland plots with weak relief keep their exact centre.
fn coastward_zoom_center(field: &ArtworkField<'_>, city: &ArtworkCity) -> (f64, f64) {
    let side_m = f64::from(field.side_meters);
    let width = f64::from(city.width_meters);
    let height = f64::from(city.height_meters);
    let cx = f64::from(city.x);
    let cy = f64::from(city.y);
    let sea = f64::from(field.sea_level);
    let (mut east_sum, mut east_n, mut west_sum, mut west_n): (f64, f64, f64, f64) =
        (0.0, 0.0, 0.0, 0.0);
    let (mut north_sum, mut north_n, mut south_sum, mut south_n): (f64, f64, f64, f64) =
        (0.0, 0.0, 0.0, 0.0);
    let (mut water, mut total): (f64, f64) = (0.0, 0.0);
    for iy in 0..7 {
        for ix in 0..7 {
            let ex = (ix as f64 - 3.0) / 3.0;
            let ey = (iy as f64 - 3.0) / 3.0;
            let wx = cx + ex * width * 0.62;
            let wy = cy + ey * height * 0.62;
            let e = (wx / side_m + 0.5).clamp(0.0, 1.0);
            let n = (wy / side_m + 0.5).clamp(0.0, 1.0);
            let rel = height_at(field, e, n) - sea;
            if rel < 0.0 {
                water += 1.0;
            }
            total += 1.0;
            if ex > 0.0 {
                east_sum += rel;
                east_n += 1.0;
            } else if ex < 0.0 {
                west_sum += rel;
                west_n += 1.0;
            }
            if ey > 0.0 {
                north_sum += rel;
                north_n += 1.0;
            } else if ey < 0.0 {
                south_sum += rel;
                south_n += 1.0;
            }
        }
    }
    if total == 0.0 || water / total > 0.55 {
        return (cx, cy);
    }
    let gx = east_sum / east_n.max(1.0) - west_sum / west_n.max(1.0);
    let gy = north_sum / north_n.max(1.0) - south_sum / south_n.max(1.0);
    let mag = gx.hypot(gy);
    if mag < 0.8 {
        return (cx, cy);
    }
    let shift = 173.0 * (mag / (mag + 8.0)).clamp(0.0, 1.0);
    let (dx, dy) = (-gx / mag * shift, -gy / mag * shift);
    let half_x = width * 0.5;
    let half_y = height * 0.5;
    let half = side_m * 0.5;
    (
        (cx + dx).clamp(-half + half_x, half - half_x),
        (cy + dy).clamp(-half + half_y, half - half_y),
    )
}

/// Free bilinear terrain height in world metres at normalized field coordinates.
fn height_at(field: &ArtworkField<'_>, east: f64, north: f64) -> f64 {
    let side = field.side;
    let raw = bilinear(
        |row, col| f64::from(field.heights[row * side + col]),
        side,
        east,
        north,
    );
    raw / f64::from(field.raw_per_meter) - 1024.0
}

/// Screen geometry and drop-shadow settings for one isometric block.
#[derive(Debug, Clone, Copy)]
struct IsoBlock {
    width: u32,
    height: u32,
    /// Top-face diamond centre in native pixels.
    cx: f32,
    cy: f32,
    /// Top-face half extents in native pixels.
    half_w: f32,
    half_h: f32,
    /// Vertical height of the cut sides in native pixels.
    side_px: f32,
    /// Water cut-layer thickness on side faces in native pixels.
    water_band_px: f32,
    /// Drop-shadow offset, blur sigma and peak opacity.
    shadow_dx: f32,
    shadow_dy: f32,
    shadow_sigma: f32,
    shadow_opacity: f32,
    /// Base cut-face soil colours for the shaded left and lit right faces.
    side_left: [f32; 3],
    side_right: [f32; 3],
    /// Strata wavelength in native pixels on the cut faces.
    strata_px: f32,
    /// Zoom images are brighter and warmer than the region artwork.
    gain: f32,
    /// Screen-space tree grid cell and canopy radius in native pixels.
    tree_cell: f32,
    tree_radius: f32,
}

/// Region block matching the Vanilla reference frame: top diamond x386..894,
/// y192..482 with 76 px cut sides and a soft shadow down to y`575.
const REGION_BLOCK: IsoBlock = IsoBlock {
    width: REGION_WIDTH,
    height: REGION_HEIGHT,
    cx: 640.0,
    cy: 337.0,
    half_w: 254.0,
    half_h: 145.0,
    side_px: 76.0,
    water_band_px: 13.0,
    shadow_dx: -1.5,
    shadow_dy: 10.0,
    shadow_sigma: 9.0,
    shadow_opacity: 0.48,
    side_left: [104.0, 83.0, 49.0],
    side_right: [134.0, 113.0, 76.0],
    strata_px: 12.5,
    gain: 1.0,
    tree_cell: 2.3,
    tree_radius: 2.3,
};

/// City block matching the Vanilla zoom frame: top diamond x17..331,
/// y11..197 with 19 px cut sides and a soft shadow down to y`240.
const ZOOM_BLOCK: IsoBlock = IsoBlock {
    width: CITY_ZOOM_WIDTH,
    height: CITY_ZOOM_HEIGHT,
    cx: 174.0,
    cy: 104.0,
    half_w: 157.0,
    half_h: 93.0,
    side_px: 19.0,
    water_band_px: 9.0,
    shadow_dx: -1.0,
    shadow_dy: 11.0,
    shadow_sigma: 9.0,
    shadow_opacity: 1.0,
    side_left: [137.0, 97.0, 53.0],
    side_right: [187.0, 138.0, 87.0],
    strata_px: 6.5,
    gain: 1.13,
    tree_cell: 5.4,
    tree_radius: 3.6,
};

/// Region-space rectangle sampled by the top face, in normalized field units.
#[derive(Debug, Clone, Copy)]
struct Viewport {
    block: IsoBlock,
    east0: f64,
    north0: f64,
    east_span: f64,
    north_span: f64,
}

impl Viewport {
    /// Map top-face local `(east, north)` in 0..=1 to normalized field coordinates.
    fn field_uv(&self, east: f64, north: f64) -> (f64, f64) {
        (
            self.east0 + east * self.east_span,
            self.north0 + north * self.north_span,
        )
    }
}

/// Bilinear grid sample; row zero is south and column zero is west.
fn bilinear<F: Fn(usize, usize) -> f64>(value: F, side: usize, east: f64, north: f64) -> f64 {
    let last = (side - 1) as f64;
    let gx = (east.clamp(0.0, 1.0) * side as f64 - 0.5).clamp(0.0, last);
    let gy = (north.clamp(0.0, 1.0) * side as f64 - 0.5).clamp(0.0, last);
    let x0 = gx.floor() as usize;
    let y0 = gy.floor() as usize;
    let x1 = (x0 + 1).min(side - 1);
    let y1 = (y0 + 1).min(side - 1);
    let fx = gx - x0 as f64;
    let fy = gy - y0 as f64;
    let top = value(y0, x0) * (1.0 - fx) + value(y0, x1) * fx;
    let bottom = value(y1, x0) * (1.0 - fx) + value(y1, x1) * fx;
    top * (1.0 - fy) + bottom * fy
}

/// Bilinear 0..=1 sample of an optional `side * side` byte layer.
fn layer_at(layer: Option<&[u8]>, side: usize, east: f64, north: f64) -> Option<f64> {
    layer.map(|values| {
        bilinear(
            |row, col| f64::from(values[row * side + col]) / 255.0,
            side,
            east,
            north,
        )
        .clamp(0.0, 1.0)
    })
}

/// Hermite smoothstep clamped to 0..=1 (edge0 < edge1 for an increasing ramp).
fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    if edge1 <= edge0 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Component-wise colour blend with `t` clamped to 0..=1.
fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Multiply every channel of a colour by `factor`.
fn scale(c: [f32; 3], factor: f32) -> [f32; 3] {
    [c[0] * factor, c[1] * factor, c[2] * factor]
}

/// Push a colour away from its luminance by `amount` (1.0 = unchanged).
fn saturate(c: [f32; 3], amount: f32) -> [f32; 3] {
    let lum = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
    [
        (lum + (c[0] - lum) * amount).clamp(0.0, 255.0),
        (lum + (c[1] - lum) * amount).clamp(0.0, 255.0),
        (lum + (c[2] - lum) * amount).clamp(0.0, 255.0),
    ]
}

/// Round and clamp a float colour to 8-bit RGB.
fn to_rgb(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| v.round().clamp(0.0, 255.0) as u8)
}

/// Deterministic 2D hash in 0..=1.
fn hash2(x: i32, y: i32, seed: u32) -> f64 {
    let mut n = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca6b) ^ seed;
    n ^= n >> 15;
    n = n.wrapping_mul(0x2c1b_3c6d);
    n ^= n >> 12;
    n = n.wrapping_mul(0x297a_2d39);
    n ^= n >> 15;
    f64::from(n) / f64::from(u32::MAX)
}

/// Smooth value noise in 0..=1 at world-space coordinates.
fn value_noise(x: f64, y: f64, seed: u32) -> f64 {
    let xf = x.floor();
    let yf = y.floor();
    let fx = x - xf;
    let fy = y - yf;
    let x0 = xf as i32;
    let y0 = yf as i32;
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let top = hash2(x0, y0, seed) + (hash2(x0 + 1, y0, seed) - hash2(x0, y0, seed)) * sx;
    let bottom =
        hash2(x0, y0 + 1, seed) + (hash2(x0 + 1, y0 + 1, seed) - hash2(x0, y0 + 1, seed)) * sx;
    top + (bottom - top) * sy
}

/// Three-octave fractal value noise in 0..=1.
fn fbm(x: f64, y: f64, seed: u32) -> f64 {
    0.55 * value_noise(x, y, seed)
        + 0.30 * value_noise(x * 2.03 + 17.1, y * 2.03 - 9.4, seed ^ 0x51ed)
        + 0.15 * value_noise(x * 4.10 - 4.7, y * 4.10 + 3.2, seed ^ 0x2f1d)
}

/// Shared region legend. Retail portals accept 0x5203387d and the Cape
/// Trinity junction units use 0x173e62c1 to connect it to ground highways.
pub(crate) fn route_color(entry: u32) -> Option<[u8; 3]> {
    if crate::interchange::regional(entry) || matches!(entry, 0x5203_387d | 0x173e_62c1) {
        Some(ROAD_COLOR)
    } else if is_rail_entry(entry) {
        Some(RAIL_COLOR)
    } else {
        None
    }
}

mod forest;
mod raster;
mod terrain;
use forest::draw_forest;
use raster::render;
use terrain::*;
#[cfg(test)]
mod tests;

//! Retail-style multi-city region compiler (`1 Region + 1..=16 × 2048 m Cities`).
//!
//! Produces a stock-compatible DBPF region overlay (`2048 / 4096 / 8192 / 16384 / 32768 m`
//! regional SVT terrain + `ED` forest pyramid + `CityList` + per-city `256×256` `F0` & `ENV`
//! + `Region 0` inter-city trade unit graph + `0x08068AEE` `ROUTES` + per-city `128×128`
//! `0x08068AED` bootstraps + multi-city locale & UI cards) without touching the single-city
//! `8192 × 8192 m` Native-8K pipeline.

use crate::half_coast::Build;
use crate::transport::{
    HIGHWAY_GROUND, Route, SHIPPING_MAIN, SHIPPING_SHORE, encode_paths_smooth, is_highway_entry,
    is_rail_entry,
};
use dbpf::{OverlayEntry, Package, ResourceId};
use sc_properties::{
    Key, Kind, PropertyFile, Value,
    region_3d::fnv1_lower,
    region_authoring::{RegionLocale, RetailSources},
    region_bootstrap,
    region_map::{SHARED_ED_GRID, SHARED_TILE_GRID},
    region_state::{
        authoring::portal_rotation_for_segments,
        highway_traffic::{CONNECTION, STARTER},
        observe_unit_ranges, read_state,
        wind::set_wind_direction,
    },
    region_write::{
        PYRAMID_LEVELS, REGION_FIELD_PX, TILE_BYTES, TILES_PER_REGION, authored_heightmap_entries,
    },
};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;

pub const CONTRACT: &str = "openscp.retail-region/2026-12-19-r2";
pub const RETAIL_REGION_SIZES: [u32; 5] = [2048, 4096, 8192, 16384, 32768];
pub const RETAIL_CITY_METERS: u32 = 2048;
pub const MAX_RETAIL_CITIES: usize = 16;

const TEMPLATE: &str = "OpenSCPHalfCoast";
const REGION_NUMERIC_ID: &str = "1840525230";
const DONOR_REGION: u32 = 0xc2a9_c48f;
const DONOR_REGION_NUMERIC_ID: &str = "257369091";
const DONOR_CITY: u32 = 0xc815_6be2;
const DONOR_META_GROUP: u32 = 0xdacb_5a49;

const PROP: u32 = 0x00b1_b104;
const F0: u32 = 0x03e4_21f0;
const ED: u32 = 0x03e4_21ed;
const ENV: u32 = 0x494f_8678;
const CITY_LIST: u32 = 0x2b9c_480c;
const META: u32 = 0x4529_f96f;
const BINDINGS: u32 = 0x95f4_aef0;
const ROUTES: u32 = 0xf9b1_9bd3;
const WATER_BOUNDS_INSTANCE: u32 = 0x6e74_1c4c;
const HEIGHT_MIN_MAX_PROP: u32 = 0xc739_4cf1;
const REGION_VISIBLE_SIZE_PROP: u32 = 0x5e3d_16df;
const SEA_PROPERTY: u32 = 0x0e16_be1a;

const CITY_HALF: f32 = 1024.0;
const CITY_F0_SIDE: usize = 256;
const CITY_ECO_SIDE: usize = 128;
const FULL_RESOURCE: i32 = 65_534;
const PARTNER_CITY_BIN: u32 = 0x29bf_e583;

/// The 9 official retail inter-city Trade Connection Controller channels
/// `(region_tcc_entry_id, city_tcc_entry_id, routes_cluster_tag)` verified across all 15
/// shipped `SimCityDataEP1.package` regions (`CapeTrinity`, `CaspianLake`, `LittleGorge`, etc.).
const TRADE_CHANNELS: [(u32, u32, u32); 9] = [
    (0x9822_2e3c, 0x4109_a3cd, 0xb111_1112),
    (0x9822_2e3f, 0x4109_a3ce, 0xb222_2222),
    (0x9822_2e3e, 0x4109_a3cf, 0xb333_3332),
    (0x9822_2e39, 0x4109_a3c8, 0xb444_4442),
    (0x9822_2e38, 0x4109_a3c9, 0xb555_5552),
    (0x9822_2e3b, 0x4109_a3ca, 0xb666_6662),
    (0x9822_2e3a, 0x4109_a3cb, 0xb777_7772),
    (0x9822_2e35, 0x4109_a3c4, 0xb888_8882),
    (0x9822_2e34, 0x4109_a3c5, 0xb999_9992),
];

const RATING_FIELDS: [(&str, u32, u64, u64); 5] = [
    ("wind", 0x5b9d_b0f3, 106, 220),
    ("water", 0x0f92_dc56, 3_276_800, 4_869_018),
    ("coal", 0xd779_c976, 313_064, 595_666),
    ("rawOre", 0xd74a_f22b, 322_837, 539_529),
    ("crudeOil", 0x76d1_0ff2, 288_183, 462_524),
];

#[derive(Debug, Clone)]
pub struct CitySpec {
    pub uid: u32,
    pub x: f32,
    pub y: f32,
    pub name_zh: String,
    pub name_en: String,
    pub wind_angle_deg: Option<f64>,
}

pub struct RegionSpec<'a> {
    pub side_meters: u32,
    pub sea_level: f32,
    pub raw_per_meter: f64,
    pub air: bool,
    pub heights: &'a [u16],
    pub resources: &'a BTreeMap<u32, Vec<i32>>,
    pub routes: &'a [Route],
    pub region_labels: [String; 4],
    pub cities: &'a [CitySpec],
    /// Generated 350x245 city Zoom PNGs keyed by city uid. Empty keeps legacy
    /// packages without Zoom rows; the editor build supplies every city.
    pub city_zooms: &'a [(u32, Vec<u8>)],
}

#[derive(Debug, Clone, Copy)]
struct TradeEdge {
    a: usize,
    b: usize,
    channel: usize,
}

#[derive(Debug, Clone)]
struct CityPortalGeometry {
    center_z: f32,
    road_portal: [f32; 3],
    rail_portal: Option<[f32; 3]>,
    boat_portal: Option<[f32; 3]>,
    /// `(marker_in_reg, connection_reg, starter_reg, outward_tangent_xy)`
    highway_crossings: Vec<([f32; 3], [f32; 3], [f32; 3], [f32; 2])>,
}

fn id(type_id: u32, group: u32, instance: u32) -> ResourceId {
    ResourceId {
        type_id,
        group,
        instance,
    }
}

fn key_val(resource: ResourceId) -> Value {
    Value::Key(Key {
        type_id: resource.type_id,
        group: resource.group,
        instance: resource.instance,
    })
}

fn region_group() -> u32 {
    fnv1_lower(REGION_NUMERIC_ID)
}

fn catalog_group() -> u32 {
    fnv1_lower("openscp_halfcoast_template_resources")
}

pub fn city_env_group(uid: u32) -> u32 {
    if uid == 1026 {
        fnv1_lower("openscp_halfcoast_city_environment")
    } else {
        fnv1_lower(&format!("openscp_halfcoast_city_{uid}_environment"))
    }
}

pub(crate) fn city_boot_instance(index: usize, uid: u32) -> u32 {
    if index == 0 && uid == 1026 {
        0x031b_db87
    } else {
        fnv1_lower(&format!("openscp_halfcoast_city_{uid}_bootstrap"))
    }
}

fn city_list_id(region_name: &str) -> ResourceId {
    id(
        PROP,
        fnv1_lower(&format!("00000000_citylist_{region_name}")) | 0x8000_0000,
        CITY_LIST,
    )
}

fn read(package: &Package, resource: ResourceId) -> Result<Vec<u8>, String> {
    let entry = package
        .entry(resource)
        .ok_or_else(|| format!("Missing donor resource {resource:?}"))?;
    package.read(entry).map_err(|e| e.to_string())
}

fn props_at(package: &Package, resource: ResourceId) -> Result<PropertyFile, String> {
    PropertyFile::parse(&read(package, resource)?).map_err(|e| e.to_string())
}

fn set_prop(props: &mut PropertyFile, field: u32, kind: Kind) -> Result<(), String> {
    let item = props
        .values
        .iter_mut()
        .find(|p| p.hash == field)
        .ok_or_else(|| format!("Missing donor property {field:08X}"))?;
    item.kind = kind;
    Ok(())
}

fn push_prop(
    entries: &mut Vec<OverlayEntry>,
    resource: ResourceId,
    props: &PropertyFile,
) -> Result<(), String> {
    let bytes = props.encode_canonical().map_err(|e| e.to_string())?;
    let decoded = PropertyFile::parse(&bytes).map_err(|e| e.to_string())?;
    if decoded.values != props.values {
        return Err(format!("Property encoding changed values for {resource:?}"));
    }
    entries.push(OverlayEntry::new(resource, bytes));
    Ok(())
}

fn remap_property_keys(props: &mut PropertyFile, groups: &[(u32, u32)]) {
    for prop in &mut props.values {
        let values = match &mut prop.kind {
            Kind::Scalar(value) => std::slice::from_mut(value),
            Kind::Array(values) => values,
            Kind::Empty => continue,
        };
        for value in values {
            if let Value::Key(key) = value
                && let Some((_, target)) = groups.iter().find(|(source, _)| *source == key.group)
            {
                key.group = *target;
            }
        }
    }
}

pub(crate) fn unpack_gz(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(128 * 1024 * 1024 + 1)
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    if out.len() > 128 * 1024 * 1024 {
        return Err("Bootstrap exceeds decompression limit".into());
    }
    Ok(out)
}

pub(crate) fn gzip_deterministic(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut buffer = vec![0u8; zlib_rs::compress_bound(bytes.len())];
    let (compressed, status) = zlib_rs::compress_slice(
        &mut buffer,
        bytes,
        zlib_rs::DeflateConfig::best_compression(),
    );
    if compressed.len() < 6 {
        return Err(format!("zlib compression failed {status:?}"));
    }
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 2, 255];
    out.extend_from_slice(&compressed[2..compressed.len() - 4]);
    out.extend(zlib_rs::crc32::crc32(0, bytes).to_le_bytes());
    out.extend((bytes.len() as u32).to_le_bytes());
    Ok(out)
}

fn be_u32(bytes: &[u8], offset: usize) -> Result<u32, String> {
    Ok(u32::from_be_bytes(
        bytes
            .get(offset..offset + 4)
            .ok_or("Truncated bootstrap record")?
            .try_into()
            .unwrap(),
    ))
}

fn append_be(out: &mut Vec<u8>, words: impl IntoIterator<Item = u32>) {
    for w in words {
        out.extend_from_slice(&w.to_be_bytes());
    }
}

/// Build conflict-free 9-channel inter-city trade pairings for `N` cities (`0..=16`).
/// - For `2 <= N <= 10`: 1-factorization of $K_N$ connects every pair of cities directly (`<= 9` channels).
/// - For `11 <= N <= 16`: Euclidean MST + shortest-distance greedy augmentation assigns up to 9
///   direct neighbor trade channels per city while guaranteeing full regional connectivity.
fn build_trade_graph(cities: &[CitySpec]) -> Vec<TradeEdge> {
    let n = cities.len();
    if n <= 1 {
        return Vec::new();
    }
    if n <= 10 {
        let m = n + (n % 2); // even 2..=10, so m - 1 <= 9 channels!
        let ring = m - 1;
        let mut edges = Vec::new();
        for round in 0..ring {
            let mut pairs = vec![(round, m - 1)];
            for k in 1..(m / 2) {
                let u = (round + k) % ring;
                let v = (round + ring - k) % ring;
                pairs.push((u, v));
            }
            for (u, v) in pairs {
                if u < n && v < n {
                    let (a, b) = if u < v { (u, v) } else { (v, u) };
                    edges.push(TradeEdge {
                        a,
                        b,
                        channel: round,
                    });
                }
            }
        }
        edges.sort_by_key(|e| (e.a, e.b));
        return edges;
    }

    let dist2 = |i: usize, j: usize| -> f64 {
        let dx = f64::from(cities[i].x) - f64::from(cities[j].x);
        let dy = f64::from(cities[i].y) - f64::from(cities[j].y);
        dx * dx + dy * dy
    };

    // Prim's MST in 2D Euclidean space (max degree <= 5, always fits inside 9 channels).
    let mut in_tree = vec![false; n];
    in_tree[0] = true;
    let mut mst_pairs = HashSet::new();
    let mut ordered_candidates = Vec::new();
    for _ in 1..n {
        let mut best: Option<(f64, usize, usize)> = None;
        for i in 0..n {
            if !in_tree[i] {
                continue;
            }
            for j in 0..n {
                if in_tree[j] {
                    continue;
                }
                let d2 = dist2(i, j);
                if best.is_none_or(|(bd, _, _)| d2 < bd) {
                    best = Some((d2, i.min(j), i.max(j)));
                }
            }
        }
        let (_, a, b) = best.unwrap();
        in_tree[a] = true;
        in_tree[b] = true;
        mst_pairs.insert((a, b));
        ordered_candidates.push((a, b));
    }
    let mut rest = Vec::new();
    for a in 0..n {
        for b in (a + 1)..n {
            if !mst_pairs.contains(&(a, b)) {
                rest.push((dist2(a, b), a, b));
            }
        }
    }
    rest.sort_by(|x, y| x.0.total_cmp(&y.0));
    for (_, a, b) in rest {
        ordered_candidates.push((a, b));
    }

    let mut free_mask = vec![0x01ff_u16; n];
    let mut edges = Vec::new();
    for (a, b) in ordered_candidates {
        let avail = free_mask[a] & free_mask[b];
        if avail != 0 {
            let ch = avail.trailing_zeros() as usize;
            free_mask[a] &= !(1 << ch);
            free_mask[b] &= !(1 << ch);
            edges.push(TradeEdge { a, b, channel: ch });
        }
    }
    edges.sort_by_key(|e| (e.a, e.b));
    edges
}

fn build_forest_ed_tiles(
    forest_field: &[i32],
    eco_side: usize,
) -> Result<HashMap<u32, Vec<u8>>, String> {
    const FIELD: usize = 2048;
    if eco_side == 0
        || eco_side > FIELD
        || forest_field.len() != eco_side * eco_side
        || forest_field
            .iter()
            .any(|v| !(0..=FULL_RESOURCE).contains(v))
    {
        return Err("mapEditor.invalidForestField".into());
    }
    let mut field = vec![0u8; FIELD * FIELD];
    let start = (FIELD - eco_side) / 2;
    for (i, &value) in forest_field.iter().enumerate() {
        field[(start + i / eco_side) * FIELD + start + i % eco_side] =
            ((i64::from(value) * 255 + 32767) / i64::from(FULL_RESOURCE)) as u8;
    }
    let mut tiles = HashMap::new();
    let mut width = FIELD;
    for mip in 0..5u32 {
        for (y, row) in SHARED_ED_GRID.iter().take(width / 128).enumerate() {
            for (x, &base) in row.iter().take(width / 128).enumerate() {
                let mut tile = Vec::with_capacity(128 * 128);
                for py in (y * 128)..((y + 1) * 128) {
                    let s = py * width + x * 128;
                    tile.extend_from_slice(&field[s..s + 128]);
                }
                tiles.insert(base ^ mip, tile);
            }
        }
        if mip < 4 {
            let half = width / 2;
            field = (0..half * half)
                .map(|i| {
                    let p = (i / half * width + i % half) * 2;
                    ([p, p + 1, p + width, p + width + 1]
                        .into_iter()
                        .map(|k| u16::from(field[k]))
                        .sum::<u16>()
                        / 4) as u8
                })
                .collect();
            width = half;
        }
    }
    Ok(tiles)
}

fn water_bounds_from_f0<'a>(tiles: &HashMap<u32, &'a [u8]>) -> Result<Vec<Value>, String> {
    let mut bounds = Vec::with_capacity(TILES_PER_REGION);
    for mip in 0..PYRAMID_LEVELS {
        let side = SHARED_TILE_GRID.len() >> mip;
        for row in &SHARED_TILE_GRID[..side] {
            for &tile_id in &row[..side] {
                let instance = tile_id ^ mip as u32;
                let tile = tiles
                    .get(&instance)
                    .copied()
                    .ok_or_else(|| format!("Missing regional F0 tile {instance:08X}"))?;
                if tile.len() != TILE_BYTES {
                    return Err(format!("Invalid F0 tile length for {instance:08X}"));
                }
                let (min, max) =
                    tile[20..]
                        .chunks_exact(2)
                        .fold((u16::MAX, u16::MIN), |(lo, hi), raw| {
                            let v = u16::from_le_bytes([raw[0], raw[1]]);
                            (lo.min(v), hi.max(v))
                        });
                bounds.push(Value::Vector2([
                    f32::from(min) / f32::from(u16::MAX),
                    f32::from(max) / f32::from(u16::MAX),
                ]));
            }
        }
    }
    Ok(bounds)
}

fn sample_world_z(spec: &RegionSpec<'_>, width: usize, x: f32, y: f32) -> f32 {
    let side_m = f64::from(spec.side_meters);
    let gx = ((f64::from(x) / side_m + 0.5) * width as f64).clamp(0.0, (width - 1) as f64);
    let gy = ((f64::from(y) / side_m + 0.5) * width as f64).clamp(0.0, (width - 1) as f64);
    let (ix, iy) = (gx.floor() as usize, gy.floor() as usize);
    let at = |cx: usize, cy: usize| {
        f64::from(spec.heights[cy.min(width - 1) * width + cx.min(width - 1)]) / spec.raw_per_meter
            - 1024.0
    };
    let (tx, ty) = (gx - ix as f64, gy - iy as f64);
    (((at(ix, iy) * (1.0 - tx) + at(ix + 1, iy) * tx) * (1.0 - ty))
        + ((at(ix, iy + 1) * (1.0 - tx) + at(ix + 1, iy + 1) * tx) * ty)) as f32
}

fn inside_box(cx: f32, cy: f32, half: f32, p: [f32; 3]) -> bool {
    (p[0] - cx).abs() <= half && (p[1] - cy).abs() <= half
}

fn box_border_dist(cx: f32, cy: f32, half: f32, p: [f32; 3]) -> f32 {
    let lx = (p[0] - cx).abs();
    let ly = (p[1] - cy).abs();
    let dx = if ly <= half + 64.0 {
        (lx - half).abs()
    } else {
        (lx - half).max(0.0).hypot((ly - half).max(0.0))
    };
    let dy = if lx <= half + 64.0 {
        (ly - half).abs()
    } else {
        (lx - half).max(0.0).hypot((ly - half).max(0.0))
    };
    dx.min(dy)
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + t * (b[0] - a[0]),
        a[1] + t * (b[1] - a[1]),
        a[2] + t * (b[2] - a[2]),
    ]
}

/// Walk `dist` metres along `verts` starting from `(seg_idx, t_on_seg)` either forward (`dir = +1`)
/// or backward (`dir = -1`), stopping at the authored endpoint.
fn walk_polyline(
    verts: &[[f32; 3]],
    seg_idx: usize,
    t_on_seg: f32,
    dir: i32,
    mut remaining: f32,
) -> ([f32; 3], [f32; 2]) {
    let mut cur = lerp3(verts[seg_idx], verts[seg_idx + 1], t_on_seg);
    let mut last_dir = [1.0f32, 0.0];
    if dir >= 0 {
        for pair in verts[seg_idx..].windows(2).enumerate() {
            let (off, seg) = pair;
            let start = if off == 0 { cur } else { seg[0] };
            let end = seg[1];
            let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
            let d = dx.hypot(dy);
            if d > 1e-4 {
                last_dir = [dx / d, dy / d];
            }
            if remaining <= d && d > 1e-4 {
                let u = remaining / d;
                return (lerp3(start, end, u), last_dir);
            }
            remaining -= d;
            cur = end;
        }
    } else {
        for idx in (0..=seg_idx).rev() {
            let start = if idx == seg_idx { cur } else { verts[idx + 1] };
            let end = verts[idx];
            let (dx, dy) = (end[0] - start[0], end[1] - start[1]);
            let d = dx.hypot(dy);
            if d > 1e-4 {
                last_dir = [dx / d, dy / d];
            }
            if remaining <= d && d > 1e-4 {
                let u = remaining / d;
                return (lerp3(start, end, u), last_dir);
            }
            remaining -= d;
            cur = end;
        }
    }
    (cur, last_dir)
}

/// Find every parameter `(seg_idx, t, inward_dir)` where `verts` crosses or terminates at
/// `City`'s `[-half, +half]^2` perimeter (`inward_dir = +1` means increasing vertex index enters
/// the box; `inward_dir = -1` means decreasing vertex index enters the box).
fn find_box_crossings(cx: f32, cy: f32, half: f32, verts: &[[f32; 3]]) -> Vec<(usize, f32, i32)> {
    let mut hits: Vec<(usize, f32, i32, [f32; 3])> = Vec::new();
    let push_unique =
        |hits: &mut Vec<(usize, f32, i32, [f32; 3])>, s: usize, t: f32, dir: i32, p: [f32; 3]| {
            if hits
                .iter()
                .all(|(_, _, _, q)| (p[0] - q[0]).hypot(p[1] - q[1]) > 16.0)
            {
                hits.push((s, t, dir, p));
            }
        };

    for (s, pair) in verts.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let mut seg_ts = Vec::new();
        if dx.abs() > 1e-5 {
            for bx in [cx - half, cx + half] {
                let t = (bx - a[0]) / dx;
                if (0.0..=1.0).contains(&t) {
                    let y = a[1] + t * dy;
                    if (y - cy).abs() <= half + 1.0 {
                        let normal_out_x = if bx > cx { 1.0 } else { -1.0 };
                        let dir = if dx * normal_out_x < 0.0 { 1 } else { -1 };
                        seg_ts.push((t, dir));
                    }
                }
            }
        }
        if dy.abs() > 1e-5 {
            for by in [cy - half, cy + half] {
                let t = (by - a[1]) / dy;
                if (0.0..=1.0).contains(&t) {
                    let x = a[0] + t * dx;
                    if (x - cx).abs() <= half + 1.0 {
                        let normal_out_y = if by > cy { 1.0 } else { -1.0 };
                        let dir = if dy * normal_out_y < 0.0 { 1 } else { -1 };
                        seg_ts.push((t, dir));
                    }
                }
            }
        }
        seg_ts.sort_by(|x, y| x.0.total_cmp(&y.0));
        for (t, dir) in seg_ts {
            push_unique(&mut hits, s, t, dir, lerp3(a, b, t));
        }
    }

    // Also accept open polyline endpoints authored within 64 m of the CityBox perimeter.
    if verts.len() >= 2 {
        let first = verts[0];
        if box_border_dist(cx, cy, half, first) <= 64.0 && inside_box(cx, cy, half + 64.0, verts[1])
        {
            push_unique(&mut hits, 0, 0.0, 1, first);
        }
        let last_idx = verts.len() - 1;
        let last = verts[last_idx];
        if box_border_dist(cx, cy, half, last) <= 64.0
            && inside_box(cx, cy, half + 64.0, verts[last_idx - 1])
        {
            push_unique(&mut hits, last_idx - 1, 1.0, -1, last);
        }
    }
    hits.into_iter().map(|(s, t, d, _)| (s, t, d)).collect()
}

/// Use a real crossing when the highway continues outside a city. At an
/// authored terminal, walk back along the existing road and face outwards.
fn highway_controls(verts:&[[f32;3]], seg:usize,t:f32,inward:i32) -> ([f32;3],[f32;3],[f32;2]) {
    let (outside,tangent)=walk_polyline(verts,seg,t,-inward,272.);
    let border=lerp3(verts[seg],verts[seg+1],t);
    if (outside[0]-border[0]).hypot(outside[1]-border[1])>=160. {
        return (walk_polyline(verts,seg,t,-inward,142.).0,outside,tangent);
    }
    let (start,dir)=walk_polyline(verts,seg,t,inward,272.);
    (walk_polyline(verts,seg,t,inward,142.).0,start,[-dir[0],-dir[1]])
}

fn solve_city_portals(
    spec: &RegionSpec<'_>,
    width: usize,
    routes: &[Route],
    city: &CitySpec,
) -> CityPortalGeometry {
    let center_z = sample_world_z(spec, width, city.x, city.y).max(spec.sea_level);
    let mut road_portal = None;
    let mut highway_crossings = Vec::new();

    for route in routes
        .iter()
        .filter(|r| is_highway_entry(r.entry_id) && r.vertices.len() >= 2)
    {
        for (seg_idx, t, inward_dir) in
            find_box_crossings(city.x, city.y, CITY_HALF, &route.vertices)
        {
            let (p64, _) = walk_polyline(&route.vertices, seg_idx, t, inward_dir, 64.0);
            let (p80, _) = walk_polyline(&route.vertices, seg_idx, t, inward_dir, 80.0);
            let (p_conn, p_start, out_tan) =
                highway_controls(&route.vertices,seg_idx,t,inward_dir);
            if road_portal.is_none() {
                road_portal = Some(p64);
            }
            if highway_crossings.iter().all(
                |(m, _, _, _): &([f32; 3], [f32; 3], [f32; 3], [f32; 2])| {
                    (m[0] - p80[0]).hypot(m[1] - p80[1]) > 12.0
                },
            ) {
                highway_crossings.push((p80, p_conn, p_start, out_tan));
            }
        }
    }

    if road_portal.is_none() {
        road_portal = routes.iter()
            .filter(|route| route.entry_id == crate::interchange::CITY_ROAD)
            .filter_map(|route| route.vertices.last().copied())
            .find(|point| inside_box(city.x, city.y, CITY_HALF, *point));
    }
    // Fallback if a highway passes near/inside the box without crossing the perimeter.
    let road_portal = road_portal.unwrap_or_else(|| {
        routes
            .iter()
            .filter(|r| is_highway_entry(r.entry_id))
            .flat_map(|r| r.vertices.iter().copied())
            .min_by(|a, b| {
                (a[0] - city.x)
                    .hypot(a[1] - city.y)
                    .total_cmp(&(b[0] - city.x).hypot(b[1] - city.y))
            })
            .unwrap_or([
                city.x + CITY_HALF - 64.0,
                city.y,
                sample_world_z(spec, width, city.x + CITY_HALF - 64.0, city.y)
                    .max(spec.sea_level + 2.5),
            ])
    });

    let mut rail_portal = None;
    for route in routes
        .iter()
        .filter(|r| is_rail_entry(r.entry_id) && r.vertices.len() >= 2)
    {
        let crossings = find_box_crossings(city.x, city.y, CITY_HALF, &route.vertices);
        if let Some(&(seg_idx, t, inward_dir)) = crossings.first() {
            rail_portal =
                Some(walk_polyline(&route.vertices, seg_idx, t, inward_dir, 64.0).0);
            break;
        }
        if let Some(&inside) = route
            .vertices
            .iter()
            .find(|&&v| inside_box(city.x, city.y, CITY_HALF + 32.0, v))
        {
            rail_portal = Some(inside);
            break;
        }
    }

    let mut boat_portal = None;
    for route in routes
        .iter()
        .filter(|r| [SHIPPING_MAIN, SHIPPING_SHORE].contains(&r.entry_id) && r.vertices.len() >= 2)
    {
        let crossings = find_box_crossings(city.x, city.y, CITY_HALF, &route.vertices);
        if let Some(&(seg_idx, t, inward_dir)) = crossings.first() {
            boat_portal =
                Some(walk_polyline(&route.vertices, seg_idx, t, inward_dir, 0.0).0);
            break;
        }
        if let Some(&near) = route
            .vertices
            .iter()
            .find(|&&v| inside_box(city.x, city.y, CITY_HALF + 256.0, v))
        {
            boat_portal = Some(near);
            break;
        }
    }

    CityPortalGeometry {
        center_z,
        road_portal,
        rail_portal,
        boat_portal,
        highway_crossings,
    }
}

struct ClonedUnit {
    donor_slot: u32,
    donor_entry: u32,
    entry_id: u32,
    uid: u32,
    position: [f32; 3],
    has_position: bool,
    rotation: Option<[f32; 9]>,
    bin_overrides: Vec<(u32, u32)>,
    connections: Vec<u32>,
}

fn serialize_bootstrap(
    donor_raw: &[u8],
    environment: u32,
    script_version_override: Option<u32>,
    maps: &[(u32, Vec<i32>)],
    units: &[ClonedUnit],
    next_uid_after: u32,
    paths: &[u8],
) -> Result<Vec<u8>, String> {
    let mut donor_ranges = Vec::new();
    let (donor_state, end_pos) =
        observe_unit_ranges(donor_raw, |eid, range| donor_ranges.push((eid, range)))
            .map_err(|e| format!("Donor parse failed: {e}"))?;
    if donor_state.version != 17 {
        return Err("Expected v17 bootstrap donor".into());
    }
    let addons = be_u32(donor_raw, 12)? as usize;
    let env_at = 16 + 8 * addons;
    let unk_n = be_u32(donor_raw, env_at + 4)? as usize;
    let uid_at = env_at + 12 + 8 * unk_n;
    let maps_at = uid_at + 8;

    let mut out = donor_raw[..maps_at].to_vec();
    if let Some(script_ver) = script_version_override {
        out[8..12].copy_from_slice(&script_ver.to_be_bytes());
    }
    out[env_at..env_at + 4].copy_from_slice(&environment.to_be_bytes());
    out[uid_at..uid_at + 4].copy_from_slice(&next_uid_after.to_be_bytes());
    out[uid_at + 4..uid_at + 8].copy_from_slice(&0u32.to_be_bytes());

    append_be(&mut out, [maps.len() as u32, 4]);
    for (map_id, values) in maps {
        append_be(&mut out, [*map_id, values.len() as u32]);
        append_be(&mut out, values.iter().map(|&v| v as u32));
        let sum: i64 = values.iter().map(|&v| i64::from(v)).sum();
        out.extend_from_slice(&sum.to_be_bytes());
    }

    append_be(&mut out, [units.len() as u32, units.len() as u32, 13]);
    for (slot_idx, u) in units.iter().enumerate() {
        let (_, range) = donor_ranges
            .iter()
            .find(|(eid, r)| {
                *eid == u.donor_entry && be_u32(donor_raw, r.start).ok() == Some(u.donor_slot)
            })
            .ok_or_else(|| {
                format!(
                    "Missing donor unit record slot={} entry={:08X}",
                    u.donor_slot, u.donor_entry
                )
            })?;
        let rec = &donor_raw[range.clone()];
        let flags = u16::from_be_bytes(rec[28..30].try_into().unwrap());
        let scale_end = 30 + if flags & 1 != 0 { 4 } else { 0 };
        let transform_end = scale_end + if flags & 2 != 0 { 36 } else { 0 };
        let old_pos_end = transform_end + if flags & 4 != 0 { 12 } else { 0 };
        let bins_count = be_u32(rec, old_pos_end + 16)? as usize;
        let bins_start = old_pos_end + 20;
        let conns_at = bins_start + bins_count * 8;

        let uv_x = (u.position[0] + CITY_HALF) / (2.0 * CITY_HALF);
        let uv_y = (u.position[1] + CITY_HALF) / (2.0 * CITY_HALF);
        append_be(
            &mut out,
            [
                slot_idx as u32,
                u.entry_id,
                u.uid,
                be_u32(rec, 12)?,
                be_u32(rec, 16)?,
                uv_x.to_bits(),
                uv_y.to_bits(),
            ],
        );

        let pos_bit = if u.has_position { 4u16 } else { 0u16 };
        if let Some(rot) = u.rotation {
            let new_flags = (flags & !4) | 2 | pos_bit;
            out.extend_from_slice(&new_flags.to_be_bytes());
            out.extend_from_slice(&rec[30..scale_end]);
            append_be(&mut out, rot.map(f32::to_bits));
        } else {
            let new_flags = (flags & !4) | pos_bit;
            out.extend_from_slice(&new_flags.to_be_bytes());
            out.extend_from_slice(&rec[30..transform_end]);
        }
        if u.has_position {
            append_be(&mut out, u.position.map(f32::to_bits));
        }

        out.extend_from_slice(&rec[old_pos_end..bins_start]);
        let mut bins_bytes = rec[bins_start..conns_at].to_vec();
        for &(target_bin, new_val) in &u.bin_overrides {
            for chunk in bins_bytes.chunks_exact_mut(8) {
                if u32::from_be_bytes(chunk[..4].try_into().unwrap()) == target_bin {
                    chunk[4..8].copy_from_slice(&new_val.to_be_bytes());
                }
            }
        }
        out.extend_from_slice(&bins_bytes);
        append_be(&mut out, [u.connections.len() as u32]);
        append_be(&mut out, u.connections.iter().copied());
    }

    out.extend_from_slice(paths);
    out.extend_from_slice(&donor_raw[end_pos..]);

    let check = read_state(&out).map_err(|e| format!("Bootstrap readback failed: {e}"))?;
    for (field, expected, actual) in [
        ("environment", environment as usize, check.environment as usize),
        ("units", units.len(), check.units.len()),
        ("count", maps.len(), check.maps.len()),
    ] {
        if actual != expected {
            return Err(format!("Multi-city bootstrap readback mismatch [{field}] expected={expected} actual={actual}"));
        }
    }
    Ok(out)
}

fn crop_city_f0(heights: &[u16], map_width: usize, side_meters: u32, city: &CitySpec) -> Vec<u16> {
    let half_m = f64::from(side_meters) / 2.0;
    let bx = ((f64::from(city.x) - f64::from(CITY_HALF) + half_m) / 8.0).round() as isize;
    let by = ((f64::from(city.y) - f64::from(CITY_HALF) + half_m) / 8.0).round() as isize;
    let mut out = Vec::with_capacity(CITY_F0_SIDE * CITY_F0_SIDE);
    for y in 0..CITY_F0_SIDE as isize {
        let sy = (by + y).clamp(0, map_width as isize - 1) as usize;
        for x in 0..CITY_F0_SIDE as isize {
            let sx = (bx + x).clamp(0, map_width as isize - 1) as usize;
            out.push(heights[sy * map_width + sx]);
        }
    }
    out
}

fn crop_city_eco(values: &[i32], map_eco: usize, side_meters: u32, city: &CitySpec) -> Vec<i32> {
    let half_m = f64::from(side_meters) / 2.0;
    let ex0 = ((f64::from(city.x) - f64::from(CITY_HALF) + half_m) / 16.0).round() as isize;
    let ey0 = ((f64::from(city.y) - f64::from(CITY_HALF) + half_m) / 16.0).round() as isize;
    let mut out = Vec::with_capacity(CITY_ECO_SIDE * CITY_ECO_SIDE);
    for y in 0..CITY_ECO_SIDE as isize {
        let sy = (ey0 + y).clamp(0, map_eco as isize - 1) as usize;
        for x in 0..CITY_ECO_SIDE as isize {
            let sx = (ex0 + x).clamp(0, map_eco as isize - 1) as usize;
            out.push(values[sy * map_eco + sx]);
        }
    }
    out
}

fn rating_score(values: &[i32], low: u64, high: u64) -> u8 {
    let total = values.iter().map(|&x| x.max(0) as u64).sum::<u64>() * 100;
    let n = values.len() as u64;
    if total == 0 {
        0
    } else if total <= low * n {
        1
    } else if total <= high * n {
        2
    } else {
        3
    }
}

fn buildable_percentage(city_heights: &[u16], sea_raw: i32) -> u8 {
    let dry = city_heights
        .iter()
        .filter(|&&h| i32::from(h) >= sea_raw)
        .count();
    ((dry * 100 + (CITY_F0_SIDE * CITY_F0_SIDE / 2)) / (CITY_F0_SIDE * CITY_F0_SIDE)).clamp(5, 100)
        as u8
}

fn validate_spec(spec: &RegionSpec<'_>) -> Result<(usize, usize), String> {
    if !RETAIL_REGION_SIZES.contains(&spec.side_meters) {
        return Err("mapEditor.unsupportedRegionSize".into());
    }
    if spec.cities.is_empty() {
        return Err("mapEditor.cityRequired".into());
    }
    if spec.cities.len() > MAX_RETAIL_CITIES {
        return Err("mapEditor.tooManyCities".into());
    }
    if !spec.sea_level.is_finite() || !spec.raw_per_meter.is_finite() || spec.raw_per_meter <= 0.0 {
        return Err("mapEditor.invalidDraft".into());
    }
    let width = (spec.side_meters / 8) as usize;
    let eco = (spec.side_meters / 16) as usize;
    if spec.heights.len() != width * width {
        return Err("mapEditor.invalidDraft".into());
    }
    let half = spec.side_meters as f32 / 2.0;
    let mut seen_uids = HashSet::new();
    for (i, a) in spec.cities.iter().enumerate() {
        if a.uid < 1026
            || !seen_uids.insert(a.uid)
            || !a.x.is_finite()
            || !a.y.is_finite()
            || a.x.abs() + CITY_HALF > half + 1e-3
            || a.y.abs() + CITY_HALF > half + 1e-3
        {
            return Err("mapEditor.invalidCity".into());
        }
        for b in &spec.cities[i + 1..] {
            if (a.x - b.x).abs() + 1e-3 < RETAIL_CITY_METERS as f32
                && (a.y - b.y).abs() + 1e-3 < RETAIL_CITY_METERS as f32
            {
                return Err("mapEditor.cityOverlap".into());
            }
        }
    }
    if !spec
        .routes
        .iter()
        .any(|r| is_highway_entry(r.entry_id) && r.vertices.len() >= 2)
    {
        return Err("mapEditor.highwayRequired".into());
    }
    Ok((width, eco))
}

pub fn build(sources: &RetailSources<'_>, spec: &RegionSpec<'_>) -> Result<Build, String> {
    let (width, map_eco) = validate_spec(spec)?;
    if sources
        .game
        .entry(id(PROP, 0x40e1_c400, HIGHWAY_GROUND))
        .is_none()
    {
        return Err("Highway PathEntry missing".into());
    }

    let routes = spec.routes;

    let mut entries = Vec::new();

    // 1. CityList (0x2B9C480C) with all N cities.
    let donor_table_id = city_list_id(DONOR_REGION_NUMERIC_ID);
    let mut table = props_at(sources.terrain, donor_table_id)?;
    let donor_row = table
        .get(0x16b7_b1ef)
        .and_then(|p| p.array())
        .and_then(|rows| rows.iter().position(|v| *v == Value::UInt32(DONOR_CITY)))
        .ok_or("Cape Trinity city table is missing the template city")?;
    let target_table_id = city_list_id(REGION_NUMERIC_ID);

    for field in [
        0x0543_bc96,
        0x16b7_b1ef,
        0x9f2f_9b65,
        0xc0b1_3e7e,
        0xf01d_e4b1,
    ] {
        let sample = table
            .get(field)
            .and_then(|p| p.array())
            .and_then(|rows| rows.get(donor_row))
            .ok_or_else(|| format!("CityList column {field:08X} is incomplete"))?
            .clone();
        let col: Vec<Value> = spec
            .cities
            .iter()
            .map(|c| match field {
                0x0543_bc96 => Value::String8(c.uid.to_string()),
                0x16b7_b1ef => Value::UInt32(city_env_group(c.uid)),
                0xf01d_e4b1 => Value::Vector2([c.x, c.y]),
                _ => sample.clone(),
            })
            .collect();
        set_prop(&mut table, field, Kind::Array(col))?;
    }
    push_prop(&mut entries, target_table_id, &table)?;

    // 2. Regional properties (including regionVisibleSize = side_meters.clamp(4096, 32768) and sea_level).
    let first_city_env = city_env_group(spec.cities[0].uid);
    let base_groups = [
        (DONOR_REGION, region_group()),
        (DONOR_CITY, first_city_env),
        (donor_table_id.group, target_table_id.group),
    ];
    let visible_size = (spec.side_meters as i32).clamp(4096, 32768);
    for entry in sources.terrain.entries().iter().filter(|e| {
        e.id.type_id == PROP && e.id.group == DONOR_REGION && e.id.instance != WATER_BOUNDS_INSTANCE
    }) {
        let mut props = props_at(sources.terrain, entry.id)?;
        remap_property_keys(&mut props, &base_groups);
        if entry.id.instance == 0x51e7_a18d {
            set_prop(
                &mut props,
                0x4ee9_7f5b,
                Kind::Scalar(Value::String8(REGION_NUMERIC_ID.into())),
            )?;
            if props.get(REGION_VISIBLE_SIZE_PROP).is_some() {
                set_prop(
                    &mut props,
                    REGION_VISIBLE_SIZE_PROP,
                    Kind::Scalar(Value::Int32(visible_size)),
                )?;
            }
            if props.get(SEA_PROPERTY).is_some() {
                set_prop(
                    &mut props,
                    SEA_PROPERTY,
                    Kind::Scalar(Value::Float(spec.sea_level)),
                )?;
            }
        }
        for field in [
            0x02a9_07b5,
            0x02a9_07b6,
            0x03a2_3f97,
            0x03dd_8e59,
            0x03dd_8e5a,
        ] {
            if props.get(0x0dba_3a9c).is_some() && props.get(field).is_some() {
                set_prop(&mut props, field, Kind::Array(Vec::new()))?;
            }
        }
        push_prop(
            &mut entries,
            id(PROP, region_group(), entry.id.instance),
            &props,
        )?;
    }

    // 3. Regional 341-tile F0 pyramid + water_bounds.
    let (start_x, start_y) = ((REGION_FIELD_PX - width) / 2, (REGION_FIELD_PX - width) / 2);
    let mut full_field = Vec::with_capacity(REGION_FIELD_PX * REGION_FIELD_PX);
    for y in 0..REGION_FIELD_PX {
        let row = y.saturating_sub(start_y).min(width - 1) * width;
        for x in 0..REGION_FIELD_PX {
            full_field.push(spec.heights[row + x.saturating_sub(start_x).min(width - 1)]);
        }
    }
    let mut terrain_f0 = authored_heightmap_entries(sources.terrain, DONOR_REGION, &full_field)?;
    let tile_map: HashMap<u32, &[u8]> = terrain_f0
        .iter()
        .map(|e| (e.id.instance, e.data.as_slice()))
        .collect();
    let bounds = water_bounds_from_f0(&tile_map)?;
    let mut min_max_props = props_at(
        sources.terrain,
        id(PROP, DONOR_REGION, WATER_BOUNDS_INSTANCE),
    )?;
    set_prop(&mut min_max_props, HEIGHT_MIN_MAX_PROP, Kind::Array(bounds))?;
    push_prop(
        &mut entries,
        id(PROP, region_group(), WATER_BOUNDS_INSTANCE),
        &min_max_props,
    )?;
    for entry in &mut terrain_f0 {
        entry.id.group = region_group();
    }
    entries.extend(terrain_f0);

    // 4. Regional 341-tile ED forest pyramid across the entire region.
    let zero_forest;
    let region_forest = if let Some(f) = spec.resources.get(&0x1d52_be3e) {
        f.as_slice()
    } else {
        zero_forest = vec![0i32; map_eco * map_eco];
        zero_forest.as_slice()
    };
    let ed_tiles = build_forest_ed_tiles(region_forest, map_eco)?;
    let mut ed_count = 0usize;
    for entry in sources
        .terrain
        .entries()
        .iter()
        .filter(|e| e.id.group == DONOR_REGION && e.id.type_id == ED)
    {
        let mut tile = read(sources.terrain, entry.id)?;
        if tile.len() != 20 + 128 * 128 * 4 {
            return Err(format!("Unexpected ED tile size for {:?}", entry.id));
        }
        let densities = ed_tiles
            .get(&entry.id.instance)
            .ok_or("Unknown ED mip tile")?;
        for (pixel, &density) in tile[20..].chunks_exact_mut(4).zip(densities) {
            pixel.copy_from_slice(&[255, density, 255, 0]);
        }
        entries.push(OverlayEntry::new(
            id(ED, region_group(), entry.id.instance),
            tile,
        ));
        ed_count += 1;
    }
    if ed_count != TILES_PER_REGION {
        return Err(format!("Expected 341 ED tiles, found {ed_count}"));
    }

    // 5. Per-city ENV (0x494F8678) & 256×256 City F0 heightmaps.
    let donor_city_f0 = sources
        .terrain
        .entries()
        .iter()
        .find(|e| e.id.type_id == F0 && e.id.group == DONOR_CITY)
        .ok_or("Missing stock city F0")?;
    let donor_city_f0_bytes = read(sources.terrain, donor_city_f0.id)?;
    let city_f0_header = donor_city_f0_bytes
        .get(..20)
        .ok_or("City F0 header is truncated")?;

    let mut per_city_heights = Vec::with_capacity(spec.cities.len());
    for city in spec.cities {
        let c_env = city_env_group(city.uid);
        let city_groups = [
            (DONOR_REGION, region_group()),
            (DONOR_CITY, c_env),
            (donor_table_id.group, target_table_id.group),
        ];
        let mut env_props = props_at(sources.terrain, id(PROP, DONOR_CITY, ENV))?;
        remap_property_keys(&mut env_props, &city_groups);
        set_prop(&mut env_props, 0x1b53_d525, Kind::Scalar(Value::Int32(0)))?;
        push_prop(&mut entries, id(PROP, c_env, ENV), &env_props)?;

        let cropped_h = crop_city_f0(spec.heights, width, spec.side_meters, city);
        let mut f0_payload = city_f0_header.to_vec();
        f0_payload[4..8].copy_from_slice(&(CITY_F0_SIDE as u32).to_be_bytes());
        f0_payload[8..12].copy_from_slice(&(CITY_F0_SIDE as u32).to_be_bytes());
        f0_payload[16..20]
            .copy_from_slice(&((CITY_F0_SIDE * CITY_F0_SIDE * 2) as u32).to_be_bytes());
        for &px in &cropped_h {
            f0_payload.extend_from_slice(&px.to_le_bytes());
        }
        entries.push(OverlayEntry::new(
            id(F0, c_env, donor_city_f0.id.instance),
            f0_payload,
        ));
        per_city_heights.push(cropped_h);
    }

    // 6. Solve per-city portals & inter-city trade graph.
    let portals: Vec<CityPortalGeometry> = spec
        .cities
        .iter()
        .map(|c| solve_city_portals(spec, width, routes, c))
        .collect();
    let trade_edges = build_trade_graph(spec.cities);

    // 7. META (0x4529F96F), Region 0 bootstrap, ROUTES (0x08068AEE), City bootstraps, BINDINGS.
    let bindings = region_bootstrap::catalog(sources.ep1)?;
    let donor_binding = bindings
        .iter()
        .find(|b| b.region == DONOR_REGION)
        .ok_or("Cape Trinity template missing")?;
    let source_meta = id(
        donor_binding.metadata.type_id,
        donor_binding.metadata.group,
        donor_binding.metadata.instance,
    );
    if source_meta.group != DONOR_META_GROUP {
        return Err("Unexpected Cape Trinity metadata group".into());
    }
    let mut metadata: Json =
        serde_json::from_slice(&read(sources.ep1, source_meta)?).map_err(|e| e.to_string())?;
    let proto_city = metadata["map"]["cities"][0].clone();
    let proto_box = metadata["boxes"][0].clone();
    let mut meta_cities = Vec::with_capacity(spec.cities.len());
    let mut meta_boxes = Vec::with_capacity(spec.cities.len());
    for (city, geom) in spec.cities.iter().zip(&portals) {
        let mut mc = proto_city.clone();
        mc["uid"] = json!(city.uid.to_string());
        mc["x"] = json!(city.x);
        mc["y"] = json!(city.y);
        mc["z"] = json!(geom.center_z);
        meta_cities.push(mc);

        let mut mb = proto_box.clone();
        mb["x"] = json!(city.x);
        mb["y"] = json!(city.y);
        meta_boxes.push(mb);
    }
    metadata["map"]["cities"] = json!(meta_cities);
    metadata["map"]["greatWorks"] = json!([]);
    metadata["boxes"] = json!(meta_boxes);
    metadata["name"] = json!(TEMPLATE);
    metadata["localizedName"] = json!(TEMPLATE);
    metadata["key"] = json!((catalog_group() & 0x7fff_ffff).to_string());

    let target_meta = id(source_meta.type_id, catalog_group(), META);
    entries.push(OverlayEntry::new(
        target_meta,
        serde_json::to_vec(&metadata).map_err(|e| e.to_string())?,
    ));

    // Assemble Region 0 bootstrap + 0x08068AEE ROUTES.
    let donor_reg_raw = unpack_gz(&read(
        sources.ep1,
        id(0x0806_8aed, DONOR_META_GROUP, 0x7439_cb9c),
    )?)?;
    let donor_reg_state = read_state(&donor_reg_raw)?;
    let reg_maps: Vec<(u32, Vec<i32>)> = donor_reg_state
        .maps
        .iter()
        .map(|m| (m.id, m.values.clone()))
        .collect();
    let reg_highways: Vec<Route> = routes
        .iter()
        .filter(|r| crate::interchange::regional(r.entry_id))
        .cloned()
        .collect();
    let reg_paths = encode_paths_smooth(&reg_highways)?;

    let max_city_uid = spec
        .cities
        .iter()
        .map(|c| c.uid)
        .max()
        .unwrap_or(1026)
        .max(1026);
    let mut reg_units = Vec::new();
    let mut routes_table_bytes = vec![0u8; 12];
    let mut reg_next_uid = max_city_uid + 1;

    if spec.cities.len() >= 2 {
        reg_units.push(ClonedUnit {
            donor_slot: 0,
            donor_entry: 0xe970_8da6,
            entry_id: 0xe970_8da6,
            uid: 1024,
            position: [0.0; 3],
            has_position: false,
            rotation: None,
            bin_overrides: Vec::new(),
            connections: Vec::new(),
        });
        reg_units.push(ClonedUnit {
            donor_slot: 1,
            donor_entry: 0x484e_6e46,
            entry_id: 0x484e_6e46,
            uid: 1025,
            position: [0.0; 3],
            has_position: false,
            rotation: None,
            bin_overrides: Vec::new(),
            connections: Vec::new(),
        });

        let mut city_slots = Vec::with_capacity(spec.cities.len());
        let mut market_uids = Vec::with_capacity(spec.cities.len());
        for (i, (city, geom)) in spec.cities.iter().zip(&portals).enumerate() {
            let c_slot = reg_units.len() as u32;
            let m_slot = c_slot + 1;
            let ws_slot = c_slot + 2;
            let wn_slot = c_slot + 3;
            city_slots.push(c_slot);

            let road_deg = trade_edges.iter().filter(|e| e.a == i || e.b == i).count() as u32;
            let rail_deg = trade_edges
                .iter()
                .filter(|e| {
                    (e.a == i || e.b == i)
                        && portals[e.a].rail_portal.is_some()
                        && portals[e.b].rail_portal.is_some()
                })
                .count() as u32;
            let boat_deg = trade_edges
                .iter()
                .filter(|e| {
                    (e.a == i || e.b == i)
                        && portals[e.a].boat_portal.is_some()
                        && portals[e.b].boat_portal.is_some()
                })
                .count() as u32;
            let air_deg = if spec.air { road_deg } else { 0 };

            reg_units.push(ClonedUnit {
                donor_slot: 2,
                donor_entry: 0x8c9c_3f0f,
                entry_id: 0x8c9c_3f0f,
                uid: city.uid,
                position: [city.x, city.y, geom.center_z],
                has_position: true,
                rotation: None,
                bin_overrides: vec![
                    (0x6c70_c8c2, road_deg),
                    (0x02ec_1cac, rail_deg),
                    (0x7ebf_2822, boat_deg),
                    (0x065b_bc0e, air_deg),
                ],
                connections: vec![m_slot, ws_slot, wn_slot],
            });
            let m_uid = reg_next_uid;
            reg_next_uid += 1;
            market_uids.push(m_uid);
            reg_units.push(ClonedUnit {
                donor_slot: 8,
                donor_entry: 0x7c69_400a,
                entry_id: 0x7c69_400a,
                uid: m_uid,
                position: [city.x * 0.0625, city.y * 0.0625, -65.96],
                has_position: true,
                rotation: None,
                bin_overrides: Vec::new(),
                connections: vec![c_slot],
            });
            let ws_uid = reg_next_uid;
            reg_next_uid += 1;
            reg_units.push(ClonedUnit {
                donor_slot: 11,
                donor_entry: 0x752d_7fdd,
                entry_id: 0x752d_7fdd,
                uid: ws_uid,
                position: [city.x, city.y - 4000.0, geom.center_z + 800.0],
                has_position: true,
                rotation: None,
                bin_overrides: Vec::new(),
                connections: vec![c_slot],
            });
            let wn_uid = reg_next_uid;
            reg_next_uid += 1;
            reg_units.push(ClonedUnit {
                donor_slot: 12,
                donor_entry: 0x133d_5e11,
                entry_id: 0x133d_5e11,
                uid: wn_uid,
                position: [city.x, city.y + 4000.0, geom.center_z + 800.0],
                has_position: true,
                rotation: None,
                bin_overrides: Vec::new(),
                connections: vec![c_slot],
            });
        }

        // `(unit_uid, tag, owner_city_uid)` for ROUTES table 1, and `(city_idx, tag, partner_tcc_uid)` for table 2.
        let mut route_rows1: Vec<[u32; 4]> = Vec::new();
        let mut route_rows2: Vec<[u32; 5]> = Vec::new();
        for (i, city) in spec.cities.iter().enumerate() {
            route_rows1.push([city.uid, city.uid, 0xcccc_ccc2, city.uid]);
            route_rows1.push([market_uids[i], market_uids[i], 0xaaaa_aaa2, city.uid]);
            route_rows2.push([city.uid, 0x0000_0002, city.uid, 0xcccc_ccc2, city.uid]);
            route_rows2.push([city.uid, 0xaaaa_aaa2, market_uids[i], 0xaaaa_aaa2, city.uid]);
            route_rows2.push([city.uid, 0xcccc_ccc2, city.uid, 0xcccc_ccc2, city.uid]);
        }

        for edge in &trade_edges {
            let (a, b) = (edge.a, edge.b);
            let (ca, cb) = (&spec.cities[a], &spec.cities[b]);
            let (ga, gb) = (&portals[a], &portals[b]);
            let (reg_tcc_eid, _, tag) = TRADE_CHANNELS[edge.channel];

            let tcc_ab_slot = reg_units.len() as u32;
            let tcc_ba_slot = tcc_ab_slot + 1;
            let uid_ab = reg_next_uid;
            let uid_ba = reg_next_uid + 1;
            reg_next_uid += 2;

            reg_units.push(ClonedUnit {
                donor_slot: 29,
                donor_entry: 0x9822_2e3c,
                entry_id: reg_tcc_eid,
                uid: uid_ab,
                position: [
                    ca.x + 0.1 * (cb.x - ca.x),
                    ca.y + 0.1 * (cb.y - ca.y),
                    ga.center_z + 1100.0,
                ],
                has_position: true,
                rotation: None,
                bin_overrides: Vec::new(),
                connections: vec![city_slots[a], tcc_ba_slot],
            });
            reg_units.push(ClonedUnit {
                donor_slot: 30,
                donor_entry: 0x9822_2e3c,
                entry_id: reg_tcc_eid,
                uid: uid_ba,
                position: [
                    cb.x + 0.1 * (ca.x - cb.x),
                    cb.y + 0.1 * (ca.y - cb.y),
                    gb.center_z + 1100.0,
                ],
                has_position: true,
                rotation: None,
                bin_overrides: Vec::new(),
                connections: vec![city_slots[b], tcc_ab_slot],
            });
            reg_units[city_slots[a] as usize]
                .connections
                .push(tcc_ab_slot);
            reg_units[city_slots[b] as usize]
                .connections
                .push(tcc_ba_slot);

            let mut add_link_pair =
                |donor_slot_a: u32, link_eid: u32, pos_for_a: [f32; 3], pos_for_b: [f32; 3]| {
                    let slot_a = reg_units.len() as u32;
                    let slot_b = slot_a + 1;
                    let uid_la = reg_next_uid;
                    let uid_lb = reg_next_uid + 1;
                    reg_next_uid += 2;
                    reg_units.push(ClonedUnit {
                        donor_slot: donor_slot_a,
                        donor_entry: link_eid,
                        entry_id: link_eid,
                        uid: uid_la,
                        position: pos_for_a,
                        has_position: true,
                        rotation: None,
                        bin_overrides: Vec::new(),
                        connections: vec![city_slots[a], tcc_ab_slot],
                    });
                    reg_units.push(ClonedUnit {
                        donor_slot: donor_slot_a + 1,
                        donor_entry: link_eid,
                        entry_id: link_eid,
                        uid: uid_lb,
                        position: pos_for_b,
                        has_position: true,
                        rotation: None,
                        bin_overrides: Vec::new(),
                        connections: vec![city_slots[b], tcc_ba_slot],
                    });
                    reg_units[tcc_ab_slot as usize].connections.push(slot_a);
                    reg_units[tcc_ba_slot as usize].connections.push(slot_b);
                    reg_units[city_slots[a] as usize].connections.push(slot_a);
                    reg_units[city_slots[b] as usize].connections.push(slot_b);
                };

            add_link_pair(31, 0x788d_6bb9, gb.road_portal, ga.road_portal);
            if let (Some(ra), Some(rb)) = (ga.rail_portal, gb.rail_portal) {
                add_link_pair(33, 0x8c7e_80a3, rb, ra);
            }
            if let (Some(sa), Some(sb)) = (ga.boat_portal, gb.boat_portal) {
                add_link_pair(35, 0xcac0_6cd9, sb, sa);
            }
            if spec.air {
                add_link_pair(
                    37,
                    0xebc3_754d,
                    [cb.x, cb.y, gb.center_z + 700.0],
                    [ca.x, ca.y, ga.center_z + 700.0],
                );
            }

            route_rows1.push([uid_ab, uid_ab, tag, ca.uid]);
            route_rows1.push([uid_ba, uid_ba, tag, cb.uid]);
            route_rows2.push([ca.uid, tag, uid_ba, tag, ca.uid]);
            route_rows2.push([cb.uid, tag, uid_ab, tag, cb.uid]);
        }

        route_rows1.sort_by_key(|r| r[0]);
        route_rows2.sort_by_key(|r| (r[0], r[1]));

        let mut rt = Vec::with_capacity(12 + route_rows1.len() * 16 + route_rows2.len() * 20);
        append_be(&mut rt, [0, route_rows1.len() as u32]);
        for row in route_rows1 {
            append_be(&mut rt, row);
        }
        append_be(&mut rt, [route_rows2.len() as u32]);
        for row in route_rows2 {
            append_be(&mut rt, row);
        }
        routes_table_bytes = rt;
    }

    let reg_boot_raw = serialize_bootstrap(
        &donor_reg_raw,
        region_group(),
        None,
        &reg_maps,
        &reg_units,
        reg_next_uid,
        &reg_paths,
    ).map_err(|e| format!("Region bootstrap: {e}"))?;
    let reg_boot_id = id(0x0806_8aed, catalog_group(), 0x7439_cb9c);
    entries.push(OverlayEntry::new(
        reg_boot_id,
        gzip_deterministic(&reg_boot_raw)?,
    ));
    entries.push(OverlayEntry::new(
        id(0x0806_8aee, catalog_group(), ROUTES),
        routes_table_bytes,
    ));

    // 8. Assemble each City i bootstrap (128×128 EcoMaps, city-local paths & units, offline script version).
    let donor_city_raw = unpack_gz(&read(
        sources.ep1,
        id(0x0806_8aed, DONOR_META_GROUP, 0x031b_db87),
    )?)?;
    let donor_city_state = read_state(&donor_city_raw)?;
    let sea_raw = ((f64::from(spec.sea_level) + 1024.0) * spec.raw_per_meter).round() as i32;

    let mut binding_keys = vec![key_val(reg_boot_id)];
    let mut binding_sites = vec![Value::Int32(0)];
    let mut city_ratings = Vec::with_capacity(spec.cities.len());

    for (i, ((city, geom), city_h)) in spec
        .cities
        .iter()
        .zip(&portals)
        .zip(&per_city_heights)
        .enumerate()
    {
        let mut ground = Vec::with_capacity(CITY_ECO_SIDE * CITY_ECO_SIDE);
        for ey in 0..CITY_ECO_SIDE {
            for ex in 0..CITY_ECO_SIDE {
                let k = (ey * 2) * CITY_F0_SIDE + (ex * 2);
                let sum = i32::from(city_h[k])
                    + i32::from(city_h[k + 1])
                    + i32::from(city_h[k + CITY_F0_SIDE])
                    + i32::from(city_h[k + CITY_F0_SIDE + 1]);
                ground.push(((sum + 2) / 4 - 1).max(0));
            }
        }
        let water_depth: Vec<i32> = ground.iter().map(|&g| (sea_raw - 48 - g).max(0)).collect();

        let mut city_maps = Vec::with_capacity(donor_city_state.maps.len());
        let mut city_resource_slices: HashMap<u32, Vec<i32>> = HashMap::new();
        for donor_map in &donor_city_state.maps {
            let values = if let Some(region_grid) = spec.resources.get(&donor_map.id) {
                let cropped = crop_city_eco(region_grid, map_eco, spec.side_meters, city);
                city_resource_slices.insert(donor_map.id, cropped.clone());
                cropped
            } else {
                match donor_map.id {
                    0x6f9f_6ab3 => ground.clone(),
                    0xab4a_0ea0 => water_depth.clone(),
                    0x5b9d_b0f3 => {
                        city_resource_slices.insert(donor_map.id, donor_map.values.clone());
                        donor_map.values.clone()
                    }
                    0xcc55_39cc | 0xcc55_39cd => vec![32372; CITY_ECO_SIDE * CITY_ECO_SIDE],
                    0xcc7a_0ae4 | 0xcc7a_0ae5 => vec![32500; CITY_ECO_SIDE * CITY_ECO_SIDE],
                    0x138e_b1ef | 0xf99e_6cea | 0x28f8_96a4 => {
                        vec![FULL_RESOURCE; CITY_ECO_SIDE * CITY_ECO_SIDE]
                    }
                    _ => vec![0; CITY_ECO_SIDE * CITY_ECO_SIDE],
                }
            };
            city_maps.push((donor_map.id, values));
        }

        let mut scores = [0u8; 5];
        for (r_idx, &(_, map_id, lo, hi)) in RATING_FIELDS.iter().enumerate() {
            if let Some(vals) = city_resource_slices.get(&map_id) {
                scores[r_idx] = rating_score(vals, lo, hi);
            }
        }
        city_ratings.push((
            scores,
            buildable_percentage(city_h, sea_raw),
            geom.rail_portal.is_some(),
            geom.boat_portal.is_some(),
        ));

        // Shift full regional routes into City i's local coordinates `(X_reg - cx_i, Y_reg - cy_i, Z)`.
        let local_routes: Vec<Route> = routes
            .iter()
            .map(|r| Route {
                entry_id: r.entry_id,
                vertices: r
                    .vertices
                    .iter()
                    .map(|v| [v[0] - city.x, v[1] - city.y, v[2]])
                    .collect(),
            })
            .collect();
        let local_paths = encode_paths_smooth(&local_routes)?;
        let local_seg_tuples: Vec<([f32; 3], [f32; 3], u32)> = local_routes
            .iter()
            .flat_map(|r| {
                let eid = r.entry_id;
                r.vertices.windows(2).map(move |w| (w[0], w[1], eid))
            })
            .collect();

        let to_local = |p: [f32; 3]| [p[0] - city.x, p[1] - city.y, p[2]];
        let mut c_units = Vec::new();
        let mut c_next_uid = max_city_uid + 1;

        c_units.push(ClonedUnit {
            donor_slot: 0,
            donor_entry: 0xe970_8da6,
            entry_id: 0xe970_8da6,
            uid: 1024,
            position: [0.0; 3],
            has_position: false,
            rotation: None,
            bin_overrides: Vec::new(),
            connections: Vec::new(),
        });
        c_units.push(ClonedUnit {
            donor_slot: 1,
            donor_entry: 0x484e_6e46,
            entry_id: 0x484e_6e46,
            uid: 1025,
            position: [0.0; 3],
            has_position: false,
            rotation: None,
            bin_overrides: Vec::new(),
            connections: Vec::new(),
        });
        for (peer, peer_geom) in spec.cities.iter().zip(&portals) {
            let pos = [peer.x - city.x, peer.y - city.y, peer_geom.center_z];
            c_units.push(ClonedUnit {
                donor_slot: 2,
                donor_entry: 0xead3_8a03,
                entry_id: 0xead3_8a03,
                uid: peer.uid,
                position: pos,
                has_position: pos != [0.0; 3],
                rotation: None,
                bin_overrides: vec![(PARTNER_CITY_BIN, peer.uid)],
                connections: Vec::new(),
            });
        }

        let push_ctrl = |c_units: &mut Vec<ClonedUnit>,
                         c_next_uid: &mut u32,
                         donor_slot: u32,
                         entry_id: u32,
                         pos: [f32; 3]| {
            let uid = *c_next_uid;
            *c_next_uid += 1;
            c_units.push(ClonedUnit {
                donor_slot,
                donor_entry: entry_id,
                entry_id,
                uid,
                position: pos,
                has_position: pos != [0.0; 3],
                rotation: None,
                bin_overrides: Vec::new(),
                connections: Vec::new(),
            });
        };
        push_ctrl(
            &mut c_units,
            &mut c_next_uid,
            8,
            0xfdc1_2539,
            [0.0, 0.0, -200.0],
        );
        push_ctrl(
            &mut c_units,
            &mut c_next_uid,
            11,
            0xf9cb_4467,
            [0.0, -4000.0, geom.center_z + 800.0],
        );
        push_ctrl(
            &mut c_units,
            &mut c_next_uid,
            12,
            0xc557_a5d1,
            [0.0, 4000.0, geom.center_z + 800.0],
        );

        let mut push_tcc_bundle = |city_tcc_eid: u32,
                                   partner_uid: u32,
                                   tcc_local_pos: [f32; 3],
                                   road_local: [f32; 3],
                                   rail_local: Option<[f32; 3]>,
                                   boat_local: Option<[f32; 3]>,
                                   air_local: Option<[f32; 3]>| {
            let tcc_slot = c_units.len() as u32;
            let tcc_uid = c_next_uid;
            c_next_uid += 1;
            c_units.push(ClonedUnit {
                donor_slot: 15,
                donor_entry: 0x4109_a3cd,
                entry_id: city_tcc_eid,
                uid: tcc_uid,
                position: tcc_local_pos,
                has_position: true,
                rotation: None,
                bin_overrides: vec![(PARTNER_CITY_BIN, partner_uid)],
                connections: Vec::new(),
            });

            let mut add_portal = |donor_slot: u32, portal_eid: u32, pos: [f32; 3]| {
                let p_slot = c_units.len() as u32;
                let p_uid = c_next_uid;
                c_next_uid += 1;
                let rot = portal_rotation_for_segments(portal_eid, pos, &local_seg_tuples);
                c_units.push(ClonedUnit {
                    donor_slot,
                    donor_entry: portal_eid,
                    entry_id: portal_eid,
                    uid: p_uid,
                    position: pos,
                    has_position: true,
                    rotation: rot,
                    bin_overrides: Vec::new(),
                    connections: vec![tcc_slot],
                });
                c_units[tcc_slot as usize].connections.push(p_slot);
            };
            add_portal(16, 0xa70f_d2ca, road_local);
            if let Some(rp) = rail_local {
                add_portal(17, 0xa30b_4f58, rp);
            }
            if let Some(bp) = boat_local {
                add_portal(18, 0xb942_6eca, bp);
            }
            if let Some(ap) = air_local {
                add_portal(19, 0xc069_767c, ap);
            }
        };

        if spec.cities.len() == 1 {
            let local_road = to_local(geom.road_portal);
            push_tcc_bundle(
                0x4109_a3cd,
                city.uid,
                [
                    local_road[0] * 0.5,
                    local_road[1] * 0.5,
                    geom.center_z + 1100.0,
                ],
                local_road,
                geom.rail_portal.map(to_local),
                geom.boat_portal.map(to_local),
                spec.air
                    .then_some([0.0, CITY_HALF - 128.0, geom.center_z + 700.0]),
            );
        } else {
            for edge in &trade_edges {
                let partner_idx = if edge.a == i {
                    edge.b
                } else if edge.b == i {
                    edge.a
                } else {
                    continue;
                };
                let partner = &spec.cities[partner_idx];
                let p_geom = &portals[partner_idx];
                let (_, city_tcc_eid, _) = TRADE_CHANNELS[edge.channel];
                push_tcc_bundle(
                    city_tcc_eid,
                    partner.uid,
                    [
                        0.1 * (partner.x - city.x),
                        0.1 * (partner.y - city.y),
                        geom.center_z + 1100.0,
                    ],
                    to_local(p_geom.road_portal),
                    (geom.rail_portal.is_some() && p_geom.rail_portal.is_some())
                        .then(|| to_local(p_geom.rail_portal.unwrap())),
                    (geom.boat_portal.is_some() && p_geom.boat_portal.is_some())
                        .then(|| to_local(p_geom.boat_portal.unwrap())),
                    spec.air.then_some([
                        partner.x - city.x,
                        partner.y - city.y,
                        p_geom.center_z + 700.0,
                    ]),
                );
            }
        }

        // Slot 25 (`0x9085E5AC`) stores Region-World `[cx_i, cy_i, cz_i]` in every retail city!
        let anchor_uid = c_next_uid;
        c_next_uid += 1;
        c_units.push(ClonedUnit {
            donor_slot: 25,
            donor_entry: 0x9085_e5ac,
            entry_id: 0x9085_e5ac,
            uid: anchor_uid,
            position: [city.x, city.y, geom.center_z],
            has_position: true,
            rotation: None,
            bin_overrides: Vec::new(),
            connections: Vec::new(),
        });

        // Border highway edge markers (`0x22DD0345`) + through-traffic (`CONNECTION` & `STARTER`).
        for &(m_reg, conn_reg, start_reg, out_tan) in &geom.highway_crossings {
            let m_local = to_local(m_reg);
            let conn_local = to_local(conn_reg);
            let start_local = to_local(start_reg);
            let m_rot = portal_rotation_for_segments(0x22dd_0345, m_local, &local_seg_tuples)
                .unwrap_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
            let (ox, oy) = (out_tan[0], out_tan[1]);
            let traffic_rot = [oy, -ox, 0.0, ox, oy, 0.0, 0.0, 0.0, 1.0];

            let m_uid = c_next_uid;
            c_next_uid += 1;
            c_units.push(ClonedUnit {
                donor_slot: 0,
                donor_entry: 0xe970_8da6,
                entry_id: 0x22dd_0345,
                uid: m_uid,
                position: m_local,
                has_position: true,
                rotation: Some(m_rot),
                bin_overrides: Vec::new(),
                connections: Vec::new(),
            });

            let conn_uid = c_next_uid;
            c_next_uid += 1;
            c_units.push(ClonedUnit {
                donor_slot: 9,
                donor_entry: CONNECTION,
                entry_id: CONNECTION,
                uid: conn_uid,
                position: conn_local,
                has_position: true,
                rotation: Some(traffic_rot),
                bin_overrides: Vec::new(),
                connections: Vec::new(),
            });

            let start_uid = c_next_uid;
            c_next_uid += 1;
            c_units.push(ClonedUnit {
                donor_slot: 13,
                donor_entry: STARTER,
                entry_id: STARTER,
                uid: start_uid,
                position: start_local,
                has_position: true,
                rotation: Some(traffic_rot),
                bin_overrides: Vec::new(),
                connections: Vec::new(),
            });
        }

        let mut city_boot_raw = serialize_bootstrap(
            &donor_city_raw,
            city_env_group(city.uid),
            Some(crate::native_8k::SCRIPT_VERSION),
            &city_maps,
            &c_units,
            c_next_uid,
            &local_paths,
        ).map_err(|e| format!("City bootstrap uid={}: {e}", city.uid))?;
        if let Some(deg) = city.wind_angle_deg {
            let angle = (deg.round() as i32).rem_euclid(360);
            set_wind_direction(&mut city_boot_raw, angle)?;
        }

        let boot_id = id(
            0x0806_8aed,
            catalog_group(),
            city_boot_instance(i, city.uid),
        );
        entries.push(OverlayEntry::new(
            boot_id,
            gzip_deterministic(&city_boot_raw)?,
        ));
        binding_keys.push(key_val(boot_id));
        binding_sites.push(Value::Int32(city.uid as i32));
    }

    // Registration binding (`0x00B1B104 : 0x95F4AEF0 : openscp_halfcoast_template_binding`).
    let donor_meta_key = key_val(source_meta);
    let mut binding_props = None;
    for entry in sources
        .ep1
        .entries()
        .iter()
        .filter(|e| e.id.type_id == PROP && e.id.group == BINDINGS)
    {
        let props = props_at(sources.ep1, entry.id)?;
        if props
            .get(0xf240_a8ca)
            .is_some_and(|p| p.kind == Kind::Scalar(donor_meta_key.clone()))
        {
            binding_props = Some(props);
            break;
        }
    }
    let mut binding_props = binding_props.ok_or("Cape Trinity registration property missing")?;
    remap_property_keys(&mut binding_props, &[(DONOR_META_GROUP, catalog_group())]);
    set_prop(
        &mut binding_props,
        0xf240_a8ca,
        Kind::Scalar(key_val(target_meta)),
    )?;
    set_prop(&mut binding_props, 0x4606_6280, Kind::Array(binding_keys))?;
    set_prop(&mut binding_props, 0x4606_6281, Kind::Array(binding_sites))?;
    push_prop(
        &mut entries,
        id(
            PROP,
            BINDINGS,
            fnv1_lower("openscp_halfcoast_template_binding"),
        ),
        &binding_props,
    )?;

    // 9. Locale table (`0x0A98EAF0`) + default UI artwork slots + Launcher / Game UI cards.
    let stock_locale = sources
        .locale
        .entries()
        .iter()
        .find(|e| {
            e.id.type_id == 0x0a98_eaf0 && e.id.instance == fnv1_lower("automatedregiontemplates")
        })
        .ok_or("Stock locale table missing")?;
    let locale_id = id(
        stock_locale.id.type_id,
        stock_locale.id.group,
        fnv1_lower(TEMPLATE),
    );

    let reg_name_hash = fnv1_lower("openscp_halfcoast_region_name");
    let reg_desc_hash = fnv1_lower("openscp_halfcoast_region_description");
    let mut locale_pairs: Vec<(u32, String)> = vec![
        (reg_name_hash, spec.region_labels[0].clone()),
        (reg_desc_hash, spec.region_labels[1].clone()),
    ];

    let mut city_cards_js = Vec::with_capacity(spec.cities.len());
    for (i, (city, &(scores, buildable, has_rail, has_ship))) in
        spec.cities.iter().zip(&city_ratings).enumerate()
    {
        let (name_hash, desc_hash) = if i == 0 {
            (
                fnv1_lower("openscp_halfcoast_city_name"),
                fnv1_lower("openscp_halfcoast_city_description"),
            )
        } else {
            (
                fnv1_lower(&format!("openscp_halfcoast_city_{}_name", city.uid)),
                fnv1_lower(&format!("openscp_halfcoast_city_{}_description", city.uid)),
            )
        };
        let display_name = match sources.language {
            RegionLocale::EnUs => {
                if !city.name_en.trim().is_empty() {
                    city.name_en.clone()
                } else if !city.name_zh.trim().is_empty() {
                    city.name_zh.clone()
                } else if i == 0 && !spec.region_labels[2].trim().is_empty() {
                    spec.region_labels[2].clone()
                } else {
                    format!("City {}", city.uid)
                }
            }
            RegionLocale::ZhCn | RegionLocale::ZhTw => {
                if !city.name_zh.trim().is_empty() {
                    city.name_zh.clone()
                } else if !city.name_en.trim().is_empty() {
                    city.name_en.clone()
                } else if i == 0 && !spec.region_labels[2].trim().is_empty() {
                    spec.region_labels[2].clone()
                } else {
                    format!("城市 {}", city.uid)
                }
            }
        };
        locale_pairs.push((name_hash, display_name));
        locale_pairs.push((desc_hash, spec.region_labels[3].clone()));

        city_cards_js.push(format!(
            r#"{uid}:{{cityName:"{TEMPLATE}.json!0x{name_hash:08x}",cityDescription:"{TEMPLATE}.json!0x{desc_hash:08x}",percentageBuildable:"{buildable}",residentialDesirability:"3",wind:"{wind}",water:"{water}",coal:"{coal}",rawOre:"{ore}",crudeOil:"{oil}",tornadoes:"0",earthquakes:"0",rail:"{has_rail}",shipping:"{has_ship}",resources:[]}}"#,
            uid = city.uid,
            wind = scores[0],
            water = scores[1],
            coal = scores[2],
            ore = scores[3],
            oil = scores[4],
        ));
    }

    let mut locale_text = String::from("\u{feff}{\r\n");
    for (idx, (k, v)) in locale_pairs.iter().enumerate() {
        let comma = if idx + 1 == locale_pairs.len() {
            ""
        } else {
            ","
        };
        let encoded = serde_json::to_string(v).map_err(|e| e.to_string())?;
        locale_text.push_str(&format!("    \"0x{k:08x}\": {encoded}{comma}\r\n"));
    }
    locale_text.push_str("}\r\n");
    entries.push(OverlayEntry::new(locale_id, locale_text.into_bytes()));

    let placeholder_png = crate::authored_artwork::png(
        spec.heights,
        width,
        f64::from(spec.sea_level),
        spec.raw_per_meter,
    )?;
    for name in [
        crate::authored_artwork::ISOMETRIC_SLOT,
        crate::authored_artwork::LOADING_BACKDROP_SLOT,
        crate::authored_artwork::BROWSE_SHELL_SLOT,
        crate::authored_artwork::THUMB_SLOT,
    ] {
        entries.push(OverlayEntry::new(
            id(0x2f7d_0004, 0, fnv1_lower(name)),
            placeholder_png.clone(),
        ));
    }
    for (uid, png) in spec.city_zooms {
        if !spec.cities.iter().any(|city| city.uid == *uid) {
            return Err(format!("City Zoom artwork for unknown city {uid}"));
        }
        if png.is_empty() {
            return Err(format!("City Zoom artwork for city {uid} is empty"));
        }
        let name = format!("{TEMPLATE}_{uid}_Zoom");
        entries.push(OverlayEntry::new(
            id(0x2f7d_0004, 0, fnv1_lower(&name)),
            png.clone(),
        ));
    }

    for entry in &entries {
        if [
            sources.terrain,
            sources.ep1,
            sources.app,
            sources.game,
            sources.locale,
        ]
        .iter()
        .any(|pkg| pkg.entry(entry.id).is_some())
        {
            return Err(format!(
                "Multi-city region collides with stock TGI {:?}",
                entry.id
            ));
        }
    }

    let registry_card = format!(
        r#"{TEMPLATE}:{{Enabled:1,regionName:"{TEMPLATE}.json!0x{reg_name_hash:08x}",regionDescription:"{TEMPLATE}.json!0x{reg_desc_hash:08x}",regionLoadingImage:"{TEMPLATE}_LoadingBackDrop.png",labels:{{}},cities:{{{cities_js}}}}},"#,
        cities_js = city_cards_js.join(","),
    );
    let mut ui = Vec::new();
    for (pkg, instance) in [(sources.app, 0x6964_47ea), (sources.game, 0x7ccc_548c)] {
        let res = id(0x6777_1f5c, 0x4046_4200, instance);
        let raw = read(pkg, res)?;
        let text = std::str::from_utf8(&raw).map_err(|e| e.to_string())?;
        let anchor = "CapeTrinity:{Enabled:1,regionName:";
        if text.matches(anchor).count() != 1 || text.contains(TEMPLATE) {
            return Err(format!("Cannot unambiguously extend UI registry {res:?}"));
        }
        let mut merged = text.replacen(anchor, &format!("{registry_card}{anchor}"), 1);
        if instance == 0x7ccc_548c {
            merged = sc_properties::region_authoring::single_city_trade_ui_for_template(
                merged, TEMPLATE,
            )?;
        }
        ui.push(OverlayEntry::new(res, merged.into_bytes()));
    }

    Ok(Build {
        map: crate::half_coast::write_overlay(&entries)?,
        ui,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_highway_keeps_controllers_on_the_drawn_road() {
        let road=[[-1024.,0.,10.],[1024.,0.,10.]];
        for (t,dir) in [(0.,1),(1.,-1)] {
            let (connection,start,out)=super::highway_controls(&road,0,t,dir);
            assert_eq!(connection[0], -882.*dir as f32);
            assert_eq!(start[0], -752.*dir as f32);
            assert_eq!(out[0], -(dir as f32));
        }
    }

    #[test]
    fn nine_channel_trade_coloring_is_conflict_free_and_connected_for_2_through_16_cities() {
        for n in 2..=16usize {
            let cols = (n as f32).sqrt().ceil() as usize;
            let cities: Vec<CitySpec> = (0..n)
                .map(|k| CitySpec {
                    uid: 1026 + k as u32,
                    x: ((k % cols) as f32 - 1.5) * 3072.0,
                    y: ((k / cols) as f32 - 1.5) * 3072.0,
                    name_zh: format!("城{k}"),
                    name_en: format!("City {k}"),
                    wind_angle_deg: None,
                })
                .collect();
            let edges = build_trade_graph(&cities);
            if n <= 10 {
                assert_eq!(edges.len(), n * (n - 1) / 2, "K_{n} must connect all pairs");
            }
            let mut used_per_city = vec![HashSet::new(); n];
            let mut adj = vec![Vec::new(); n];
            for e in &edges {
                assert!(e.channel < 9);
                assert!(used_per_city[e.a].insert(e.channel));
                assert!(used_per_city[e.b].insert(e.channel));
                adj[e.a].push(e.b);
                adj[e.b].push(e.a);
            }
            // Verify graph connectivity via BFS from city 0.
            let mut seen = vec![false; n];
            let mut q = std::collections::VecDeque::from([0usize]);
            seen[0] = true;
            while let Some(u) = q.pop_front() {
                for &v in &adj[u] {
                    if !seen[v] {
                        seen[v] = true;
                        q.push_back(v);
                    }
                }
            }
            assert!(
                seen.into_iter().all(|x| x),
                "trade graph disconnected for n={n}"
            );
        }
    }

    #[test]
    fn builds_and_isolates_three_city_16k_retail_region_against_real_packages() {
        let Some(dir) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
            return;
        };
        let root = std::path::PathBuf::from(dir);
        if !root.join("SimCity_RegionTerrain0.package").is_file() {
            return;
        }
        let terrain = Package::open(root.join("SimCity_RegionTerrain0.package")).unwrap();
        let ep1 = Package::open(root.join("SimCityDataEP1.package")).unwrap();
        let app = Package::open(root.join("SimCity_App.package")).unwrap();
        let game = Package::open(root.join("SimCity_Game.package")).unwrap();
        let locale_path = if root.join("Locale/en-us/Data.package").is_file() {
            root.join("Locale/en-us/Data.package")
        } else {
            root.join("Locale/zh-cn/Data.package")
        };
        let locale = Package::open(locale_path).unwrap();
        let sources = RetailSources {
            terrain: &terrain,
            ep1: &ep1,
            app: &app,
            game: &game,
            locale: &locale,
            language: RegionLocale::ZhCn,
        };

        let side_meters = 16_384u32;
        let width = (side_meters / 8) as usize;
        let eco = (side_meters / 16) as usize;
        let raw_flat = ((20.0 - 870.0 + 1024.0) * 32.0) as u16;
        let heights = vec![raw_flat; width * width];
        let mut resources = BTreeMap::new();
        resources.insert(0x1d52_be3e, vec![30_000; eco * eco]);
        resources.insert(0xd779_c976, vec![45_000; eco * eco]);

        // Continuous regional highway + rail crossing through all 3 CityBoxes (-4096, 0, +4096).
        let routes = vec![
            Route {
                entry_id: HIGHWAY_GROUND,
                vertices: vec![[-7000.0, 0.0, -850.0], [7000.0, 0.0, -850.0]],
            },
            Route {
                entry_id: crate::transport::RAIL_GROUND,
                vertices: vec![[-7000.0, 200.0, -850.0], [7000.0, 200.0, -850.0]],
            },
        ];
        let cities = vec![
            CitySpec {
                uid: 1026,
                x: -4096.0,
                y: 0.0,
                name_zh: "西港".into(),
                name_en: "West Port".into(),
                wind_angle_deg: Some(135.0),
            },
            CitySpec {
                uid: 1027,
                x: 0.0,
                y: 0.0,
                name_zh: "中枢城".into(),
                name_en: "Central Hub".into(),
                wind_angle_deg: None,
            },
            CitySpec {
                uid: 1028,
                x: 4096.0,
                y: 0.0,
                name_zh: "东岭".into(),
                name_en: "East Ridge".into(),
                wind_angle_deg: Some(270.0),
            },
        ];
        let artwork_cities: Vec<_> = cities
            .iter()
            .map(|city| crate::vanilla_artwork::ArtworkCity {
                uid: city.uid.to_string(),
                x: city.x,
                y: city.y,
                width_meters: 2048.0,
                height_meters: 2048.0,
            })
            .collect();
        let artwork_field = crate::vanilla_artwork::ArtworkField {
            heights: &heights,
            side: width,
            side_meters: side_meters as f32,
            sea_level: -870.0,
            raw_per_meter: 32.0,
            biome: crate::authored_environment::Biome::Tropical,
            forest: None,
            soil: None,
            routes: &routes,
            cities: &artwork_cities,
        };
        let assets = crate::vanilla_artwork::ArtworkAssets::default();
        let region_png =
            crate::vanilla_artwork::render_region_png(&artwork_field, &assets).unwrap();
        let zooms: Vec<_> = cities
            .iter()
            .enumerate()
            .map(|(index, city)| {
                (
                    city.uid,
                    crate::vanilla_artwork::render_city_zoom_png(&artwork_field, index, &assets)
                        .unwrap(),
                )
            })
            .collect();
        let spec = RegionSpec {
            side_meters,
            sea_level: -870.0,
            raw_per_meter: 32.0,
            air: true,
            heights: &heights,
            resources: &resources,
            routes: &routes,
            region_labels: [
                "三城测试区".into(),
                "16 公里三城区域测试".into(),
                "西港".into(),
                "高速公路与铁路贯穿三城".into(),
            ],
            cities: &cities,
            city_zooms: &zooms,
        };

        let mut built = build(&sources, &spec).unwrap();
        let mut uploads = BTreeMap::new();
        uploads.insert(crate::authored_artwork::ISOMETRIC_SLOT.to_string(), region_png.clone());
        built.map = crate::authored_artwork::replace_for_biome(
            &built.map,
            &heights,
            width,
            -870.0,
            32.0,
            &uploads,
            crate::authored_environment::Biome::Tropical,
        )
        .unwrap();
        built.map = crate::authored_environment::apply_biome(
            &built.map,
            crate::authored_environment::Biome::Tropical,
        )
        .unwrap();
        built.map = crate::authored_forest_bounds::apply(&built.map).unwrap();
        let isolated =
            crate::identity::isolate(built, "OpenSCPTriRegion", "1840525999", &app, &game).unwrap();

        let tmp =
            std::env::temp_dir().join(format!("openscp-triregion-{}.package", std::process::id()));
        std::fs::write(&tmp, &isolated.map).unwrap();
        let pkg = Package::open(&tmp).unwrap();
        crate::identity::verify(&pkg, "OpenSCPTriRegion", "1840525999").unwrap();
        let iso = pkg
            .entry(id(0x2f7d_0004, 0, fnv1_lower("OpenSCPTriRegion_IsometricMap")))
            .unwrap();
        let iso_png = pkg.read(iso).unwrap();
        assert_eq!(iso_png, region_png, "region artwork must survive identity remap byte-for-byte");
        let iso_image = image::load_from_memory(&iso_png).unwrap();
        assert_eq!((iso_image.width(), iso_image.height()), (1280, 720));
        for uid in [1026u32, 1027, 1028] {
            let zoom = pkg
                .entry(id(0x2f7d_0004, 0, fnv1_lower(&format!("OpenSCPTriRegion_{uid}_Zoom"))))
                .unwrap_or_else(|| panic!("isolated region must carry renamed city Zoom for {uid}"));
            let zoom_png = pkg.read(zoom).unwrap();
            assert_eq!(
                zoom_png,
                zooms.iter().find(|(id, _)| *id == uid).unwrap().1,
                "city Zoom must survive identity remap byte-for-byte"
            );
            let zoom_image = image::load_from_memory(&zoom_png).unwrap();
            assert_eq!((zoom_image.width(), zoom_image.height()), (350, 245));
            assert!(
                pkg.entry(id(0x2f7d_0004, 0, fnv1_lower(&format!("OpenSCPHalfCoast_{uid}_Zoom"))))
                    .is_none(),
                "old Zoom name must not survive identity remap for {uid}"
            );
        }
        // Retail 2048 m multi-city packages require zero expanded-8K runtime DLLs.
        assert_eq!(crate::runtime_contract::inspect(&pkg).unwrap(), vec![]);

        let reg_group = fnv1_lower("1840525999");
        assert_eq!(
            sc_properties::region_3d::region_visible_size(&pkg, reg_group),
            16_384.0
        );
        let (uids, pos, envs) = sc_properties::region_3d::plot_table(&pkg, reg_group).unwrap();
        assert_eq!(uids, vec!["1026", "1027", "1028"]);
        assert_eq!(pos, vec![(-4096.0, 0.0), (0.0, 0.0), (4096.0, 0.0)]);
        assert_eq!(envs.iter().collect::<HashSet<_>>().len(), 3);

        // Verify Region 3D viewer assembly succeeds end-to-end on the compiled package.
        let r3d =
            sc_properties::region_3d::region_3d(&pkg, reg_group, Some(&pkg), None, Some(&pkg))
                .unwrap();
        assert_eq!(r3d.plots.len(), 3);

        // Verify ROUTES table and per-city edge markers / partner TCC bins.
        let cat = &sc_properties::region_bootstrap::catalog(&pkg).unwrap()[0];
        assert_eq!(cat.sites.len(), 4);
        for (site_uid, key) in &cat.sites {
            let raw = unpack_gz(
                &pkg.read(pkg.entry(id(key.type_id, key.group, key.instance)).unwrap())
                    .unwrap(),
            )
            .unwrap();
            let st = read_state(&raw).unwrap();
            if site_uid == "0" {
                assert!(
                    st.units
                        .iter()
                        .filter(|u| (u.id & 0xffff_ff00) == 0x9822_2e00)
                        .count()
                        == 6,
                    "Region 0 must carry 6 directed TCC units for 3 cities"
                );
            } else {
                assert!(
                    st.units.iter().filter(|u| u.id == 0x22dd_0345).count() == 2,
                    "Each city crossed by the E-W highway must carry 2 border edge markers"
                );
            }
        }
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn builds_all_five_power_of_two_regional_scales_2k_4k_8k_16k_32k() {
        let Some(dir) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
            return;
        };
        let root = std::path::PathBuf::from(dir);
        if !root.join("SimCity_RegionTerrain0.package").is_file() {
            return;
        }
        let terrain = Package::open(root.join("SimCity_RegionTerrain0.package")).unwrap();
        let ep1 = Package::open(root.join("SimCityDataEP1.package")).unwrap();
        let app = Package::open(root.join("SimCity_App.package")).unwrap();
        let game = Package::open(root.join("SimCity_Game.package")).unwrap();
        let locale_path = if root.join("Locale/en-us/Data.package").is_file() {
            root.join("Locale/en-us/Data.package")
        } else {
            root.join("Locale/zh-cn/Data.package")
        };
        let locale = Package::open(locale_path).unwrap();
        let sources = RetailSources {
            terrain: &terrain,
            ep1: &ep1,
            app: &app,
            game: &game,
            locale: &locale,
            language: RegionLocale::EnUs,
        };

        for side_meters in RETAIL_REGION_SIZES {
            let width = (side_meters / 8) as usize;
            let eco = (side_meters / 16) as usize;
            let heights = vec![((20.0 - 870.0 + 1024.0) * 32.0) as u16; width * width];
            let mut resources = BTreeMap::new();
            resources.insert(0x1d52_be3e, vec![20_000; eco * eco]);
            let half = side_meters as f32 / 2.0;
            let cities = if side_meters == 2048 {
                vec![CitySpec {
                    uid: 1026,
                    x: 0.0,
                    y: 0.0,
                    name_zh: "单城".into(),
                    name_en: "Solo".into(),
                    wind_angle_deg: None,
                }]
            } else {
                vec![
                    CitySpec {
                        uid: 1026,
                        x: -1024.0,
                        y: 0.0,
                        name_zh: "西城".into(),
                        name_en: "West".into(),
                        wind_angle_deg: None,
                    },
                    CitySpec {
                        uid: 1027,
                        x: 1024.0,
                        y: 0.0,
                        name_zh: "东城".into(),
                        name_en: "East".into(),
                        wind_angle_deg: None,
                    },
                ]
            };
            let routes = vec![Route {
                entry_id: HIGHWAY_GROUND,
                vertices: vec![[-half, 0.0, -850.0], [half, 0.0, -850.0]],
            }];
            let spec = RegionSpec {
                side_meters,
                sea_level: -870.0,
                raw_per_meter: 32.0,
                air: false,
                heights: &heights,
                resources: &resources,
                routes: &routes,
                region_labels: [
                    format!("Region {side_meters}"),
                    "Multi-scale validation".into(),
                    "West".into(),
                    "Highway connected".into(),
                ],
                cities: &cities,
                city_zooms: &[],
            };
            let built = build(&sources, &spec).unwrap();
            let tmp = std::env::temp_dir().join(format!(
                "openscp-scale-{side_meters}-{}.package",
                std::process::id()
            ));
            std::fs::write(&tmp, &built.map).unwrap();
            let pkg = Package::open(&tmp).unwrap();
            assert_eq!(crate::runtime_contract::inspect(&pkg).unwrap(), vec![]);
            let expected_visible = side_meters.clamp(4096, 32768) as f32;
            assert_eq!(
                sc_properties::region_3d::region_visible_size(&pkg, region_group()),
                expected_visible
            );
            let (uids, _, _) = sc_properties::region_3d::plot_table(&pkg, region_group()).unwrap();
            assert_eq!(uids.len(), cities.len());
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

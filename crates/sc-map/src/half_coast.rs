//! Complete verified Half Coast recipe, assembled from retail inputs, never a
//! deployed package. The old coastal generator remains byte-for-byte unchanged.
use crate::transport::{Route, encode_paths};
use dbpf::{OverlayEntry, Package, ResourceId};
use sc_properties::region_authoring::{CoastalRegionSpec, RetailSources, build_coastal_region};
use std::io::Read;

pub const RECIPE: &str = "half-coast-8192-r22-forest-v1";
pub const GOLDEN_SHA256: &str = "b4006bba97f5b26e34b072e91ed68b8156670e2ff8fedf19429923cc203fccc1";
fn id(t: u32, g: u32, i: u32) -> ResourceId {
    ResourceId {
        type_id: t,
        group: g,
        instance: i,
    }
}
fn read(package: &Package, key: ResourceId) -> Result<Vec<u8>, String> {
    package
        .read(
            package
                .entry(key)
                .ok_or_else(|| format!("Missing recipe input {key}"))?,
        )
        .map_err(|e| e.to_string())
}
fn unpack(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(128 * 1024 * 1024 + 1)
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    if out.len() > 128 * 1024 * 1024 {
        return Err("Bootstrap decompression limit".into());
    }
    Ok(out)
}
/// The verified Python delivery uses zlib level 9 and a deterministic gzip header.
/// A pinned Rust zlib encoder avoids changing the legacy flate2 backend.
fn gzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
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
/// Native shared-junction R2.2 recipe. Water and boat portal use sea level +7m.
pub fn routes() -> Vec<Route> {
    let line = |entry_id, x: f32, ys: Vec<i32>, z: f32| Route {
        entry_id,
        vertices: ys.into_iter().map(|y| [x, y as f32, z]).collect(),
    };
    let shore: std::collections::BTreeSet<_> = [-3900, 3900]
        .into_iter()
        .chain((-3840..=3840).step_by(256))
        .collect();
    vec![
        line(
            0x017a430a,
            2048.,
            (-4096..=4096).step_by(256).collect(),
            -846.,
        ),
        line(0xf2c46aa3, -220., (-4096..=0).step_by(256).collect(), -863.),
        line(0xf2c46aa3, -220., (0..=4096).step_by(256).collect(), -863.),
        line(
            0x04f90ccd,
            -64.,
            shore.iter().rev().copied().filter(|&y| y <= 0).collect(),
            -863.,
        ),
        line(
            0x04f90ccd,
            -64.,
            shore.iter().rev().copied().filter(|&y| y >= 0).collect(),
            -863.,
        ),
        Route {
            entry_id: 0xf2c46aa3,
            vertices: vec![[-1024., 0., -863.], [-220., 0., -863.]],
        },
        Route {
            entry_id: 0x04f90ccd,
            vertices: vec![[-220., 0., -863.], [-64., 0., -863.]],
        },
        line(
            0x7b7a0394,
            2112.,
            [-4032]
                .into_iter()
                .chain((-3840..=4096).step_by(256))
                .collect(),
            -846.,
        ),
    ]
}
/// Separate shared UI providers; callers keep one installed instance of each.
pub struct Build {
    pub map: Vec<u8>,
    pub ui: Vec<OverlayEntry>,
}

/// Bootstrap controllers of the recipe's own 8192 m city box.
pub const STARTERS: [(u32, u32, [f32; 3]); 11] = [
    (0, 0xe9708da6, [0., 0., 0.]),
    (2, 0xead38a03, [0., 0., -846.]),
    (8, 0xfdc12539, [0., 0., -200.]),
    (25, 0x9085e5ac, [1600., -1856., -846.]),
    (11, 0xf9cb4467, [0., -4000., -55.3]),
    (12, 0xc557a5d1, [0., 4000., -55.3]),
    (15, 0x4109a3cd, [2048., 0., 244.7]),
    (16, 0xa70fd2ca, [2048., -4032., -846.]),
    (17, 0xa30b4f58, [2112., -4032., -846.]),
    (18, 0xb9426eca, [-1024., 0., -863.]),
    (19, 0xc069767c, [2048., 3800., -155.3]),
];
/// Half extent handed to the bootstrap writer for an 8192 m box.
const PLOT_HALF: f32 = 4096.;

pub fn build(sources: &RetailSources<'_>, spec: CoastalRegionSpec) -> Result<Build, String> {
    let base = build_coastal_region(sources, spec)?;
    overlay(sources, &base, &routes(), &STARTERS, PLOT_HALF, PLOT_HALF)
}

/// Apply the verified overlay (city bootstrap, native paths, map card, swarm
/// bounds) to an assembled region package with an explicit route set. The
/// built-in recipe passes its own lanes; the editor compiler passes authored ones.
/// Rail and water transport are advertised on the map card only when the map
/// carries them; a map with no rail route must not claim rail support.
pub fn transport_flags(routes: &[Route]) -> (bool, bool) {
    let rail = routes
        .iter()
        .any(|route| crate::transport::is_rail_entry(route.entry_id));
    let shipping = routes
        .iter()
        .any(|route| [0xf2c4_6aa3, 0x04f9_0ccd].contains(&route.entry_id));
    (rail, shipping)
}

pub fn overlay(
    sources: &RetailSources<'_>,
    base: &[u8],
    routes: &[Route],
    starters: &[(u32, u32, [f32; 3])],
    plot_half: f32,
    plot_half_height: f32,
) -> Result<Build, String> {
    let paths = encode_paths(routes)?;
    overlay_with_paths(sources, base, routes, &paths, starters, plot_half, plot_half_height)
}

/// Same overlay with caller-supplied path bytes (the map editor's C1 tangent encoding).
pub fn overlay_with_paths(
    sources: &RetailSources<'_>,
    base: &[u8],
    routes: &[Route],
    paths: &[u8],
    starters: &[(u32, u32, [f32; 3])],
    plot_half: f32,
    plot_half_height: f32,
) -> Result<Build, String> {
    overlay_with_paths_and_units(
        sources, base, routes, paths, starters, &[], plot_half, plot_half_height,
    )
}

/// Like [`overlay_with_paths`] but also authors extra units cloned from a donor record.
/// The map builder passes the region edge marker (`0x22DD0345`) here.
pub fn overlay_with_paths_and_units(
    sources: &RetailSources<'_>,
    base: &[u8],
    routes: &[Route],
    paths: &[u8],
    starters: &[(u32, u32, [f32; 3])],
    extra: &[(u32, u32, u32, [f32; 3])],
    plot_half: f32,
    plot_half_height: f32,
) -> Result<Build, String> {
    // Parse in memory without writing a staging or reference package.
    let package = dbpf::memory::entries(base).map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    let mut ui = Vec::new();
    let city = id(0x08068aed, 0x77fa899e, 0x031bdb87);
    for entry in package {
        let mut data = entry.data;
        if entry.id == city {
            let donor = unpack(&read(sources.ep1, id(0x08068aed, 0xdacb5a49, 0x031bdb87))?)?;
            let mut raw = sc_properties::region_state::authoring::assemble_new_city_with_units(
                &unpack(&data)?,
                &donor,
                starters,
                extra,
                plot_half,
                plot_half_height,
                paths,
            )?;
            crate::deposit_bins::apply(&mut raw)?;
            data = gzip(&raw)?;
        }
        if entry.id.type_id == 0x67771f5c
            && entry.id.group == 0x40464200
            && [0x696447ea, 0x7ccc548c].contains(&entry.id.instance)
        {
            let script = String::from_utf8(data).map_err(|e| e.to_string())?;
            let start = script
                .find("OpenSCPHalfCoast:{Enabled:1,")
                .ok_or("Missing map UI card")?;
            let end = start
                + script[start..]
                    .find("resources:[]}}}")
                    .ok_or("Invalid map UI card")?;
            let card = &script[start..end];
            let marker = "rail:\"false\",shipping:\"false\"";
            if card.matches(marker).count() != 1 {
                return Err("Map UI transport flags mismatch".into());
            }
            // The card advertises exactly the transport the map actually carries.
            let (rail, shipping) = transport_flags(routes);
            let data = format!(
                "{}{}{}",
                &script[..start],
                card.replace(marker, &format!("rail:\"{rail}\",shipping:\"{shipping}\"")),
                &script[end..]
            )
            .into_bytes();
            ui.push(OverlayEntry::new(entry.id, data));
        } else {
            entries.push(OverlayEntry::new(entry.id, data));
        }
    }
    for group in 0x40804300..=0x40804302 {
        let key = id(0xea5118b0, group, 0x622b9cd7);
        entries.push(OverlayEntry::new(
            key,
            crate::swarm_bounds::expand(&read(sources.app, key)?, 4096.)?,
        ));
    }
    Ok(Build {
        map: write_delivery(&base[..96], &entries)?,
        ui,
    })
}
/// Bake the same authored highways into the region and city bootstraps.
pub fn authored_region_highways(map:&[u8], routes:&[Route])->Result<Vec<u8>,String>{
    let roads=highway_routes(routes);
    let encoded=encode_paths(&roads)?;
    authored_region_highways_with_paths(map, &encoded, roads.iter().map(|r|r.vertices.len()-1).sum())
}

/// C1 tangent variant used by the map editor build.
pub fn authored_region_highways_smooth(map:&[u8], routes:&[Route])->Result<Vec<u8>,String>{
    let roads=highway_routes(routes);
    let encoded=crate::transport::encode_paths_smooth(&roads)?;
    authored_region_highways_with_paths(map, &encoded, roads.iter().map(|r|r.vertices.len()-1).sum())
}

fn highway_routes(routes:&[Route])->Vec<Route>{
    routes.iter().filter(|r|crate::interchange::regional(r.entry_id)).cloned().collect()
}

fn authored_region_highways_with_paths(map:&[u8], encoded:&[u8], expected:usize)->Result<Vec<u8>,String>{
    let mut rows=dbpf::memory::entries(map).map_err(|e|e.to_string())?;
    let row=rows.iter_mut().find(|r|r.id==id(0x08068aed,0x77fa899e,0x7439cb9c)).ok_or("Missing region path table")?;
    let raw=sc_properties::region_state::authoring::replace_region_paths(&unpack(&row.data)?,encoded)?;
    let decoded=sc_properties::region_state::read_state(&raw)?;
    if decoded.curves.len()!=expected {return Err("Regional highway segment count mismatch".into());}
    row.data=gzip(&raw)?;
    write_delivery(&map[..96],&rows)
}
/// Preserve the historical delivery's header and end-index/commit=1 encoding.
/// This is deliberately separate from the frozen general DBPF writer.
fn write_delivery(header: &[u8], entries: &[OverlayEntry]) -> Result<Vec<u8>, String> {
    let mut rows = entries.to_vec();
    rows.sort_by_key(|e| (e.id.type_id, e.id.group, e.id.instance));
    if rows.windows(2).any(|p| p[0].id == p[1].id) {
        return Err("Duplicate recipe resource".into());
    }
    let mut out = header.to_vec();
    let mut index = Vec::new();
    index.extend(4u32.to_le_bytes());
    index.extend(0u32.to_le_bytes());
    for row in rows {
        let length = u32::try_from(row.data.len()).map_err(|_| "Resource too large")?;
        if length > 0x7fffffff {
            return Err("Resource too large".into());
        }
        let offset = u32::try_from(out.len()).map_err(|_| "Package too large")?;
        for value in [
            row.id.type_id,
            row.id.group,
            row.id.instance,
            offset,
            length | 0x80000000,
            length,
        ] {
            index.extend(value.to_le_bytes());
        }
        index.extend(0i16.to_le_bytes());
        index.extend(1u16.to_le_bytes());
        out.extend(row.data);
    }
    let offset = u32::try_from(out.len()).map_err(|_| "Package too large")?;
    out[36..40].copy_from_slice(&(entries.len() as u32).to_le_bytes());
    out[44..48].copy_from_slice(&(index.len() as u32).to_le_bytes());
    out[64..68].copy_from_slice(&offset.to_le_bytes());
    out.extend(index);
    Ok(out)
}

/// Final map writer for schema compilation, using the verified delivery layout.
pub fn write_overlay(entries: &[OverlayEntry]) -> Result<Vec<u8>, String> {
    let empty = dbpf::write_uncompressed_overlay(&[]).map_err(|e| e.to_string())?;
    write_delivery(&empty[..96], entries)
}

/// Localized project labels use the exact original BOM/CRLF/table key ordering.
pub fn with_labels(mut built: Build, labels: &[String; 4]) -> Result<Build, String> {
    if labels.iter().any(|s| s.trim().is_empty()) {
        return Err("Empty map label".into());
    }
    let mut entries = dbpf::memory::entries(&built.map).map_err(|e| e.to_string())?;
    let entry = entries
        .iter_mut()
        .find(|e| e.id.type_id == 0x0a98eaf0 && e.id.instance == 0x477a301c)
        .ok_or("Missing map locale table")?;
    let keys = [0x384614f4u32, 0x2d9fdcc1, 0x944da9f3, 0xffed1a1c];
    let mut text = String::from("\u{feff}{\r\n");
    for (i, (key, label)) in keys.iter().zip(labels).enumerate() {
        text.push_str(&format!(
            "    \"0x{key:08x}\": {}{}\r\n",
            serde_json::to_string(label).map_err(|e| e.to_string())?,
            if i == 3 { "" } else { "," }
        ));
    }
    text.push_str("}\r\n");
    entry.data = text.into_bytes();
    built.map = write_overlay(&entries)?;
    Ok(built)
}

/// Update only the map registry in effective shared UI providers, preserving
/// launcher settings and the complete existing panel bundle byte-for-byte.
pub fn with_shared_ui(
    mut built: Build,
    launcher: &Package,
    panel: &Package,
) -> Result<Build, String> {
    if built.ui.len() != 2
        || built.ui[0].id.instance != 0x696447ea
        || built.ui[1].id.instance != 0x7ccc548c
    {
        return Err("Incomplete shared UI provider set".into());
    }
    let marker = "OpenSCPHalfCoast:{Enabled:1,";
    let anchor = "CapeTrinity:{Enabled:1,regionName:";
    for (resource, source) in built.ui.iter_mut().zip([launcher, panel]) {
        let generated = std::str::from_utf8(&resource.data).map_err(|e| e.to_string())?;
        let start = generated.find(marker).ok_or("Missing generated map card")?;
        let end = start
            + generated[start..]
                .find(anchor)
                .ok_or("Missing generated card boundary")?;
        let card = &generated[start..end];
        let effective = read(source, resource.id)?;
        let text = std::str::from_utf8(&effective).map_err(|e| e.to_string())?;
        if text.matches(anchor).count() != 1 || text.matches(marker).count() > 1 {
            return Err("Ambiguous effective shared UI registry".into());
        }
        let at = text
            .find(marker)
            .unwrap_or_else(|| text.find(anchor).unwrap());
        let stop = if text[at..].starts_with(marker) {
            at + text[at..]
                .find(anchor)
                .ok_or("Missing effective card boundary")?
        } else {
            at
        };
        resource.data = format!("{}{}{}", &text[..at], card, &text[stop..]).into_bytes();
    }
    Ok(built)
}


/// Only the saved 8K editor recipe calls this, before namespacing. The v17
/// template predates offline play. Stock cities select the current script
/// revision on creation, but an isolated script ID has no stock upgrade chain.
pub fn bind_offline_city_rules(map: &[u8]) -> Result<Vec<u8>, String> {
    bind_city_revision(map, crate::native_8k::SCRIPT_VERSION)
}

pub const CITY_SCRIPT: u32 = 0x622b9cd7;

pub fn bind_city_revision(map: &[u8], revision: u32) -> Result<Vec<u8>, String> {
    let mut rows = dbpf::memory::entries(map).map_err(|e|e.to_string())?;
    let city = rows.iter_mut().find(|r|r.id==id(0x08068aed,0x77fa899e,0x031bdb87))
        .ok_or("Missing authored city before script selection")?;
    let mut state = unpack(&city.data)?;
    let expected = [17u32,CITY_SCRIPT,257365692].map(u32::to_be_bytes).concat();
    if !state.starts_with(&expected) {
        return Err("Unrecognized new-city script binding".into());
    }
    state[8..12].copy_from_slice(&revision.to_be_bytes());
    city.data = gzip(&state)?;
    write_overlay(&rows)
}

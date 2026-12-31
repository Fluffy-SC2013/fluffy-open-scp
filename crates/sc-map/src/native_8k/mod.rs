//! Finalize authored single-city 8K maps after identity isolation.
mod baseline;
mod link_graphics;
mod region_border;
pub use link_graphics::link_graphics_source;
mod utilities;
pub use utilities::utility_entry;
pub mod release;
pub mod ratings;
mod discovery;
pub use discovery::verify_discovery;
mod approaches;
pub use approaches::validate_highway_ends;
pub mod dataview;
use dbpf::{OverlayEntry, Package, ResourceId};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Read;

pub const CONTRACT: &str = "openscp.native-8k/2026-12-14-r12";
pub const SCRIPT_VERSION: u32 = 287_520_926;
pub const ACCEPTED_MAP_SHA256: &str =
    "408ea3ff6ba535fa6c3240aa1675922d35baccf8f7a92e899e11f4daf23c4978";
pub const ACCEPTED_RUNTIME_SHA256: &str =
    "5b4d509a5a6cabda138db1ae47ae83453c3b6b84c1f9326825d6a7c2409ef0ae";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub release_checks: &'static str,
    pub contract: &'static str,
    pub baseline_map_sha256: &'static str,
    pub output_game_acceptance: &'static str,
    pub map_sha256: String,
    pub runtime_sha256: String,
    pub cities: Vec<crate::runtime_contract::City>,
    pub preserved_resource_count: usize,
    pub contour_variants: usize,
    pub highway_traffic_starters: usize,
    pub city_highway_utility_paths: usize,
    pub highway_connection_controllers: usize,
    pub script_version: u32,
    pub confirmed_baseline: Vec<&'static str>,
    pub pending_game_acceptance: Vec<&'static str>,
}
pub struct Artifact {
    pub map: Vec<u8>,
    pub shared_runtime: Vec<u8>,
    pub receipt: Receipt,
}
fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn read(p: &Package, id: ResourceId) -> Result<Vec<u8>, String> {
    p.read(
        p.entry(id)
            .ok_or(format!("Missing 8K contract resource {id:?}"))?,
    )
    .map_err(|e| e.to_string())
}
fn unpack(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = vec![];
    flate2::read::GzDecoder::new(bytes)
        .take(128 * 1024 * 1024 + 1)
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    if out.len() > 128 * 1024 * 1024 {
        return Err("8K bootstrap exceeds limit".into());
    }
    Ok(out)
}
fn properties_unchanged_except(before: &[u8], after: &[u8], allowed: &[u32]) -> Result<(), String> {
    let strip = |b: &[u8]| -> Result<Vec<u8>, String> {
        let mut p = sc_properties::PropertyFile::parse(b).map_err(|e| e.to_string())?;
        p.values.retain(|p| !allowed.contains(&p.hash));
        p.encode_canonical().map_err(|e| e.to_string())
    };
    if strip(before)? != strip(after)? {
        return Err("Original non-spatial properties changed".into());
    }
    Ok(())
}

/// Builds from the original authored map (before native_scripts::isolate).
/// No EXE input, game installation mutation, save mutation, or editor dependency.
pub fn process(
    source: &Package,
    scripts: &Package,
    game: &Package,
    app: &Package,
    runtime: &[u8],
    namespace: &str,
) -> Result<Artifact, String> {
    if sha(runtime) != ACCEPTED_RUNTIME_SHA256 {
        return Err("Unvalidated 8K shared runtime revision".into());
    }
    let cities = crate::runtime_contract::inspect(source)?;
    if cities.len() != 1 || cities.iter().any(|c| c.width != 8192 || c.height != 8192) {
        return Err("Frozen native 8K recipe requires exactly one 8192-square city".into());
    }
    let script_version = crate::native_scripts::city_revision(scripts, crate::half_coast::CITY_SCRIPT)?;
    let mut city_ids = Vec::new();
    let mut link_art = None;
    let mut highway_traffic_starters = 0;
    let mut highway_connection_controllers = 0;
    for binding in sc_properties::region_bootstrap::catalog(source)? {
        for (uid, k) in binding.sites.into_iter().filter(|(u, _)| u != "0") {
            let id = ResourceId {
                type_id: k.type_id,
                group: k.group,
                instance: k.instance,
            };
            let raw = unpack(&read(source, id)?)?;
            if raw.get(8..12) != Some(script_version.to_be_bytes().as_slice()) {
                return Err("City bootstrap and supplied simulation script revisions differ".into());
            }
            let (state, paths) = utilities::Bindings::inspect(&raw, cities[0].environment)?;
            if state.maps.is_empty()
                || state
                    .maps
                    .iter()
                    .any(|m| m.size != 512 || m.values.len() != 512 * 512)
            {
                return Err("8K simulation fields must retain 16-metre cells (512 square)".into());
            }
            let highway = state
                .curves
                .iter()
                .any(|c| crate::transport::is_highway_entry(c.entry_id));
            let rail = state
                .curves
                .iter()
                .any(|c| crate::transport::is_rail_entry(c.entry_id));
            for (required, entry) in [
                (highway, 0xa70fd2ca),
                (highway, 0x22dd0345),
                (rail, 0xa30b4f58),
            ] {
                if required && !state.units.iter().any(|u| u.id == entry) {
                    return Err(format!("Missing original transport unit {entry:08x}"));
                }
            }
            if highway {
                use sc_properties::region_state::highway_traffic::{CONNECTION, STARTER, connections, placements};
                let expected = placements(&state, 4096., 4096.)?;
                let controllers: Vec<_> = state.units.iter().filter(|u| u.id == CONNECTION)
                    .map(|u| (u.position, u.rotation)).collect();
                if controllers != connections(&state, &expected,4096.,4096.)? {
                    return Err("Missing or misplaced ambient traffic controller".into());
                }
                let actual: Vec<_> = state.units.iter().filter(|u|u.id==STARTER)
                    .map(|u|(u.position,u.rotation)).collect();
                // placements validates both lateral spawn points on the same side
                // of the border as their starter (including old exterior paths).
                if actual.is_empty() || actual != expected {
                    return Err("Missing or misplaced regional highway traffic starter".into());
                }
                highway_traffic_starters += actual.len();
                highway_connection_controllers += controllers.len();
            }
            if state.units.iter().any(|u| u.id == crate::great_works::LOCAL_LINK) {
                link_art = Some(link_graphics::Binding::prepare(&raw, game, source)?);
            }
            city_ids.push((id, uid, raw, paths));
        }
    }
    // Retain the accepted collision/road stamp/height sampling resource family.
    let surface = crate::runtime_targets::surface_entries(app, 8192)?;
    let retail_pixel = surface.iter().any(|e| e.id.group == 0x40212004
        && e.id.instance == 0 && sha(&e.data) == baseline::RETAIL_PIXEL[0]);
    for (group, hashes) in baseline::SURFACE {
        let hashes = if group == 0x40212004 && retail_pixel { baseline::RETAIL_PIXEL } else { hashes };
        for (quality, expected) in hashes.into_iter().enumerate() {
            let id = ResourceId {
                type_id: 0x0469a3f7,
                group,
                instance: quality as u32,
            };
            if sha(&read(source, id)?) != expected
                || !surface.iter().any(|e| e.id == id && sha(&e.data) == expected) {
                return Err(format!("8K surface baseline differs: {id:?}"));
            }
        }
    }
    for expected in &surface {
        let actual = read(source, expected.id)?;
        let stock = read(app, expected.id)?;
        if actual.len() != expected.data.len()
            || stock.len() != expected.data.len()
            || stock
                .iter()
                .zip(&expected.data)
                .enumerate()
                .any(|(i, (a, b))| a != b && actual[i] != *b)
        {
            return Err(format!(
                "Required 8K surface fix missing: {:?}",
                expected.id
            ));
        }
    }
    let isolated = crate::native_scripts::isolate_with_city_paths(
        source, scripts, game, namespace, |id, raw| {
            let (_, _, _, paths) = city_ids.iter().find(|(key, ..)| *key == id)
                .ok_or("Unregistered city bootstrap")?;
            paths.bind(raw)?;
            if let Some(binding) = &link_art {
                binding.bind(raw)?;
            }
            Ok(())
        },
    )?;
    let mut rows = dbpf::memory::entries(&isolated).map_err(|e| e.to_string())?;
    region_border::bind(&mut rows)?;
    let roads = utilities::entries(city_ids.iter().map(|(_, _, _, paths)| paths), scripts, game, source)?;
    rows.extend(roads.iter().cloned());
    if let Some(binding) = &link_art {
        rows.push(binding.art.clone());
    }
    let mut changed = Vec::new();
    for row in &mut rows {
        if row.id.type_id == 0x0469a3f7 && row.id.group == 0x40212004 {
            row.data = dataview::patch(&row.data)?;
            changed.push(row.id);
        }
    }
    if changed.len() != 4 {
        return Err("Incomplete four-quality contour library".into());
    }
    let map = crate::half_coast::write_overlay(
        &rows
            .into_iter()
            .map(|r| OverlayEntry::new(r.id, r.data))
            .collect::<Vec<_>>(),
    )?;
    release::verify(&map, cities[0].environment)?;
    let check = dbpf::memory::entries(&map).map_err(|e| e.to_string())?;
    let get = |id: ResourceId| {
        check
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.data.as_slice())
            .ok_or("8K output resource missing".to_string())
    };
    for road in &roads {
        if get(road.id)? != road.data {
            return Err("City highway utility property failed readback".into());
        }
    }
    if let Some(binding) = &link_art {
        if get(binding.art.id)? != binding.art.data {
            return Err("mapEditor.invalidExpandedOutput".into());
        }
    }
    let mut preserved = 0;
    for e in source.entries() {
        let actual = get(e.id)?;
        if changed.contains(&e.id) {
            if actual != dataview::patch(&read(source, e.id)?)? {
                return Err("Contour readback differs".into());
            }
        } else if let Some((_, uid, before, paths)) = city_ids.iter().find(|(id, ..)| *id == e.id) {
            let mut after = unpack(actual)?;
            // Require every private ID at its decoded live slot before comparing
            // all source bytes, including the incidence rings and portal units.
            paths.restore_checked(&mut after)?;
            if let Some(binding) = &link_art {
                binding.restore_checked(&mut after)?;
            }
            if before[..4] != after[..4] || before[8..] != after[8..] {
                return Err("Native city state changed beyond script identity".into());
            }
            let script =
                sc_properties::region_3d::fnv1_lower(&format!("{namespace}_city_{uid}_scripts"));
            if after[4..8] != script.to_be_bytes() {
                return Err("Wrong private script binding".into());
            }
            let original = u32::from_be_bytes(before[4..8].try_into().unwrap());
            let rules = ResourceId {
                type_id: 0x08068aeb,
                group: 0x40800200,
                instance: script,
            };
            if get(rules)?
                != read(
                    scripts,
                    ResourceId {
                        instance: original,
                        ..rules
                    },
                )?
            {
                return Err("Original compiled simulation rules not preserved".into());
            }
            let sim_id = ResourceId {
                type_id: 0x00b1b104,
                group: 0x40800200,
                instance: original,
            };
            let old_sim = read(scripts, sim_id)?;
            properties_unchanged_except(
                &old_sim,
                get(ResourceId {
                    instance: script,
                    ..sim_id
                })?,
                &[0x0d4ae7fe, 0x07e0ac05, 0x0c947abc],
            )?;
            let prop = sc_properties::PropertyFile::parse(&old_sim).map_err(|e| e.to_string())?;
            let Some(sc_properties::Kind::Scalar(sc_properties::Value::Key(k))) =
                prop.get(0x0c947abc).map(|p| &p.kind)
            else {
                return Err("Missing original graphics binding".into());
            };
            let graphics = ResourceId {
                type_id: 0x00b1b104,
                group: k.group,
                instance: k.instance,
            };
            properties_unchanged_except(
                &read(game, graphics)?,
                get(ResourceId {
                    instance: script,
                    ..graphics
                })?,
                region_border::SPATIAL,
            )?;
        } else {
            if actual != read(source, e.id)? {
                return Err(format!("Unapproved native 8K resource change: {:?}", e.id));
            }
            preserved += 1;
        }
    }
    let receipt = Receipt {
        release_checks: release::CONTRACT,
        contract: CONTRACT,
        baseline_map_sha256: ACCEPTED_MAP_SHA256,
        output_game_acceptance: "pending",
        map_sha256: sha(&map),
        runtime_sha256: sha(runtime),
        cities,
        preserved_resource_count: preserved,
        contour_variants: 16,
        highway_traffic_starters,
        city_highway_utility_paths: city_ids.iter().map(|(_, _, _, paths)| paths.len()).sum(),
        highway_connection_controllers,
        script_version,
        confirmed_baseline: vec![
            "central duplicate terrain removed",
            "building placement and ground rendering",
            "RCI zone drawing",
            "train spawning",
            "regional connection indicator",
            "wind coverage",
        ],
        pending_game_acceptance: vec![
            "statistical overlays on the new map",
            "road heights",
            "water, power and sewage across city highways and interchanges",
            "initial highway traffic, global market deliveries and commuting",
            "full building operation and RCI growth",
        ],
    };
    Ok(Artifact {
        map,
        shared_runtime: runtime.to_vec(),
        receipt,
    })
}

pub const RUNTIME: &[u8] = include_bytes!("d3d9.dll");

/// One descriptor per archive. Never export the author's local diagnostic paths.
pub fn descriptor(cities: &[crate::runtime_contract::City]) -> Result<Option<String>, String> {
    if !cities.iter().any(|c| c.width == 8192 && c.height == 8192) {
        return Ok(None);
    }
    if cities.len() != 1 || cities[0].environment == 0 || sha(RUNTIME) != ACCEPTED_RUNTIME_SHA256 {
        return Err("Invalid native 8K runtime contract".into());
    }
    Ok(Some(format!("[map]\r\nenvironment=0x{:08x}\r\nwidth=8192\r\n", cities[0].environment)))
}

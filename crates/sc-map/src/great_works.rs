//! Native, unbuilt Great Works sites for a full-width 8192 m CityBox.
//! The launcher uses map.greatWorks for both the save browser and the isometric
//! map. The simulation instead uses two bootstraps and the two ROUTES tables.
use crate::transport::{HIGHWAY_GROUND, Route};
use dbpf::{OverlayEntry, Package};
use serde_json::{Value, json};

#[cfg(test)]
mod tests;
mod units;

pub const ACCESS: u32 = 0xbfe0_1791;
pub(crate) const LOCAL_LINK: u32 = 0x8c21_4a11;
const BAD: &str = "mapEditor.invalidGreatWork";
const DISCONNECTED: &str = "mapEditor.greatWorkAccess";
const MALFORMED: &str = "mapEditor.invalidExpandedOutput";
const HALF: f32 = 4096.;
const CITY_UID: u32 = 1026;
const WORK_UID: u32 = 1031;
const LINK_UID: u32 = 1079;
const REGION: u32 = 0x7439_cb9c;
const CITY: u32 = 0x031b_db87;
const META: u32 = 0x4529_f96f;
const ROUTES: u32 = 0xf9b1_9bd3;
const BOOT: u32 = 0x0806_8aed;

pub struct Placement {
    site: [f32; 3],
    junction: [f32; 3],
    axis: [f32; 2],
}

fn inside([x, y]: [f32; 2]) -> bool {
    x.abs() <= HALF && y.abs() <= HALF
}

/// Add the same ground spur in the live preview and the exported path sets.
/// Only the compiled route copy is split. Reusing the exact junction vertex
/// makes encode_paths_smooth write one shared point with an incidence ring.
pub fn connect(
    routes: &mut Vec<Route>,
    [x, y]: [f32; 2],
    sea: f32,
    height: impl Fn(f32, f32) -> f32,
) -> Result<Placement, String> {
    if !inside([x, y]) || !sea.is_finite() {
        return Err(BAD.into());
    }
    let z = height(x, y);
    if !z.is_finite() || z < sea {
        return Err(BAD.into());
    }
    let mut candidates = Vec::new();
    let mut degree = std::collections::BTreeMap::new();
    let key = |v: [f32; 3]| v.map(|f| if f == 0. { 0 } else { f.to_bits() });
    for (i, r) in routes.iter().enumerate() {
        for (j, pair) in r.vertices.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            for p in [a, b] {
                *degree.entry(key(p)).or_insert(0u32) += 1;
            }
            if r.entry_id != HIGHWAY_GROUND || !inside([a[0], a[1]]) || !inside([b[0], b[1]]) {
                continue;
            }
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dy);
            if len < 0.01 {
                continue;
            }
            let t = (((x - a[0]) * dx + (y - a[1]) * dy) / (len * len)).clamp(0., 1.);
            // Keep the end stubs at the region boundary clear of junctions.
            let inset = (16. / len).min(0.5);
            let t = t.clamp(
                if j == 0 { inset } else { 0. },
                if j + 2 == r.vertices.len() {
                    1. - inset
                } else {
                    1.
                },
            );
            let (junction, insert) = if t * len < 1. && j != 0 {
                (a, false)
            } else if (1. - t) * len < 1. && j + 2 != r.vertices.len() {
                (b, false)
            } else {
                (std::array::from_fn(|k| a[k] + t * (b[k] - a[k])), true)
            };
            let distance = (x - junction[0]).hypot(y - junction[1]);
            if distance.is_finite() && distance >= 1. && junction[2] >= sea {
                candidates.push((distance, i, j, junction, insert));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (distance, i, j, junction, insert) in candidates {
        if degree.get(&key(junction)).copied().unwrap_or(0) + if insert { 2 } else { 0 } >= 4 {
            continue;
        }
        let axis = [(x - junction[0]) / distance, (y - junction[1]) / distance];
        let mut vertices = vec![junction];
        // One height sample per native simulation cell. Don't connect over sea.
        let steps = (distance / 16.).ceil() as usize;
        for n in 1..steps {
            let d = distance * n as f32 / steps as f32;
            let (u, v) = (junction[0] + axis[0] * d, junction[1] + axis[1] * d);
            let h = height(u, v);
            if !h.is_finite() || h < sea {
                break;
            }
            vertices.push([u, v, h]);
        }
        if vertices.len() != steps {
            continue;
        }
        let site = [x, y, z];
        vertices.push(site);
        if insert {
            routes[i].vertices.insert(j + 1, junction);
        }
        // EcoPathSet v6 requires every degree-three junction to be the
        // endpoint of all three paths, even at an existing sampled vertex.
        let split = if routes[i].vertices[j] == junction {
            j
        } else {
            j + 1
        };
        let tail = routes[i].vertices[split..].to_vec();
        routes[i].vertices.truncate(split + 1);
        routes.insert(
            i + 1,
            Route {
                entry_id: HIGHWAY_GROUND,
                vertices: tail,
            },
        );
        routes.push(Route {
            entry_id: ACCESS,
            vertices,
        });
        return Ok(Placement {
            site,
            junction,
            axis,
        });
    }
    Err(DISCONNECTED.into())
}

// Preserve Cape Trinity's first pair (including single-site package bytes).
// Each further site gets its own two UIDs above the original high water mark.
fn site_ids(index: usize) -> Result<(u32, u32), String> {
    if index == 0 {
        return Ok((WORK_UID, LINK_UID));
    }
    let offset = u32::try_from(index)
        .ok()
        .and_then(|i| i.checked_mul(2))
        .ok_or(MALFORMED)?;
    let link = LINK_UID.checked_add(offset).ok_or(MALFORMED)?;
    Ok((link - 1, link))
}

fn route_table(count: usize) -> Result<Vec<u8>, String> {
    // Only the city gets a claim slot. Every site and contributor appears in
    // both directions of ROUTES with the same city as the owner.
    let mut units = vec![(CITY_UID, 0xcccc_ccc2)];
    for i in 0..count {
        let (work, link) = site_ids(i)?;
        units.extend([(work, 0xdddd_ddd2), (link, 0xeeee_eee2)]);
    }
    let mut words = vec![0, units.len() as u32];
    for &(uid, tag) in &units {
        words.extend([uid, uid, tag, CITY_UID]);
    }
    words.extend([
        units.len() as u32 + 1,
        CITY_UID,
        2,
        CITY_UID,
        0xcccc_ccc2,
        CITY_UID,
    ]);
    for &(uid, tag) in &units {
        words.extend([CITY_UID, tag, uid, tag, CITY_UID]);
    }
    Ok(words.into_iter().flat_map(u32::to_be_bytes).collect())
}

fn index(rows: &[OverlayEntry], ty: u32, instance: u32) -> Result<usize, String> {
    let mut it = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.id.type_id == ty && r.id.instance == instance);
    let (i, _) = it.next().ok_or(MALFORMED)?;
    if it.next().is_some() {
        return Err(MALFORMED.into());
    }
    Ok(i)
}

fn locations(meta: &Value) -> Result<Vec<[f32; 2]>, String> {
    let sites = meta["map"]["greatWorks"].as_array().ok_or(MALFORMED)?;
    if !sites.is_empty()
        && (meta["map"]["cities"].as_array().map(Vec::len) != Some(1)
            || meta["map"]["cities"][0]["uid"] != "1026"
            || meta["boxes"].as_array().map(Vec::len) != Some(1))
    {
        return Err(MALFORMED.into());
    }
    let mut points = Vec::with_capacity(sites.len());
    for site in sites {
        let point = [
            site["x"].as_f64().ok_or(MALFORMED)? as f32,
            site["y"].as_f64().ok_or(MALFORMED)? as f32,
        ];
        if site["name"] != "Region_GreatWorks_Empty" || !inside(point) || points.contains(&point) {
            return Err(MALFORMED.into());
        }
        points.push(point);
    }
    Ok(points)
}

pub fn install(map: &[u8], ep1: &Package, placement: &Placement) -> Result<Vec<u8>, String> {
    install_all(map, ep1, std::slice::from_ref(placement))
}

pub fn install_all(map: &[u8], ep1: &Package, placements: &[Placement]) -> Result<Vec<u8>, String> {
    if placements.is_empty() {
        return Ok(map.to_vec());
    }
    let mut rows = dbpf::memory::entries(map).map_err(|e| e.to_string())?;
    let meta = index(&rows, 0x0a98_eaf0, META)?;
    let routes = index(&rows, 0x0806_8aee, ROUTES)?;
    let mut data: Value = serde_json::from_slice(&rows[meta].data).map_err(|_| MALFORMED)?;
    if !locations(&data)?.is_empty() || rows[routes].data != [0; 12] {
        return Err(MALFORMED.into());
    }
    data["map"]["greatWorks"] = Value::Array(
        placements
            .iter()
            .map(|p| {
                let [x, y, _] = p.site;
                json!({"name":"Region_GreatWorks_Empty","x":x,"y":y})
            })
            .collect(),
    );
    if !locations(&data)?
        .iter()
        .zip(placements)
        .all(|(point, p)| *point == p.site[..2])
    {
        return Err(MALFORMED.into());
    }
    rows[meta].data = serde_json::to_vec(&data).map_err(|e| e.to_string())?;
    rows[routes].data = route_table(placements.len())?;
    for instance in [REGION, CITY] {
        let i = index(&rows, BOOT, instance)?;
        rows[i].data = units::append(&rows[i].data, ep1, instance, placements)?;
    }
    crate::half_coast::write_overlay(&rows)
}

/// Verify the final, re-keyed map as well as cached release artifacts.
pub(crate) fn verify(rows: &[OverlayEntry]) -> Result<(), String> {
    let meta = index(rows, 0x0a98_eaf0, META)?;
    let data: Value = serde_json::from_slice(&rows[meta].data).map_err(|_| MALFORMED)?;
    let routes = index(rows, 0x0806_8aee, ROUTES)?;
    let points = locations(&data)?;
    if points.is_empty() {
        return if rows[routes].data == [0; 12] {
            Ok(())
        } else {
            Err(MALFORMED.into())
        };
    };
    if rows[routes].data != route_table(points.len())? {
        return Err(MALFORMED.into());
    }
    let inspect = |instance| {
        let row = &rows[index(rows, BOOT, instance)?];
        if row.id.group != rows[meta].id.group || row.id.group != rows[routes].id.group {
            return Err(MALFORMED.into());
        }
        units::verify(&row.data, instance, &points)
    };
    if inspect(REGION)? != inspect(CITY)? {
        return Err(MALFORMED.into());
    }
    Ok(())
}

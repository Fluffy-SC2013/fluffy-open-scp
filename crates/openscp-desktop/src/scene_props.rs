//! One RW4 decode per TGI, with contiguous instance ranges per mesh.
//! Keep the authored unit index stable for selection, undo and serialization.
use super::{Content, Document, Model, Open, Unit};
use glam::{Mat3, Vec3};
use openscp_app::scene_props::{Candidate, Catalog};
use serde_json::Value;
use std::{collections::HashMap, ops::Range, path::Path};

pub struct Template {
    pub model: Model,
    pub instances: Range<u32>,
}
struct Placement {
    unit: usize,
    scale: f32,
    paint: u8,
    tree: bool,
    yaw: Option<f32>,
}
pub struct Props {
    pub templates: Vec<Template>,
    placements: Vec<Placement>,
    pub slots: Vec<Option<u32>>,
}

impl Props {
    pub fn count(&self) -> usize {
        self.placements.len()
    }

    /// A lamp insertion or a path edit can shift Unit ordinals without
    /// changing any prop instances. Keep template ranges and GPU slots intact.
    pub(crate) fn remap_units(&mut self, previous: &[Unit], next: &[Unit]) -> bool {
        if previous.len() == next.len()
            && previous
                .iter()
                .zip(next)
                .all(|(a, b)| a.family.starts_with("props:") == b.family.starts_with("props:"))
        {
            return true;
        }
        let mut slots = vec![None; next.len()];
        let mut mapping = vec![None; previous.len()];
        let mut props = next
            .iter()
            .enumerate()
            .filter(|(_, u)| u.family.starts_with("props:"));
        for (i, _) in previous
            .iter()
            .enumerate()
            .filter(|(_, u)| u.family.starts_with("props:"))
        {
            let Some((j, _)) = props.next() else {
                return false;
            };
            mapping[i] = Some(j);
            slots[j] = self.slots[i];
        }
        if props.next().is_some() {
            return false;
        }
        for placement in &mut self.placements {
            let Some(j) = mapping[placement.unit] else {
                return false;
            };
            placement.unit = j;
        }
        self.slots = slots;
        true
    }

    /// Slot zero belongs to the static building and the untransformed markers.
    pub fn matrix(&self, slot: u32, units: &[Unit], extent: f32) -> [[f32; 4]; 4] {
        let p = &self.placements[(slot - 1) as usize];
        let u = &units[p.unit];
        let mut basis = Mat3::from_cols_array(&u.basis);
        let mut origin = u.position;
        if let Some(yaw) = p.yaw {
            let scale = Vec3::new(
                basis.x_axis.length(),
                basis.y_axis.length(),
                basis.z_axis.length(),
            );
            basis = Mat3::from_rotation_z(yaw) * Mat3::from_diagonal(scale);
        }
        if p.tree {
            origin.z = origin.z.max(0.);
        }
        basis *= p.scale / extent;
        [
            basis.x_axis.extend(u8::from(p.tree) as f32).into(),
            basis.y_axis.extend(p.paint as f32).into(),
            basis.z_axis.extend(0.).into(),
            (origin / extent).extend(1.).into(),
        ]
    }
}

fn number(v: &Value) -> Option<u32> {
    if let Some(n) = v.as_u64() {
        return n.try_into().ok();
    }
    let s = v.as_str()?.trim();
    u32::from_str_radix(
        s.strip_prefix("0x")
            .or_else(|| s.strip_prefix("0X"))
            .unwrap_or(s),
        16,
    )
    .ok()
}
fn direct(v: &Value) -> Option<dbpf::ResourceId> {
    Some(dbpf::ResourceId {
        type_id: number(&v["typeId"])?,
        group: number(&v["group"])?,
        instance: number(&v["instance"])?,
    })
}

// Same two mulberry32 values as getTreeModelObject. JS computes the seed
// in double precision before truncating to 32 bits.
fn tree(seed: u32, index: usize, n: usize) -> (usize, f32) {
    let mut a = (seed as f64 * 2654435761. + index as f64) as u64 as u32;
    let mut rand = || {
        a = a.wrapping_add(0x6d2b79f5);
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t));
        (t ^ (t >> 14)) as f64 / 4294967296.
    };
    (
        (rand() * n as f64) as usize,
        (rand() * std::f64::consts::TAU) as f32,
    )
}

fn decode(
    candidate: &Candidate,
    budget: &mut usize,
    state: Option<&openscp_app::activity::AppState>,
) -> Option<(Model, f32)> {
    let package = &candidate.package;
    let entry = package.entry(candidate.id)?;
    if entry.decompressed_size > 32 * 1024 * 1024 {
        return None;
    }
    let bytes = package.read(entry).ok()?;
    // Native props use baked geometry and the authored pivot. Undo the
    // decoder's normalization only in the instance scale, not on each vertex.
    let doc = Document::decode_resource(
        candidate.id.to_string(),
        &bytes,
        Open::Auto,
        Some((package, state)),
        Some(1.),
    )
    .ok()?;
    let Content::Mesh(model) = doc.content else {
        return None;
    };
    let mut size = std::mem::size_of_val(model.vertices.as_slice());
    for part in &model.parts {
        if let Some(t) = &part.texture {
            size += t.image.len() + std::mem::size_of_val(t.uv.as_slice());
            if let Some(vehicle) = &t.vehicle {
                size += vehicle.auxiliary_bytes();
            }
        }
        if let Some(f) = &part.facade {
            let m = &f.maps;
            size += std::mem::size_of_val(f.vertices.as_slice())
                + m.tint.len()
                + m.palette.len()
                + [&m.normal, &m.interior, &m.shader]
                    .into_iter()
                    .flatten()
                    .map(|t| t.len())
                    .sum::<usize>();
        }
    }
    *budget = budget.checked_sub(size)?;
    Some((model, doc.extent))
}

pub(crate) fn load(json: &Value, units: &[Unit], root: &Path) -> Option<Box<Props>> {
    if json["$schema"] != "openscp.lot-asset/1"
        || !units.iter().any(|u| u.family.starts_with("props:"))
    {
        return None;
    }
    let catalog = Catalog::open(root)?;
    assemble(json, units, catalog, None)
}

/// Consume the Explorer's handles, including any still-live cross-package
/// textures. Missing models fall back to their original slot markers.
pub(crate) fn from_package(
    json: &Value,
    units: &[Unit],
    state: &openscp_app::activity::AppState,
    package_id: u64,
) -> Option<Box<Props>> {
    if !units.iter().any(|u| u.family.starts_with("props:")) {
        return None;
    }
    let catalog = Catalog::from_state(state, package_id)?;
    assemble(json, units, catalog, Some(state))
}

fn assemble(
    json: &Value,
    units: &[Unit],
    catalog: Catalog,
    state: Option<&openscp_app::activity::AppState>,
) -> Option<Box<Props>> {
    let mut resources = HashMap::new();
    let mut cache = HashMap::new();
    let mut groups = Vec::new();
    let mut budget = 512 * 1024 * 1024;
    for (unit, u) in units.iter().enumerate() {
        if !u.family.starts_with("props:") {
            continue;
        }
        let row = &json["units"][u.index];
        if row["visible"] == false {
            continue;
        }
        let id = number(&row["resourceId"]);
        let tgi = direct(&row["modelTgi"]);
        if (!row["modelTgi"].is_null() && tgi.is_none()) || (id.is_none() && tgi.is_none()) {
            continue;
        }
        // Never follow modelPackagePath or trust a previous process's handles.
        // Keep unknown or over-budget units editable through their markers.
        let key = (tgi, id, row["modelPackagePath"].is_null());
        if resources.len() >= 1024 && !resources.contains_key(&key) {
            continue;
        }
        let candidates = resources.entry(key).or_insert_with(|| {
            if let Some(tgi) = tgi {
                if let Some(c) = catalog.direct(tgi) {
                    return vec![c];
                }
                if !key.2 {
                    return vec![];
                }
            }
            id.map_or_else(Vec::new, |id| catalog.resolve(id))
        });
        let Some(first) = candidates.first() else {
            continue;
        };
        let index = row["index"]
            .as_u64()
            .or_else(|| row["slot"].as_u64())
            .map_or(u.index, |v| v as usize);
        let (start, yaw) = if first.tree && tgi.is_none() {
            let (start, yaw) = tree(id.unwrap_or(first.id.instance), index, candidates.len());
            (start, Some(yaw))
        } else {
            (0, None)
        };
        let scale = row["scale"].as_f64().unwrap_or(1.) as f32;
        if !scale.is_finite() {
            continue;
        }
        for c in candidates[start..].iter().chain(&candidates[..start]) {
            let Some(group) = *cache.entry(c.id).or_insert_with(|| {
                let (model, extent) = decode(c, &mut budget, state)?;
                groups.push((model, extent, Vec::new()));
                Some(groups.len() - 1)
            }) else {
                continue;
            };
            let (_, extent, placements) = &mut groups[group];
            placements.push(Placement {
                unit,
                scale: scale * *extent,
                paint: if c.tree {
                    0
                } else {
                    ((index as f64 * 0.618) as usize % 12 + 1) as u8
                },
                tree: c.tree,
                yaw,
            });
            break;
        }
    }
    if groups.is_empty() {
        return None;
    }
    let mut result = Props {
        templates: vec![],
        placements: vec![],
        slots: vec![None; units.len()],
    };
    for (model, _, placements) in groups {
        let start = result.count() as u32 + 1;
        for p in placements {
            result.slots[p.unit] = Some(result.count() as u32 + 1);
            result.placements.push(p);
        }
        result.templates.push(Template {
            model,
            instances: start..result.count() as u32 + 1,
        });
    }
    Some(Box::new(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_props_retain_scale_and_offset_without_baking_translation() {
        let units = [Unit {
            basis: [0., 2., 0., -1., 0., 0., 0., 0., 1.],
            position: Vec3::new(8., 12., -1.),
            index: 0,
            family: "props:0".into(),
        }];
        let mut props = Props {
            templates: vec![],
            slots: vec![Some(1)],
            placements: vec![Placement {
                unit: 0,
                scale: 0.5,
                paint: 6,
                tree: false,
                yaw: None,
            }],
        };
        let m = props.matrix(1, &units, 4.);
        assert_eq!(m[0], [0., 0.25, 0., 0.]);
        assert_eq!(m[1], [-0.125, 0., 0., 6.]);
        assert_eq!(m[3], [2., 3., -0.25, 1.]);
        let (shape, angle) = tree(0x14984c68, 3, 4);
        assert_eq!(shape, 1);
        assert!((angle - 5.198982).abs() < 1e-5);
        props.placements[0].tree = true;
        props.placements[0].yaw = Some(angle);
        let m = props.matrix(1, &units, 4.);
        assert_eq!(m[0][3], 1.);
        assert_eq!(m[3], [2., 3., 0., 1.]);
        assert!((Vec3::from_slice(&m[0]).length() - 0.25).abs() < 1e-6);
    }
}

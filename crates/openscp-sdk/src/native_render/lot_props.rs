//! Static subset of src-tauri/src/prop_models.rs::resolve_one.
//! The host supplies package order, including any explicit EcoGame packages.
use super::{lots::Sources, roads::Batch};
use crate::{
    ResourceId,
    properties::{
        PropertyFile, Value,
        lot_unit::{LotUnit, assemble_units},
    },
    rw4::{self, Mat4, Rw4File, SectionType},
};
use std::collections::{BTreeMap, HashMap};

const RW4: u32 = 0x2f4e681b;
pub(super) const TREES: [u32; 4] = [0x4df43690, 0xc2fbd178, 0x1113b131, 0x89d658df];
#[derive(Clone, Copy)]
enum Model {
    Tree,
    Mesh(u32),
}

pub(super) struct Props<'a> {
    src: Sources<'a>,
    trees: &'a [u32],
    records: HashMap<u32, Vec<ResourceId>>,
    resolved: HashMap<u32, Option<Model>>,
    pub placements: BTreeMap<u32, Vec<Mat4>>,
}
fn key(f: &PropertyFile, hash: u32) -> Option<u32> {
    let p = f.get(hash)?;
    let Value::Key(k) = p.scalar().or_else(|| p.array()?.first())? else {
        return None;
    };
    (k.instance != 0).then_some(k.instance)
}
fn tree_model(models: &[u32], resource: u32, index: usize) -> u32 {
    let palette = if models.is_empty() {
        &TREES[..]
    } else {
        models
    };
    palette[tree_index(resource, index) % palette.len()]
}
#[test]
fn generic_lot_trees_follow_the_regional_palette() {
    let desert = [0x395bdbf2, 0xabad48b2, 0xbf980da1, 0xe2c395b1];
    for index in 0..32 {
        let id = 0x14984c68;
        assert_eq!(
            tree_model(&desert, id, index),
            desert[tree_index(id, index)]
        );
        assert!(TREES.contains(&tree_model(&[], id, index)));
    }
}
fn tree_index(resource: u32, index: usize) -> usize {
    // units.ts seed and propModels.ts mulberry32, including JS number rounding.
    let mut t =
        ((resource as f64 * 2654435761. + index as f64) as u64 as u32).wrapping_add(0x6d2b79f5);
    t = (t ^ (t >> 15)).wrapping_mul(t | 1);
    t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
    ((t ^ (t >> 14)) >> 30) as usize
}
impl<'a> Props<'a> {
    pub fn new(src: Sources<'a>, trees: &'a [u32]) -> Self {
        let mut records = HashMap::<u32, Vec<_>>::new();
        for p in src.0 {
            for e in p.entries().iter().filter(|e| e.id.type_id == 0xb1b104) {
                records.entry(e.id.instance).or_default().push(e.id);
            }
        }
        Self {
            src,
            trees,
            records,
            resolved: HashMap::new(),
            placements: BTreeMap::new(),
        }
    }
    fn files(&self, id: u32) -> impl Iterator<Item = PropertyFile> + '_ {
        self.records
            .get(&id)
            .into_iter()
            .flatten()
            .filter_map(|r| PropertyFile::parse(&self.src.read(*r)?).ok())
    }
    fn resolve(&self, id: u32) -> Option<Model> {
        let mesh = |iid| {
            self.src
                .0
                .iter()
                .any(|p| {
                    p.entry(ResourceId {
                        type_id: RW4,
                        group: 0,
                        instance: iid,
                    })
                    .is_some()
                })
                .then_some(Model::Mesh(iid))
        };
        let mut wrappers = vec![];
        for f in self.files(id) {
            if let Some(model) = key(&f, 0xf9efbb).and_then(mesh) {
                return Some(model);
            }
            if let Some(w) = key(&f, 0xd8c29c3) {
                wrappers.push(w);
            }
        }
        for w in wrappers {
            for f in self.files(w) {
                if let Some(model) = key(&f, 0xf9efbb).and_then(mesh) {
                    return Some(model);
                }
                if f.get(0xc36d30d).is_some() && f.get(0xd8c29cf).is_some() {
                    return Some(Model::Tree);
                }
            }
        }
        mesh(id)
    }
    pub fn add(
        &mut self,
        root: ResourceId,
        file: &PropertyFile,
        world: &[(Mat4, u32, Option<&HashMap<u32, i32>>)],
        budget: &mut usize,
    ) -> Result<(), &'static str> {
        let units = assemble_units(file).units;
        for bin in 0..15 {
            let Some(plan) = super::prop_bins::Plan::read(self.src, root, file, bin) else {
                continue;
            };
            let rows = units
                .iter()
                .filter_map(|u| match u {
                    LotUnit::Prop {
                        index,
                        bin: b,
                        transform: Some(t),
                        scale,
                        resource_id,
                        ..
                    } if *b == bin => Some((*index, t, *scale, *resource_id)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if rows.is_empty() {
                continue;
            }
            for &(matrix, seed, bins) in world {
                let selected = bins.map(|b| plan.select(b, seed, rows.len()));
                for (pos, &(index, t, scale, default)) in rows.iter().enumerate() {
                    let Some(id) = selected.as_ref().map_or(default, |v| v[pos]) else {
                        continue;
                    };
                    *budget = budget.checked_sub(64).ok_or("lot transform budget")?;
                    let m = matrix;
                    let model = if let Some(m) = self.resolved.get(&id) {
                        *m
                    } else {
                        let m = self.resolve(id);
                        self.resolved.insert(id, m);
                        m
                    };
                    let iid = match model {
                        None => continue,
                        Some(Model::Tree) => tree_model(self.trees, id, index),
                        Some(Model::Mesh(i)) => i,
                    };
                    let is_tree = matches!(model, Some(Model::Tree))
                        || TREES.contains(&iid)
                        || self.trees.contains(&iid);
                    // The tree meshes are full-size (~35-51 m). Preserve authored miniature
                    // transforms; a missing/unit scale is the species default.
                    let s = match scale {
                        None | Some(1.) if is_tree && t.matrix[8].abs() >= 0.99 => {
                            0.2 + tree_index(id, index + 1) as f32 / 30.
                        }
                        _ => scale.unwrap_or(1.),
                    };
                    let a = t.matrix;
                    if !s.is_finite() || s <= 0. || !a.iter().all(|v| v.is_finite()) {
                        continue;
                    }
                    let local = [
                        a[0] * s,
                        a[1] * s,
                        a[2] * s,
                        0.,
                        a[3] * s,
                        a[4] * s,
                        a[5] * s,
                        0.,
                        a[6] * s,
                        a[7] * s,
                        a[8] * s,
                        0.,
                        a[9],
                        a[10],
                        if is_tree { a[11].max(0.) } else { a[11] },
                        1.,
                    ];
                    self.placements
                        .entry(iid)
                        .or_default()
                        .push(rw4::mat4_mul(&m, &local));
                }
            }
        }
        Ok(())
    }
}
pub(super) fn model(src: &Sources, id: u32) -> Option<Batch> {
    let data = src.read(ResourceId {
        type_id: RW4,
        group: 0,
        instance: id,
    })?;
    let f = Rw4File::parse(&data).ok()?;
    let mesh = f
        .decode_mesh(&data, f.sections_of_type(SectionType::MESH).next()?.number)
        .ok()?;
    let tex = f
        .decode_texture(
            &data,
            f.sections_of_type(SectionType::TEXTURE).next()?.number,
        )
        .ok()?;
    if tex.width.min(tex.height) == 0
        || tex.width.max(tex.height) > 4096
        || mesh.triangles.is_empty()
    {
        return None;
    }
    // Vehicle props may embed a white 2x2 fallback and reference their
    // actual diffuse map through the mesh's external material slot 0.
    let external = || {
        if tex.width > 2 || tex.height > 2 {
            return None;
        }
        let section = f.sections_of_type(SectionType::MESH).next()?.number;
        let binding = f
            .decode_mesh_material_bindings(&data)
            .into_iter()
            .find(|b| b.mesh_section == section)?;
        let rw4::MaterialSection::Decoded(material) =
            f.decode_material(&data, binding.material_section).ok()?
        else {
            return None;
        };
        if material.texture_refs.first()?.texture_instance != 0x38869bda {
            return None;
        }
        src.surface(ResourceId {
            type_id: RW4,
            group: 0,
            instance: material.slot_texture(0)?,
        })
    };
    let (size, pixels) = match external() {
        Some(image) => ([image.width, image.height], image.rgba),
        None => (
            [tex.width.into(), tex.height.into()],
            tex.decode_top_mip_rgba().ok()?,
        ),
    };
    let mut b = Batch {
        size,
        pixels,
        ..Default::default()
    };
    for v in mesh.vertices {
        let [x, y, z] = v.position()?;
        // RW4 foliage uses negative V with repeat addressing. Flipping V
        // here swapped transparent leaf cards with the opaque bark atlas.
        let [u, w] = v.uv()?;
        b.vertices.push([x, y, z, u, w]);
    }
    b.indices
        .extend(mesh.triangles.into_iter().flatten().map(|i| i as u32));
    Some(b)
}

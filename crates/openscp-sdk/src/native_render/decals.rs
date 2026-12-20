//! OpenSCP package_service::{collect_decal_atlases, resolve_decal_textures}.
use super::{
    decal_projection::{Projector, append},
    lots::{DecalState, Sources, transform},
    roads::Batch,
};
use crate::{
    ResourceId,
    properties::{
        self, DecalDictionary, DecalEntry, LotEditorDocument, Value,
        lot_unit::{LotUnit, assemble_units},
    },
    restoration,
    rw4::{Mat4, RasterImage},
};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) struct Decal {
    pub mesh: Batch,
    pub params: [[f32; 4]; 5],
}
pub(super) struct Dictionary<'a> {
    src: Sources<'a>,
    entries: HashMap<u32, (DecalEntry, u32)>,
    pub batches: BTreeMap<(u32, u32, u32), Option<Decal>>,
    pub placed: usize,
    pub missing: usize,
    pub missed: usize,
}
impl<'a> Dictionary<'a> {
    pub fn new(src: Sources<'a>) -> Self {
        let mut seen = HashSet::new();
        let mut dicts = vec![];
        for p in src.0 {
            for e in p.entries() {
                if e.id.type_id != 0xb1b104
                    || !properties::is_decal_dictionary_group(e.id.group)
                    || !seen.insert(e.id)
                {
                    continue;
                }
                if let Some(d) = src
                    .read(e.id)
                    .and_then(|data| DecalDictionary::parse(&data).ok())
                {
                    dicts.push(d);
                }
            }
        }
        let area = |d: &DecalDictionary| d.texture_size.map(|[w, h]| w * h).unwrap_or(0.);
        dicts.sort_by(|a, b| area(b).total_cmp(&area(a)));
        let mut entries = HashMap::new();
        for d in dicts {
            let material = d.material.map_or(0, |k| k.instance);
            for entry in d.entries {
                if let Some(id) = entry.id {
                    entries.entry(id.instance).or_insert((entry, material));
                }
            }
        }
        Self {
            src,
            entries,
            batches: BTreeMap::new(),
            placed: 0,
            missing: 0,
            missed: 0,
        }
    }
    pub fn project(
        &mut self,
        doc: &LotEditorDocument,
        model: &restoration::Batch,
        world: &[Mat4],
        ground: bool,
        state: DecalState,
        budget: &mut usize,
    ) -> Result<(), &'static str> {
        if !model.indices.len().is_multiple_of(3)
            || model
                .indices
                .iter()
                .any(|&i| i as usize >= model.vertices.len())
        {
            return Err("invalid decal receiver indices");
        }
        let mut receivers = vec![];
        if ground && let Some(size) = doc.lot_size {
            let mut b = Batch::default();
            let id = [
                1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
            ];
            let c = model.local.center;
            super::lots::append_parcel(
                &mut b,
                &transform(doc, &id),
                doc,
                size,
                doc.lot_offset.unwrap_or([c[0], c[1]]),
            );
            for tri in b.indices.as_chunks::<3>().0 {
                receivers.push(tri.map(|i| {
                    let [x, y, z, ..] = b.vertices[i as usize];
                    [x, y, z]
                }));
            }
        }
        for unit in assemble_units(&doc.properties).units {
            let LotUnit::Decal {
                index,
                category,
                transform: Some(t),
                scale: Some(s),
                depth,
                material_data,
                ..
            } = unit
            else {
                continue;
            };
            let Some(keys) = doc
                .properties
                .get(0xd109050 + category as u32)
                .and_then(|p| p.array())
            else {
                continue;
            };
            if !state.visible(category, index, keys.len()) {
                continue;
            }
            let Some(Value::Key(key)) = keys.get(index) else {
                continue;
            };
            let id = key.instance;
            let Some((entry, kind)) = self.entries.get(&id) else {
                self.missing += world.len();
                continue;
            };
            let [_, speed, tube] = material_data.unwrap_or_default();
            let animated = entry.colors.iter().any(Option::is_some)
                && speed.is_finite()
                && speed > 0.
                && tube.is_finite();
            let batch = if animated {
                (id, speed.to_bits(), tube.to_bits())
            } else {
                (id, 0, 0)
            };
            if let std::collections::btree_map::Entry::Vacant(e) = self.batches.entry(batch) {
                let mut decal = decode(self.src, entry, *kind);
                if animated && let Some(d) = &mut decal {
                    d.params[4][2] = speed;
                    d.params[4][3] = tube * 8. + 1.;
                }
                if let Some(d) = &decal {
                    *budget = budget
                        .checked_sub(d.mesh.pixels.len())
                        .ok_or("decal image budget")?;
                }
                e.insert(decal);
            }
            let Some(Some(d)) = self.batches.get_mut(&batch) else {
                self.missing += world.len();
                continue;
            };
            let Some(projector) = Projector::new(t.matrix, s, depth, entry.aspect_ratio) else {
                self.missed += world.len();
                continue;
            };
            let mut vertices = vec![];
            if *kind == 0x73684efc || (animated && speed >= 0.9) {
                projector.plane(&mut vertices);
            } else {
                for tri in model.indices.as_chunks::<3>().0 {
                    projector.triangle(
                        tri.map(|i| model.vertices[i as usize]),
                        *kind == 0x4491de3a,
                        &mut vertices,
                    );
                }
                for &tri in &receivers {
                    projector.triangle(tri, *kind == 0x4491de3a, &mut vertices);
                }
            }
            if vertices.is_empty() {
                self.missed += world.len();
                continue;
            }
            *budget = vertices
                .len()
                .checked_mul(world.len())
                .and_then(|n| n.checked_mul(24))
                .and_then(|n| budget.checked_sub(n))
                .ok_or("decal geometry budget")?;
            for m in world {
                append(&mut d.mesh, &vertices, m);
            }
            self.placed += world.len();
        }
        Ok(())
    }
}
// Keep one row per mask. decalMaterialData4 transposes these into
// component columns on the game side. W encodes signed chunks and phase.
fn sign_layer([r, g, b, anim]: [f32; 4]) -> [f32; 4] {
    [2. * r, 2. * g, 2. * b, anim]
}
#[test]
fn animation_metadata_is_not_color() {
    assert_eq!(sign_layer([0.5, 0.25, 0., -60.3]), [1., 0.5, 0., -60.3]);
}
fn decode(src: Sources, entry: &DecalEntry, kind: u32) -> Option<Decal> {
    let key = entry.raster?;
    let id = ResourceId {
        type_id: 0x2f4e681c,
        group: key.group,
        instance: key.instance,
    };
    let (size, pixels) = if let Some(data) = src.raster(id) {
        let r = RasterImage::parse(&data).ok()?;
        if r.width.max(r.height) > 4096 || r.width.min(r.height) == 0 {
            return None;
        }
        ([r.width, r.height], r.decode_top_mip_rgba().ok()?)
    } else {
        let t = src.surface(ResourceId {
            type_id: 0x2f4e681b,
            ..id
        })?;
        ([t.width, t.height], t.rgba)
    };
    let mut params = [[0.; 4]; 5];
    for (i, c) in entry.colors.iter().enumerate() {
        if let Some(color) = c {
            params[i] = sign_layer(*color);
            params[4][0] = 1.;
        }
    }
    params[4][1] = if kind == 0xe5390a98 { 1. } else { 0. };
    Some(Decal {
        mesh: Batch {
            size,
            pixels,
            ..Default::default()
        },
        params,
    })
}

// SimCity-dev-ida.c:1013482-97, 1013586-610. Set 1 is independent
// of normal/vacant. Extractor set 3 requires a map cell, not a texture ID.
impl DecalState {
    fn visible(self, category: usize, index: usize, count: usize) -> bool {
        match category {
            0 => !self.vacant,
            1 => self.vandalism.is_some_and(|(amount, capacity)| {
                capacity > 0 && index < ((amount as f32 / capacity as f32) * count as f32) as usize
            }),
            2 => self.vacant,
            _ => false,
        }
    }
}
#[test]
fn conditional_sets() {
    let mut state = DecalState::default();
    assert!(state.visible(0, 0, 1));
    assert!(!state.visible(1, 0, 1));
    assert!(!state.visible(2, 0, 1));
    state.vacant = true;
    state.vandalism = Some((1, 2));
    assert!(!state.visible(0, 0, 1));
    assert!(state.visible(2, 0, 1));
    assert!(state.visible(1, 0, 3));
    assert!(!state.visible(1, 1, 3));
    state.vandalism = Some((1, 0));
    assert!(!state.visible(1, 0, 3));
}

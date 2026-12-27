//! Lot ground in the model's Z-up frame. See src/render/session/groundStage.ts.
use super::{lot_albedo::*, roads::Batch, *};
use crate::{
    ResourceId,
    package::Package,
    properties::{LotEditorDocument, PropertyFile, Value},
    rw4::{self, Mat4, RasterImage, Rw4File, SectionType},
};
use std::collections::{HashMap, HashSet};

/// Per saved unit key. Missing simulation data selects normal decals only.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct DecalState {
    pub vacant: bool,
    /// Amount and capacity of the vandalism resource bin.
    pub vandalism: Option<(u32, u32)>,
}

#[derive(Default)]
pub struct LotLayer {
    pub(super) batches: Vec<Batch>,
    // Preserve plant identity through GPU upload without inspecting texel colors.
    pub(super) props: Vec<(Batch, Vec<Mat4>, bool)>,
    pub prop_count: usize,
    /// Only selected props. Empty resource bins do not request a model.
    pub missing_prop_resources: std::collections::BTreeMap<u32, usize>,
    pub missing_prop_meshes: std::collections::BTreeMap<(u32, u32), usize>,
    pub invalid_prop_transforms: usize,
    pub(super) decals: Vec<super::decals::Decal>,
    pub(super) plumes: super::effects::Plumes,
    pub decal_count: usize,
    pub missing_decals: usize,
    pub empty_projections: usize,
    pub(super) tint: Option<SurfacePixels>,
    pub(super) normals: Option<SurfacePixels>,
    pub frontages: usize,
    pub placed: usize,
    pub missing_masks: usize,
    pub missing_atlases: usize,
}
#[derive(Clone, Copy)]
pub(super) struct Sources<'a>(pub(super) &'a [Package]);
impl Sources<'_> {
    pub(super) fn read(&self, id: ResourceId) -> Option<Vec<u8>> {
        let (p, e) = self.0.iter().find_map(|p| Some((p, p.entry(id)?)))?;
        if e.decompressed_size > 64 << 20 {
            return None;
        }
        p.read(e).ok()
    }
    pub(super) fn raster(&self, id: ResourceId) -> Option<Vec<u8>> {
        let (p, e) = self.0.iter().find_map(|p| {
            Some((
                p,
                p.entry(id).or_else(|| {
                    p.entries()
                        .iter()
                        .find(|e| e.id.type_id == id.type_id && e.id.instance == id.instance)
                })?,
            ))
        })?;
        if e.decompressed_size > 64 << 20 {
            return None;
        }
        p.read(e).ok()
    }
    pub(super) fn document(&self, mut id: ResourceId) -> Option<LotEditorDocument> {
        let mut seen = HashSet::new();
        let mut out = PropertyFile::default();
        while seen.len() < 64 && seen.insert(id) {
            let Some(f) = self
                .read(id)
                .and_then(|data| PropertyFile::parse(&data).ok())
            else {
                break;
            };
            let next = f
                .get(crate::properties::PARENT_HASH)
                .and_then(|p| p.scalar().or_else(|| p.array()?.first()))
                .and_then(|v| {
                    let Value::Key(k) = v else { return None };
                    (k.instance != 0).then_some(ResourceId {
                        group: if k.group == 0 { id.group } else { k.group },
                        instance: k.instance,
                        ..id
                    })
                });
            for prop in f.values {
                if out.get(prop.hash).is_none() {
                    out.values.push(prop);
                }
            }
            let Some(parent) = next else { break };
            id = parent;
        }
        out.claimed_count = out.values.len() as u32;
        Some(LotEditorDocument::from_property_file(out))
    }
    pub(super) fn surface(&self, id: ResourceId) -> Option<SurfacePixels> {
        let data = self.read(id)?;
        let f = Rw4File::parse(&data).ok()?;
        let tex = f
            .decode_texture(
                &data,
                f.sections_of_type(SectionType::TEXTURE).next()?.number,
            )
            .ok()?;
        if tex.width.max(tex.height) > 4096 {
            return None;
        }
        Some(SurfacePixels {
            width: tex.width.into(),
            height: tex.height.into(),
            rgba: tex.decode_top_mip_rgba().ok()?,
        })
    }
}
pub(super) fn transform(doc: &LotEditorDocument, m: &Mat4) -> Mat4 {
    let Some(t) = doc
        .placement
        .as_ref()
        .map(|p| &p.matrix)
        .filter(|t| t.len() == 12 && t.iter().all(|v| v.is_finite()))
    else {
        return *m;
    };
    let p = [
        t[0], t[1], t[2], 0., t[3], t[4], t[5], 0., t[6], t[7], t[8], 0., t[9], t[10], t[11], 1.,
    ];
    rw4::mat4_mul(m, &rw4::mat4_inverse(&p))
}
pub(super) fn append(b: &mut Batch, m: &Mat4, [w, h]: [f32; 2], [cx, cy]: [f32; 2]) {
    let base = b.vertices.len() as u32;
    for [u, v] in [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] {
        let x = cx + (u - 0.5) * w;
        let y = cy + (v - 0.5) * h;
        let at = |i: usize| m[i] * x + m[i + 4] * y + m[i + 8] * 0.02 + m[i + 12];
        // Equivalent to the editor's raw row flip before composition.
        b.vertices.push([at(0), at(1), at(2), u, 1. - v]);
    }
    b.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
}
// GetUnitBoundingBoxInternal and cUnitLotEntry::FillFromProps
// (SimCity-dev-ida.c 653168, 1058436). The overlay has its own frame.
fn footprint(f: &PropertyFile) -> Option<[f32; 2]> {
    use super::saved_units::{number, value};
    let Value::BoundingBox { min, max } = value(f, 0xf9efba)? else {
        return None;
    };
    let scale = number(f, 0xfba611).unwrap_or(1.);
    lot_dimensions(
        [(max[0] - min[0]) * scale, (max[1] - min[1]) * scale],
        number(f, 0xbbbcded).unwrap_or(0.),
        number(f, 0xbbbce2a).unwrap_or(0.),
    )
}
fn lot_dimensions(extent: [f32; 2], frontage: f32, depth: f32) -> Option<[f32; 2]> {
    let w = extent[0].max(frontage) - 1.;
    let d = extent[1].max(depth);
    (w > 0. && d > 0. && w.is_finite() && d.is_finite()).then_some([w, d])
}
pub(super) fn append_parcel(
    b: &mut Batch,
    m: &Mat4,
    doc: &LotEditorDocument,
    size: [f32; 2],
    offset: [f32; 2],
) {
    let Some([w, h]) = footprint(&doc.properties) else {
        return append(b, m, size, offset);
    };
    let start = b.vertices.len();
    append(b, m, [w, h], [0., 0.]);
    for v in &mut b.vertices[start..] {
        v[3] = 0.5 + ((v[3] - 0.5) * w - offset[0]) / size[0];
        v[4] = 0.5 + ((v[4] - 0.5) * h + offset[1]) / size[1];
    }
}
// The zoning unit owns the parcel, while the selected visual state owns
// the overlay (including its own size and UV offset), props and decals.
// Its parent need not be the zoning unit. A model bounding box alone can
// be much smaller than the plot and would clip away the parking area.
fn state_lot(
    root: ResourceId,
    graphics: ResourceId,
    read: impl Fn(ResourceId) -> Option<LotEditorDocument>,
) -> Option<LotEditorDocument> {
    let mut visual = read(graphics)?;
    if root == graphics {
        return Some(visual);
    }
    let unit = read(root)?;
    for hash in [
        crate::properties::LOT_PLACEMENT_HASH,
        0xf9efba,
        0xfba611,
        0xbbbcded,
        0xbbbce2a,
    ] {
        if let Some(p) = unit.properties.get(hash) {
            visual.properties.values.retain(|v| v.hash != hash);
            visual.properties.values.push(p.clone());
        }
    }
    visual.properties.claimed_count = visual.properties.values.len() as u32;
    Some(LotEditorDocument::from_property_file(visual.properties))
}

impl LotLayer {
    pub fn smoke_sources(&self) -> usize {
        self.plumes.smoke_count()
    }
    pub fn particle_sources(&self) -> usize {
        self.plumes.count()
    }
    pub fn animated_decals(&self) -> usize {
        self.decals.iter().filter(|d| d.params[4][2] > 0.).count()
    }

    pub fn normal_atlas_size(&self) -> Option<[u32; 2]> {
        self.normals.as_ref().map(|a| [a.width, a.height])
    }
    /// Bake one default-mode albedo per distinct lot, then reuse for every placement.
    pub fn read(view: &Overview, packs: &[Package], bytes: usize) -> Result<Self, &'static str> {
        Self::load(
            view,
            packs,
            bytes,
            false,
            &|_| Default::default(),
            None,
            None,
        )
    }
    /// Include lot decal dictionaries and geometry projected onto the restored receivers.
    pub fn read_refined(
        view: &Overview,
        packs: &[Package],
        bytes: usize,
    ) -> Result<Self, &'static str> {
        Self::read_with_decal_state(view, packs, bytes, |_| Default::default())
    }
    pub fn read_with_decal_state(
        view: &Overview,
        packs: &[Package],
        bytes: usize,
        state: impl Fn(u64) -> DecalState,
    ) -> Result<Self, &'static str> {
        Self::load(view, packs, bytes, true, &state, None, None)
    }
    pub fn read_saved(
        view: &Overview,
        packs: &[Package],
        bytes: usize,
        saved: &super::SavedBuildings,
    ) -> Result<Self, &'static str> {
        Self::read_in_region(view, packs, bytes, saved, None)
    }
    /// Select the regional plant palette for generic tree props.
    pub fn read_in_region(
        view: &Overview,
        packs: &[Package],
        bytes: usize,
        saved: &super::SavedBuildings,
        region: Option<&TerrainMaterial>,
    ) -> Result<Self, &'static str> {
        Self::load(
            view,
            packs,
            bytes,
            true,
            &|k| saved.decal(k),
            Some(saved),
            region,
        )
    }
    fn load(
        view: &Overview,
        packs: &[Package],
        mut bytes: usize,
        refined: bool,
        state: &dyn Fn(u64) -> DecalState,
        saved: Option<&super::SavedBuildings>,
        region: Option<&TerrainMaterial>,
    ) -> Result<Self, &'static str> {
        let src = Sources(packs);
        let mut decals = refined.then(|| super::decals::Dictionary::new(src));
        let mut out = Self::default();
        if refined {
            out.tint = packs
                .iter()
                .flat_map(|p| p.entries())
                .filter(|e| e.id.type_id == 0x2f4e681b && e.id.instance == 0x9590d255)
                .find_map(|e| src.surface(e.id));
            out.normals = packs
                .iter()
                .flat_map(|p| p.entries())
                .filter(|e| e.id.type_id == 0x2f4e681b && e.id.instance == 0x60e7805d)
                .find_map(|e| src.surface(e.id));
        }
        let mut props = super::lot_props::Props::new(
            src,
            region.map(|r| r.tree_models.as_slice()).unwrap_or_default(),
        );
        let mut surfaces = HashMap::new();
        // A saved unit can select several graphics variants across instances.
        // Keep the simulation root for resource capacities, but resolve the
        // entire visual document through the selected variant's parent chain.
        let mut groups = HashMap::<(ResourceId, ResourceId), Vec<_>>::new();
        for b in &view.batches {
            for i in &b.instances {
                groups
                    .entry((i.binding.root, i.binding.graphics))
                    .or_default()
                    .push((i, b));
            }
        }
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_by_key(|((root, gfx), _)| (root.group, root.instance, gfx.group, gfx.instance));
        for ((root, graphics), instances) in groups {
            let Some(doc) = state_lot(root, graphics, |id| src.document(id)) else {
                continue;
            };
            let Some(size) = doc
                .lot_size
                .filter(|s| s.iter().all(|v| v.is_finite() && *v > 0.))
            else {
                continue;
            };
            let world = instances
                .iter()
                .map(|(i, _)| {
                    (
                        i.matrix,
                        i.key as u32,
                        saved.and_then(|s| s.bins.get(&i.key)),
                    )
                })
                .collect::<Vec<_>>();
            if let Some(saved) = saved {
                out.plumes.collect(
                    &doc.properties,
                    instances
                        .iter()
                        .filter(|(i, _)| !saved.decal(i.key).vacant)
                        .map(|(i, _)| (i.matrix, saved.active.contains(&i.key))),
                );
            }
            props.add(root, &doc.properties, &world, &mut bytes)?;
            let mut project = |ground: bool, budget: &mut usize| -> Result<(), &'static str> {
                if let Some(dict) = decals.as_mut() {
                    let mut by_mesh = std::collections::BTreeMap::new();
                    for &(i, b) in &instances {
                        let id = b.model;
                        by_mesh
                            .entry((id.group, id.instance, state(i.key)))
                            .or_insert_with(|| (b, vec![]))
                            .1
                            .push(i.matrix);
                    }
                    for ((_, _, state), (b, matrices)) in &by_mesh {
                        dict.project(&doc, b, matrices, ground, *state, budget)?;
                    }
                }
                Ok(())
            };
            let Some(key) = &doc.lot_mask else {
                project(false, &mut bytes)?;
                continue;
            };
            let mask = ResourceId {
                type_id: 0x2f4e681c,
                group: key.group,
                instance: key.instance,
            };
            let Some(raster) = src
                .raster(mask)
                .and_then(|data| RasterImage::parse(&data).ok())
                .filter(|r| {
                    r.is_raw_rgba() && r.width.min(r.height) > 0 && r.width.max(r.height) <= 4096
                })
            else {
                project(false, &mut bytes)?;
                out.missing_masks += instances.len();
                continue;
            };
            let (w, h) = (raster.width as usize, raster.height as usize);
            bytes = bytes.checked_sub(w * h * 4).ok_or("lot mask budget")?;
            let raw = raster
                .decode_top_mip_rgba()
                .map_err(|_| "lot mask pixels")?;
            let atlas = doc.lot_textures.as_ref().and_then(|k| {
                let id = ResourceId {
                    type_id: 0x2f4e681b,
                    group: k.group,
                    instance: k.instance,
                };
                surfaces
                    .entry(id)
                    .or_insert_with(|| src.surface(id).map(std::sync::Arc::new))
                    .as_ref()
            });
            if atlas.is_none() {
                out.missing_atlases += instances.len();
            }
            let (border, width, _) = lot_borders(&doc);
            let material =
                refined.then(|| super::lot_material::Material::new(&doc, size, atlas.cloned()));
            let pixels = if refined {
                raw
            } else {
                compose_lot_albedo_rgba(
                    &raw,
                    w,
                    h,
                    lot_colors(&doc).0,
                    border,
                    width,
                    atlas.map(|a| a.as_ref()),
                    lot_base_tile(&doc).0,
                )
                .map_err(|_| "lot albedo")?
            };
            let mut b = Batch {
                material,
                size: [raster.width, raster.height],
                pixels,
                ..Default::default()
            };
            project(true, &mut bytes)?;
            for (i, model) in instances {
                let c = model.local.center;
                let m = transform(&doc, &i.matrix);
                let offset = doc.lot_offset.unwrap_or([c[0], c[1]]);
                if refined {
                    append_parcel(&mut b, &m, &doc, size, offset);
                } else {
                    append(&mut b, &m, size, offset);
                }
                out.placed += 1;
            }
            out.batches.push(b);
        }
        out.missing_prop_resources = props.missing;
        out.invalid_prop_transforms = props.invalid_transforms;
        for ((group, id), matrices) in props.placements {
            if matrices.is_empty() {
                continue;
            }
            if let Some(b) = super::lot_props::model_at(&src, group, id) {
                bytes = bytes
                    .checked_sub(b.pixels.len() + 20 * b.vertices.len() + 4 * b.indices.len())
                    .ok_or("lot prop budget")?;
                out.prop_count += matrices.len();
                let tree = super::lot_props::TREES.contains(&id)
                    || region.is_some_and(|r| r.tree_models.contains(&id));
                out.props.push((b, matrices, tree));
            } else {
                out.missing_prop_meshes.insert((group, id), matrices.len());
            }
        }
        if let Some(saved) = saved {
            out.plumes.resolve(src, saved.wind);
        }
        if let Some(dict) = decals {
            out.decal_count = dict.placed;
            out.missing_decals = dict.missing;
            out.empty_projections = dict.missed;
            out.decals = dict
                .batches
                .into_values()
                .flatten()
                .filter(|d| !d.mesh.indices.is_empty())
                .collect();
        }
        Ok(out)
    }
}
#[test]
fn ground_faces_north_and_tracks_rotated_lot() {
    let mut b = Batch::default();
    append(
        &mut b,
        &[
            0., 1., 0., 0., -1., 0., 0., 0., 0., 0., 1., 0., 10., 20., 0., 1.,
        ],
        [6., 4.],
        [2., 1.],
    );
    assert_eq!(b.vertices[0], [11., 19., 0.02, 0., 1.]);
    assert_eq!(b.vertices[2], [7., 25., 0.02, 1., 0.]);
}

#[test]
fn zoning_width_is_not_overlay_width() {
    assert_eq!(lot_dimensions([96., 64.], 120., 96.), Some([119., 96.]));
    assert_eq!(lot_dimensions([64., 52.], 32., 48.), Some([63., 52.]));
    assert_eq!(lot_dimensions([1., 1.], 0., 0.), None);
}

#[test]
fn selected_lot_keeps_zoning_frame_and_uses_state_material() {
    use crate::properties::{Key, Kind, PropType, Property};
    let root = ResourceId {
        type_id: 0xb1b104,
        group: 1,
        instance: 1,
    };
    let built = ResourceId { group: 2, ..root };
    let read = |id| {
        let mut f = PropertyFile::default();
        let mut set = |hash, prop_type, v| {
            f.values.push(Property {
                hash,
                prop_type,
                kind: Kind::Scalar(v),
                encoding: Default::default(),
            })
        };
        set(
            0xbbbcded,
            PropType::Float,
            Value::Float(if id == root { 32. } else { 18. }),
        );
        set(
            0xccb7fc8,
            PropType::Vector2,
            Value::Vector2([if id == root { 32. } else { 48. }, 48.]),
        );
        set(
            0xbbd5875,
            PropType::Key,
            Value::Key(Key {
                group: 0,
                type_id: 0,
                instance: if id == root { 0xe0969e92 } else { 0xa73ec9f8 },
            }),
        );
        Some(LotEditorDocument::from_property_file(f))
    };
    for (target, w, mode) in [(root, 32., 3.), (built, 48., 1.)] {
        let doc = state_lot(root, target, read).unwrap();
        assert_eq!(doc.lot_size, Some([w, 48.]));
        assert_eq!(
            super::saved_units::number(&doc.properties, 0xbbbcded),
            Some(32.)
        );
        assert_eq!(
            super::lot_material::Material::new(&doc, [w, 48.], None).data[9][3],
            mode
        );
    }
}

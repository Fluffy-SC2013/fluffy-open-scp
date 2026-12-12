//! Offline, geometry-only reconstruction. Package order is supplied by the host.
pub use crate::visual::city::City;
use crate::{
    ResourceId,
    package::Package,
    properties::{LOD_MODEL_HASHES, PropertyFile, Value},
    rw4::Mat4,
    visual::{self, Catalog, Source},
};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
};

/// Offline search order, not a claim about live game precedence. Only direct
/// regular files in the selected directory participate. No archive traversal.
pub fn package_paths(data: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(data)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            let path = entry.path();
            if let Some(key) = package_order(&entry.file_name().to_string_lossy()) {
                files.push((key, path));
            }
        }
    }
    files.sort();
    Ok(files.into_iter().map(|(_, p)| p).collect())
}

fn package_order(name: &str) -> Option<(u8, String)> {
    let name = name.to_ascii_lowercase();
    let stem = name.strip_suffix(".package")?;
    let tier = match stem {
        "simcitydataep1" => 1,
        s if s.starts_with("simcity_dlc") => 2,
        "simcity_game" => 3,
        "simcity_graphics" => 4,
        "simcity_app" => 5,
        s if s.starts_with("simcity_") => 6,
        _ => 0,
    };
    Some((tier, name))
}
const PROP: u32 = 0x00b1b104;
type Point = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Property(ResourceId),
    AmbiguousLot(u32),
    State(ResourceId, u32),
    Lod(ResourceId),
    Geometry(ResourceId),
    Transform,
    Budget,
}
#[derive(Clone, Copy, Debug)]
pub struct Binding {
    /// Unlisted saved state shown with the explicitly self-bound normal model.
    pub normal_preview: bool,
    /// Indices in the supplied list, independent of the RW4 batch source.
    pub root_package: usize,
    pub graphics_package: usize,
    pub root: ResourceId,
    pub graphics: ResourceId,
    pub model: ResourceId,
    pub lod: u8,
}
pub struct Instance {
    pub key: u64,
    pub binding: Binding,
    pub matrix: Mat4,
    /// World-space center and half extents.
    pub bounds: Bounds,
}
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub center: Point,
    pub extent: Point,
}
impl Bounds {
    fn transformed(self, m: &Mat4) -> Self {
        let row = |i: usize| [m[i], m[i + 4], m[i + 8]];
        Self {
            center: std::array::from_fn(|i| dot(row(i), self.center) + m[12 + i]),
            extent: std::array::from_fn(|i| dot(row(i).map(f32::abs), self.extent)),
        }
    }
    /// Inward facing world planes [nx,ny,nz,d]. Touching boxes stay visible.
    pub fn visible(&self, planes: &[[f32; 4]; 6]) -> bool {
        planes.iter().all(|&[x, y, z, d]| {
            let n = [x, y, z];
            dot(n, self.center) + d + dot(n.map(f32::abs), self.extent) >= 0.
        })
    }
}
fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub struct Batch {
    pub model: ResourceId,
    pub package_index: usize,
    pub vertices: Vec<Point>,
    pub indices: Vec<u32>,
    pub local: Bounds,
    pub instances: Vec<Instance>,
}
pub struct Overview {
    pub batches: Vec<Batch>,
    pub unresolved: Vec<(u64, Missing)>,
    pub points: Vec<Point>,
    pub lines: Vec<Point>,
    pub terrain: Vec<Point>,
    pub indices: Vec<u32>,
}
struct Packages<'a> {
    list: &'a [Package],
    index: HashMap<ResourceId, usize>,
}
impl Catalog for Packages<'_> {
    fn candidates(&self, _: ResourceId, _: u32, _: u8, _: u32) -> Vec<Source> {
        Vec::new()
    }
    fn read(&self, s: &Source) -> io::Result<Vec<u8>> {
        let p = &self.list[*self.index.get(&s.id).ok_or(io::ErrorKind::NotFound)?];
        p.read(p.entry(s.id).ok_or(io::ErrorKind::NotFound)?)
            .map_err(io::Error::other)
    }
}
fn state_target(f: &PropertyFile, root: ResourceId, state: u32) -> Option<ResourceId> {
    if state == 0 {
        return Some(root);
    }
    let labels = f.get(0x0ca5cf4b)?.array()?;
    let targets = f.get(0x0ca5cf4a)?.array()?;
    if labels.len() != targets.len() {
        return None;
    }
    let mut matches = labels
        .iter()
        .zip(targets)
        .filter(|(v, _)| matches!(v, Value::Key(k) if k.instance == state));
    let (_, Value::Key(k)) = matches.next()? else {
        return None;
    };
    if matches.next().is_some() || !matches!(k.type_id, 0 | PROP) || k.instance == 0 {
        return None;
    }
    Some(ResourceId {
        type_id: PROP,
        group: if k.group == 0 { root.group } else { k.group },
        instance: k.instance,
    })
}
fn preview_target(f: &PropertyFile, root: ResourceId, state: u32) -> Option<(ResourceId, bool)> {
    if let Some(id) = state_target(f, root, state) {
        return Some((id, false));
    }
    // Never mask duplicate labels, malformed tables or a broken explicit target.
    let labels = f.get(0x0ca5cf4b)?.array()?;
    if labels
        .iter()
        .any(|v| !matches!(v, Value::Key(k) if k.instance!=state))
    {
        return None;
    }
    (state_target(f, root, 0x4527c498) == Some(root)).then_some((root, true))
}
impl Packages<'_> {
    fn source(&self, id: ResourceId) -> Option<Source> {
        Some(Source {
            id,
            origin: self.index.get(&id)?.to_string(),
        })
    }
    fn prop(&self, id: ResourceId) -> Result<PropertyFile, Missing> {
        self.source(id)
            .and_then(|s| self.read(&s).ok())
            .and_then(|b| PropertyFile::parse(&b).ok())
            .ok_or(Missing::Property(id))
    }
    fn root(&self, instance: u32, group: u32) -> Result<ResourceId, Missing> {
        let root = ResourceId {
            type_id: PROP,
            group: if group == 0 { 0x40e1c000 } else { group },
            instance,
        };
        if group != 0 || self.index.contains_key(&root) {
            return Ok(root);
        }
        // Observed retail DLC0 and EP1 lot groups. Never select by IID alone.
        let mut candidates = [0x43f0c000, 0x46f0c000, 0x55f0c000, 0x61f0c000]
            .into_iter()
            .map(|group| ResourceId { group, ..root })
            .filter(|id| self.index.contains_key(id));
        let lot = candidates.next().ok_or(Missing::Property(root))?;
        if candidates.next().is_some() {
            return Err(Missing::AmbiguousLot(instance));
        }
        Ok(lot)
    }
    fn resolve(&self, (instance, group, state): (u32, u32, u32)) -> Result<Binding, Missing> {
        let root = self.root(instance, group)?;
        let f = self.prop(root)?;
        if group == 0
            && root.group != 0x40e1c000
            && !matches!(f.get(LOD_MODEL_HASHES[0]).and_then(|p|p.scalar()),Some(Value::Key(k)) if k.instance==instance && k.type_id==visual::RW4)
        {
            return Err(Missing::Lod(root));
        }
        let (graphics, normal_preview) =
            preview_target(&f, root, state).ok_or(Missing::State(root, state))?;
        let g = if graphics == root {
            f
        } else {
            self.prop(graphics)?
        };
        for (i, h) in LOD_MODEL_HASHES.into_iter().enumerate().rev() {
            if let Some(Value::Key(k)) = g.get(h).and_then(|v| v.scalar()) {
                let model = ResourceId {
                    type_id: k.type_id,
                    group: k.group,
                    instance: k.instance,
                };
                if model.type_id == visual::RW4 && self.index.contains_key(&model) {
                    return Ok(Binding {
                        normal_preview,
                        root_package: self.index[&root],
                        graphics_package: self.index[&graphics],
                        root,
                        graphics,
                        model,
                        lod: i as u8 + 1,
                    });
                }
            }
        }
        Err(Missing::Lod(graphics))
    }
    fn decode(&self, model: ResourceId, remaining: &mut usize) -> Result<Batch, Missing> {
        if *remaining == 0 {
            return Err(Missing::Budget);
        }
        let err = Missing::Geometry(model);
        let scene = visual::scene(self.source(model).ok_or(err)?, self).map_err(|_| err)?;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let mut budget = *remaining;
        for mesh in scene.meshes {
            budget = budget
                .checked_sub(mesh.vertices.len())
                .and_then(|n| n.checked_sub(mesh.triangles.len()))
                .ok_or(Missing::Budget)?;
            let offset = vertices.len() as u32;
            for v in mesh.vertices {
                let p = v.position().ok_or(err)?;
                for i in 0..3 {
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
                vertices.push(p);
            }
            indices.extend(mesh.triangles.into_iter().flatten().map(|v| v + offset));
        }
        if indices.is_empty() {
            return Err(err);
        }
        *remaining = budget;
        let local = Bounds {
            center: std::array::from_fn(|i| lo[i] * 0.5 + hi[i] * 0.5),
            extent: std::array::from_fn(|i| hi[i] * 0.5 - lo[i] * 0.5),
        };
        Ok(Batch {
            model,
            package_index: self.index[&model],
            vertices,
            indices,
            local,
            instances: vec![],
        })
    }
}

/// First package wins per exact TGI. Empty sources give a marker-only overview.
/// Geometry budget counts vertices plus triangles across distinct models.
pub fn overview(
    city: &City,
    map: &Package,
    list: &[Package],
    budget: u32,
) -> Result<Overview, visual::city::Error> {
    let terrain = city.terrain_8k(map)?;
    let mut host = Packages {
        list,
        index: HashMap::new(),
    };
    for (i, p) in list.iter().enumerate() {
        for e in p.entries() {
            if matches!(e.id.type_id, PROP | visual::RW4) {
                host.index.entry(e.id).or_insert(i);
            }
        }
    }
    let mut out = Overview {
        batches: vec![],
        unresolved: vec![],
        points: vec![],
        lines: vec![],
        terrain: vec![],
        indices: vec![],
    };
    let mut bindings = HashMap::new();
    let mut decoded = HashMap::new();
    let mut remaining = budget as usize;
    for u in &city.units {
        let s = &u.state;
        if !s.position.iter().all(|v| v.is_finite()) {
            return Err(visual::city::Error::Transform(u.identity.slot));
        }
        out.points.push(s.position);
        let key = u.key();
        let mut add = || {
            let matrix = u.matrix();
            if s.scale <= 0. || !matrix.iter().all(|v| v.is_finite()) {
                return Err(Missing::Transform);
            }
            let id = (s.id, s.graphics_group, s.graphics_state);
            let binding = (*bindings.entry(id).or_insert_with(|| host.resolve(id)))?;
            let model = binding.model;
            let i = (*decoded.entry(model).or_insert_with(|| {
                let batch = host.decode(model, &mut remaining)?;
                out.batches.push(batch);
                Ok(out.batches.len() - 1)
            }))?;
            let batch = &mut out.batches[i];
            let bounds = batch.local.transformed(&matrix);
            if !bounds
                .center
                .iter()
                .chain(&bounds.extent)
                .all(|v| v.is_finite())
            {
                return Err(Missing::Transform);
            }
            batch.instances.push(Instance {
                key,
                binding,
                matrix,
                bounds,
            });
            Ok(())
        };
        if let Err(e) = add() {
            out.unresolved.push((key, e))
        }
    }
    for y in 0..=256u32 {
        for x in 0..=256u32 {
            out.terrain.push(
                terrain
                    .vertex((x * 4).min(1023) as usize, (y * 4).min(1023) as usize)
                    .ok_or(visual::city::Error::Terrain)?,
            );
            let i = y * 257 + x;
            if x < 256 && y < 256 {
                out.indices
                    .extend([i, i + 1, i + 257, i + 1, i + 258, i + 257]);
            }
        }
    }
    for curve in &city.curves {
        let [a, b, c, d] = curve.controls;
        let mut prev = a;
        for j in 1..=16 {
            let v = j as f32 / 16.;
            let u = 1. - v;
            let p = std::array::from_fn(|i| {
                a[i] * u * u * u + 3. * b[i] * u * u * v + 3. * c[i] * u * v * v + d[i] * v * v * v
            });
            out.lines.extend([prev, p]);
            prev = p;
        }
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dlc_requires_missing_default_and_unique_lot() {
        let mut host = Packages {
            list: &[],
            index: HashMap::new(),
        };
        let id = ResourceId {
            type_id: PROP,
            group: 0x55f0c000,
            instance: 42,
        };
        host.index.insert(id, 0);
        assert_eq!(host.root(42, 0), Ok(id));
        assert_eq!(host.root(42, 17).unwrap().group, 17);
        host.index.insert(
            ResourceId {
                group: 0x61f0c000,
                ..id
            },
            1,
        );
        assert_eq!(host.root(42, 0), Err(Missing::AmbiguousLot(42)));
        let default = ResourceId {
            group: 0x40e1c000,
            ..id
        };
        host.index.insert(default, 2);
        assert_eq!(host.root(42, 0), Ok(default));
    }
    #[test]
    fn installed_sources_have_stable_order() {
        let mut names = [
            "SimCity_Game.package",
            "SimCity_DLC0.package",
            "OpenSCP_z.package",
            "SimCityDataEP1.package",
            "000_OpenSCP.PACKAGE",
            "extra.package.bak",
            "SimCity_DLC1.package",
            "SC5_Asset.package",
        ]
        .into_iter()
        .filter_map(package_order)
        .collect::<Vec<_>>();
        names.sort();
        assert_eq!(
            names.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(),
            [
                "000_openscp.package",
                "openscp_z.package",
                "sc5_asset.package",
                "simcitydataep1.package",
                "simcity_dlc0.package",
                "simcity_dlc1.package",
                "simcity_game.package"
            ]
        );
    }
    use crate::properties::{Key, Kind, PropType, Property};
    #[test]
    fn parallel_state_keys_require_one_exact_match() {
        let root = ResourceId {
            type_id: PROP,
            group: 31,
            instance: 42,
        };
        let keys = |hash, ids: &[u32]| Property {
            hash,
            prop_type: PropType::Key,
            encoding: Default::default(),
            kind: Kind::Array(
                ids.iter()
                    .map(|&instance| {
                        Value::Key(Key {
                            instance,
                            group: 0,
                            type_id: 0,
                        })
                    })
                    .collect(),
            ),
        };
        let file = |labels: &[u32]| PropertyFile {
            claimed_count: 2,
            values: vec![keys(0x0ca5cf4a, &[8, 9]), keys(0x0ca5cf4b, labels)],
        };
        assert_eq!(state_target(&file(&[]), root, 0), Some(root));
        let normal = 0x4527c498;
        let own = ResourceId {
            instance: 9,
            ..root
        };
        let f = file(&[5, normal]);
        assert_eq!(preview_target(&f, own, 77), Some((own, true)));
        assert_eq!(preview_target(&f, root, 77), None);
        assert_eq!(preview_target(&f, own, normal), Some((own, false)));
        assert_eq!(preview_target(&file(&[normal, normal]), own, 77), None);
        assert_eq!(
            state_target(&file(&[5, 6]), root, 6),
            Some(ResourceId {
                instance: 9,
                ..root
            })
        );
        for labels in [&[6, 6][..], &[6], &[1, 2]] {
            assert_eq!(state_target(&file(labels), root, 6), None);
        }
    }
    #[test]
    fn rotated_scaled_box_intersecting_clip_edge_survives() {
        let local = Bounds {
            center: [1., 0., 0.],
            extent: [1., 2., 3.],
        };
        let mut b = local.transformed(&[
            0., 2., 0., 0., -2., 0., 0., 0., 0., 0., 2., 0., 5., -2., 0., 1.,
        ]);
        assert_eq!(b.center, [5., 0., 0.]);
        assert_eq!(b.extent, [4., 2., 6.]);
        let planes = [
            [1., 0., 0., 1.],
            [-1., 0., 0., 1.],
            [0., 1., 0., 1.],
            [0., -1., 0., 1.],
            [0., 0., 1., 1.],
            [0., 0., -1., 1.],
        ];
        assert!(b.visible(&planes));
        b.center[0] += 0.1;
        assert!(!b.visible(&planes));
        b.center = [0., 0., -8.];
        assert!(!b.visible(&planes));
    }
}

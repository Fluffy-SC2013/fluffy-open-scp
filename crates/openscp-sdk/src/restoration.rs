//! Offline reconstruction. Package order is supplied by the host.
mod builtin;
pub mod facade;
pub mod feed;
mod scripts;
mod unit_groups;
pub use crate::visual::city::City;
use crate::{
    ResourceId,
    package::Package,
    properties::{LOD_MODEL_HASHES, PropertyFile, Value},
    rw4::Mat4,
    visual::{self, Catalog, Source},
};
pub use scripts::{SnapshotScripts, snapshot_scripts};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
};

/// Include mod subfolders under the selected data root. Keep top-level
/// precedence and never follow directory links out to other installs.
pub fn package_paths(data: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut dirs = vec![(0, data.to_owned())];
    while let Some((depth, dir)) = dirs.pop() {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                dirs.push((depth + 1, entry.path()));
            } else if kind.is_file() {
                if let Some(key) = package_order(&entry.file_name().to_string_lossy()) {
                    files.push((depth, key, entry.path()));
                }
            }
        }
    }
    files.sort();
    Ok(files.into_iter().map(|(_, _, p)| p).collect())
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
    Inheritance(ResourceId),
    State(ResourceId, u32),
    Lod(ResourceId),
    Geometry(ResourceId),
    Transform,
    Budget,
}
#[derive(Clone, Copy, Debug)]
pub struct Binding {
    /// Unlisted saved state shown with static or self-bound normal geometry.
    pub normal_preview: bool,
    /// Indices in the supplied list, independent of the RW4 batch source.
    pub root_package: usize,
    pub graphics_package: usize,
    /// Property that actually supplies this LOD, possibly an ancestor of graphics.
    pub lod_source: ResourceId,
    pub lod_package: usize,
    pub root: ResourceId,
    pub graphics: ResourceId,
    /// RW4 for package meshes, graphics property owner for an engine primitive.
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
impl<'a> Packages<'a> {
    fn indexed(list: &'a [Package], rasters: bool) -> Self {
        let mut host = Self {
            list,
            index: HashMap::new(),
        };
        for (i, p) in list.iter().enumerate() {
            for e in p.entries() {
                if matches!(e.id.type_id, PROP | visual::RW4)
                    || (rasters && e.id.type_id == visual::RASTER)
                {
                    host.index.entry(e.id).or_insert(i);
                }
            }
        }
        host
    }
}

// ResourceFromIndex supplies the simulation resource (mProps) to
// cGraphicsResource::FillFromProps, not a same-IID text-only non-sim entry.
// SimCity-dev-ida.c:660832-660857, 957554-957562.
#[cfg(feature = "native-render")]
pub(crate) struct ScriptResources<'a> {
    host: Packages<'a>,
    groups: unit_groups::UnitGroups,
}
#[cfg(feature = "native-render")]
impl<'a> ScriptResources<'a> {
    pub(crate) fn new(list: &'a [Package]) -> Self {
        let host = Packages::indexed(list, false);
        let groups = unit_groups::UnitGroups::read(&host, 0x07e0ac01);
        Self { host, groups }
    }
    pub(crate) fn lookup(&self, iid: u32) -> Result<Option<ResourceId>, Missing> {
        self.groups.simulation(&self.host, iid)
    }
    pub(crate) fn contains(&self, id: ResourceId) -> bool {
        self.host.index.contains_key(&id)
    }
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
    let targets = f.get(0x0ca5cf4a)?.array()?;
    // 1..=count denotes an ordinal, even without a label array.
    let value = if let Some(v) = targets.get(state as usize - 1) {
        v
    } else {
        let labels = f.get(0x0ca5cf4b)?.array()?;
        if labels.len() != targets.len() {
            return None;
        }
        let mut matches = labels
            .iter()
            .zip(targets)
            .filter(|(v, _)| matches!(v, Value::Key(k) if k.instance == state));
        let (_, v) = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        v
    };
    let Value::Key(k) = value else { return None };
    if !matches!(k.type_id, 0 | PROP) || k.instance == 0 {
        return None;
    }
    Some(ResourceId {
        type_id: PROP,
        group: if k.group == 0 { root.group } else { k.group },
        instance: k.instance,
    })
}
// The state selection edge and the parent edge are different. A state
// may point to a variant whose parent is the original lot.
struct Effective {
    props: PropertyFile,
    owners: [Option<ResourceId>; 4],
}
// For a group-less save record, a unique DLC candidate still needs evidence
// of its identity. Some EP1 lots explicitly select themselves as the normal
// graphics state but give their own LOD1 a different resource instance.
fn identifies_expansion_lot(base: &Effective, root: ResourceId) -> bool {
    let Some(Value::Key(model)) = base.props.get(LOD_MODEL_HASHES[0]).and_then(|p| p.scalar())
    else {
        return false;
    };
    model.type_id == visual::RW4
        && model.instance != 0
        && (model.instance == root.instance
            || (base.owners[0] == Some(root)
                && state_target(&base.props, root, 0x4527c498) == Some(root)))
}
fn effective(
    root: ResourceId,
    mut read: impl FnMut(ResourceId) -> Result<PropertyFile, Missing>,
) -> Result<Effective, Missing> {
    let mut props = PropertyFile::default();
    let mut owners = [None; 4];
    let mut id = root;
    let mut seen = std::collections::HashSet::new();
    loop {
        if seen.len() >= 64 || !seen.insert(id) {
            return Err(Missing::Inheritance(id));
        }
        let file = read(id)?;
        for hash in [0x0ca5cf4a, 0x0ca5cf4b, 0xfba610, 0xfba611, 0xfba613]
            .into_iter()
            .chain(LOD_MODEL_HASHES)
        {
            if props.get(hash).is_none()
                && let Some(p) = file.get(hash)
            {
                if let Some(i) = LOD_MODEL_HASHES.iter().position(|&h| h == hash) {
                    owners[i] = Some(id);
                }
                props.values.push(p.clone());
            }
        }
        let Some(p) = file.get(crate::properties::PARENT_HASH) else {
            break;
        };
        let Some(Value::Key(k)) = p.scalar().or_else(|| match p.array()? {
            [only] => Some(only),
            _ => None,
        }) else {
            return Err(Missing::Inheritance(id));
        };
        if k.instance == 0 {
            break;
        }
        if !matches!(k.type_id, 0 | PROP) {
            return Err(Missing::Inheritance(id));
        }
        id = ResourceId {
            type_id: PROP,
            group: if k.group == 0 { id.group } else { k.group },
            instance: k.instance,
        };
    }
    props.claimed_count = props.values.len() as u32;
    Ok(Effective { props, owners })
}

fn preview_target(
    f: &PropertyFile,
    root: ResourceId,
    state: u32,
    exists: impl FnOnce(ResourceId) -> bool,
) -> Option<(ResourceId, bool)> {
    if let Some(id) = state_target(f, root, state) {
        return Some((id, false));
    }
    // An unmatched state can itself be a graphics instance in this group.
    // Do not use that fallback to hide a malformed or broken explicit entry.
    let targets = f.get(0x0ca5cf4a);
    let labels = f.get(0x0ca5cf4b);
    if let Some(p) = targets {
        let count = p.array()?.len();
        if state as usize <= count {
            return None;
        }
        if let Some(p) = labels {
            let keys = p.array()?;
            if keys.len() != count
                || keys
                    .iter()
                    .any(|v| !matches!(v, Value::Key(k) if k.instance != state))
            {
                return None;
            }
        }
    } else if labels.is_some() {
        return None;
    }
    let direct = ResourceId {
        instance: state,
        ..root
    };
    if exists(direct) {
        return Some((direct, false));
    }
    if targets.is_none() {
        return Some((root, state != 0x4527c498));
    }
    (state_target(f, root, 0x4527c498) == Some(root)).then_some((root, true))
}
fn unique_graphics(
    instance: u32,
    mut links: impl Iterator<Item = ResourceId>,
) -> Result<Option<ResourceId>, Missing> {
    let first = links.next();
    if links.any(|id| Some(id) != first) {
        return Err(Missing::AmbiguousLot(instance));
    }
    Ok(first)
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
        let mut candidates = [0x43f0c000, 0x46f0c000, 0x53f0c000, 0x55f0c000, 0x61f0c000]
            .into_iter()
            .map(|group| ResourceId { group, ..root })
            .filter(|id| self.index.contains_key(id));
        let lot = candidates.next().ok_or(Missing::Property(root))?;
        if candidates.next().is_some() {
            return Err(Missing::AmbiguousLot(instance));
        }
        Ok(lot)
    }
    fn resolve(
        &self,
        (instance, group, state): (u32, u32, u32),
        detail: bool,
        groups: &unit_groups::UnitGroups,
    ) -> Result<Vec<Binding>, Missing> {
        let linked = groups.lookup(self, instance, group)?;
        let root = match linked {
            Some(id) => id,
            // Graphics-only package sets still support the original static view.
            None => self.root(instance, group)?,
        };
        let base = effective(root, |id| self.prop(id))?;
        let f = &base.props;
        if group == 0
            && linked.is_none()
            && root.group != 0x40e1c000
            && !identifies_expansion_lot(&base, root)
        {
            return Err(Missing::Lod(root));
        }
        let (graphics, normal_preview) =
            preview_target(f, root, state, |id| self.index.contains_key(&id))
                .ok_or(Missing::State(root, state))?;
        let g = if graphics == root {
            base
        } else {
            effective(graphics, |id| self.prop(id))?
        };
        let mut choices = Vec::new();
        for i in if detail && group == 0 {
            [0, 1, 2, 3]
        } else {
            [3, 2, 1, 0]
        } {
            let h = LOD_MODEL_HASHES[i];
            if let Some(Value::Key(k)) = g.props.get(h).and_then(|v| v.scalar()) {
                // cModelWorld resolves the model by group and instance.
                // Built-ins are registered in memory. Key their baked internal
                // transform by the exact graphics property, never a fake RW4.
                let model = if builtin::is_box(k) {
                    graphics
                } else {
                    if !matches!(k.type_id, 0 | visual::RW4) {
                        continue;
                    }
                    ResourceId {
                        type_id: visual::RW4,
                        group: if k.group == u32::MAX {
                            graphics.group
                        } else {
                            k.group
                        },
                        instance: k.instance,
                    }
                };
                if self.index.contains_key(&model) {
                    let lod_source = g.owners[i].ok_or(Missing::Lod(graphics))?;
                    choices.push(Binding {
                        lod_source,
                        lod_package: self.index[&lod_source],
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
        if choices.is_empty() {
            Err(Missing::Lod(graphics))
        } else {
            Ok(choices)
        }
    }
    fn decode(
        &self,
        model: ResourceId,
        remaining: &mut usize,
        atlas: Option<&mut facade::Atlas>,
    ) -> Result<Batch, Missing> {
        if *remaining == 0 {
            return Err(Missing::Budget);
        }
        let err = Missing::Geometry(model);
        if model.type_id == PROP {
            let g = effective(model, |id| self.prop(id))?;
            return builtin::box_mesh(model, self.index[&model], &g.props, remaining);
        }
        let scene = visual::scene(self.source(model).ok_or(err)?, self).map_err(|_| err)?;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let mut budget = *remaining;
        for mesh in &scene.meshes {
            budget = budget
                .checked_sub(mesh.vertices.len())
                .and_then(|n| n.checked_sub(mesh.triangles.len()))
                .ok_or(Missing::Budget)?;
            let offset = vertices.len() as u32;
            for v in &mesh.vertices {
                let p = v.position().ok_or(err)?;
                for i in 0..3 {
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
                vertices.push(p);
            }
            indices.extend(mesh.triangles.iter().flatten().map(|v| v + offset));
        }
        if indices.is_empty() {
            return Err(err);
        }
        if let Some(a) = atlas {
            a.add(self, &scene);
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
    build(city, map, list, budget, false, None)
}

/// Inspect individual facilities with finer lot geometry and a terrain cutaway.
/// The cutaway is a visualization only. It does not change any saved transform.
pub fn inspection(
    city: &City,
    map: &Package,
    list: &[Package],
    budget: u32,
) -> Result<Overview, visual::city::Error> {
    build(city, map, list, budget, true, None)
}
fn build(
    city: &City,
    map: &Package,
    list: &[Package],
    budget: u32,
    detail: bool,
    atlas: Option<&mut facade::Atlas>,
) -> Result<Overview, visual::city::Error> {
    let terrain = city.terrain_8k(map)?;
    build_terrain(city, &terrain, list, budget, detail, atlas)
}
pub(crate) fn build_terrain(
    city: &City,
    terrain: &visual::city::Terrain,
    list: &[Package],
    budget: u32,
    detail: bool,
    atlas: Option<&mut facade::Atlas>,
) -> Result<Overview, visual::city::Error> {
    let mut out = build_models(city, list, budget, detail, atlas)?;
    let cells = if detail && !out.batches.is_empty() {
        512u32
    } else {
        256
    };
    let side = terrain.side() as u32;
    let cells = cells.min(side);
    let stride = side / cells;
    let row = cells + 1;
    for y in 0..=cells {
        for x in 0..=cells {
            out.terrain.push(
                terrain
                    .vertex(
                        (x * stride).min(side - 1) as usize,
                        (y * stride).min(side - 1) as usize,
                    )
                    .ok_or(visual::city::Error::Terrain)?,
            );
            let i = y * row + x;
            if x < cells && y < cells {
                out.indices
                    .extend([i, i + 1, i + row, i + 1, i + row + 1, i + row]);
            }
        }
    }
    if detail && side == 1024 {
        for batch in &out.batches {
            for instance in &batch.instances {
                cutaway(
                    &mut out.terrain,
                    batch.local,
                    instance.bounds,
                    &instance.matrix,
                );
            }
        }
    }
    Ok(out)
}

fn build_models(
    city: &City,
    list: &[Package],
    budget: u32,
    detail: bool,
    mut atlas: Option<&mut facade::Atlas>,
) -> Result<Overview, visual::city::Error> {
    let host = Packages::indexed(list, atlas.is_some());
    let mut out = Overview {
        batches: vec![],
        unresolved: vec![],
        points: vec![],
        lines: vec![],
        terrain: vec![],
        indices: vec![],
    };
    let groups = unit_groups::UnitGroups::read(&host, 0x07e0ac00);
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
            let (binding, i) = (*bindings.entry(id).or_insert_with(|| {
                let choices = host.resolve(id, detail, &groups)?;
                let mut failure = Missing::Lod(choices[0].graphics);
                for binding in choices {
                    let model = binding.model;
                    match *decoded.entry(model).or_insert_with(|| {
                        let batch = host.decode(model, &mut remaining, atlas.as_deref_mut())?;
                        out.batches.push(batch);
                        Ok(out.batches.len() - 1)
                    }) {
                        Ok(i) => return Ok((binding, i)),
                        Err(err) => failure = err,
                    }
                }
                Err(failure)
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
impl Overview {
    /// Use all native 8 m samples without duplicating the last sample.
    pub fn full_ground(
        &mut self,
        terrain: &visual::city::Terrain,
    ) -> Result<(), visual::city::Error> {
        let n = terrain.side();
        if !matches!(n, 768 | 1024) {
            return Err(visual::city::Error::Terrain);
        }
        self.terrain.clear();
        self.indices.clear();
        self.terrain.reserve(n * n);
        self.indices.reserve(6 * (n - 1) * (n - 1));
        for y in 0..n {
            for x in 0..n {
                self.terrain
                    .push(terrain.vertex(x, y).ok_or(visual::city::Error::Terrain)?);
                if x + 1 < n && y + 1 < n {
                    let i = (x + y * n) as u32;
                    let r = n as u32;
                    self.indices
                        .extend([i, i + 1, i + r, i + 1, i + r + 1, i + r]);
                }
            }
        }
        for b in &self.batches {
            for i in &b.instances {
                cutaway(&mut self.terrain, b.local, i.bounds, &i.matrix);
            }
        }
        Ok(())
    }
}
// The map is a pre-construction height field. For the inspection mesh only,
// lower intersecting samples to the saved foundation plane. Project a grid
// cell onto each local axis to include its corners at oblique lots.
fn cutaway(grid: &mut [Point], local: Bounds, world: Bounds, m: &Mat4) {
    let row = grid.len().isqrt();
    let (half, step) = match row {
        768 => (3072., 8.),
        1024 => (4096., 8.),
        _ => (4096., 16.),
    };
    if m[2] != 0. || m[6] != 0. || m[10] <= 0. || local.center[2] + local.extent[2] <= 0. {
        return;
    }
    let range = |i: usize| {
        let center = (world.center[i] + half) / step;
        let half = world.extent[i] / step;
        ((center - half).floor() as usize).min(row - 1)
            ..=((center + half).ceil() as usize).min(row - 1)
    };
    let axes = [(m[0], m[1], local.extent[0]), (m[4], m[5], local.extent[1])];
    for y in range(1) {
        for x in range(0) {
            let p = &mut grid[y * row + x];
            if p[2] <= m[14] {
                continue;
            }
            let dx = p[0] - world.center[0];
            let dy = p[1] - world.center[1];
            if axes.iter().all(|&(a, b, e)| {
                (dx * a + dy * b).abs() <= e * (a * a + b * b) + step * (a.abs() + b.abs())
            }) {
                p[2] = m[14];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn variant_inherits_lods_by_column_without_reselecting_the_state() {
        let root = ResourceId {
            type_id: PROP,
            group: 1,
            instance: 12,
        };
        let child = ResourceId { group: 2, ..root };
        let key = |hash, group, instance| Property {
            hash,
            prop_type: PropType::Key,
            encoding: Default::default(),
            kind: Kind::Scalar(Value::Key(Key {
                type_id: 0,
                group,
                instance,
            })),
        };
        let file = |values: Vec<Property>| PropertyFile {
            claimed_count: values.len() as u32,
            values,
        };
        let inherited = effective(child, |id| {
            if id == child {
                Ok(file(vec![
                    key(crate::properties::PARENT_HASH, 1, 12),
                    key(LOD_MODEL_HASHES[1], 0, 222),
                ]))
            } else {
                assert_eq!(id, root);
                Ok(file(vec![
                    key(LOD_MODEL_HASHES[0], 0, 111),
                    key(LOD_MODEL_HASHES[1], 0, 999),
                ]))
            }
        })
        .unwrap();
        assert_eq!(inherited.owners, [Some(root), Some(child), None, None]);
        assert!(
            matches!(inherited.props.get(LOD_MODEL_HASHES[1]).unwrap().scalar(),Some(Value::Key(k)) if k.instance==222)
        );
        assert_eq!(
            preview_target(&inherited.props, child, 0x4527c498, |_| false),
            Some((child, false))
        );
        assert!(matches!(
            effective(root, |_| Ok(file(vec![key(
                crate::properties::PARENT_HASH,
                0,
                12
            )]))),
            Err(Missing::Inheritance(_))
        ));
    }

    #[test]
    fn cutaway_only_lowers_samples_touching_the_rotated_footprint() {
        let mut grid = vec![[0., 0., 7.]; 513 * 513];
        let center = 256 * 513 + 256;
        grid[center - 1] = [-16., 0., -5.];
        let local = Bounds {
            center: [0., 0., 10.],
            extent: [32., 4., 10.],
        };
        let m = [
            0., 1., 0., 0., -1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 2., 1.,
        ];
        cutaway(&mut grid, local, local.transformed(&m), &m);
        assert_eq!(grid[center][2], 2.);
        assert_eq!(grid[center - 1][2], -5.);
        assert_eq!(grid[center + 2][2], 7.);
        assert_eq!(grid[center + 2 * 513][2], 2.);
    }

    #[test]
    fn graphics_links_accept_aliases_but_not_conflicting_targets() {
        let lot = ResourceId {
            type_id: PROP,
            group: 0x61f0c000,
            instance: 55,
        };
        assert_eq!(unique_graphics(42, [].into_iter()), Ok(None));
        assert_eq!(unique_graphics(42, [lot, lot].into_iter()), Ok(Some(lot)));
        let other = ResourceId {
            instance: 56,
            ..lot
        };
        assert_eq!(
            unique_graphics(42, [lot, other].into_iter()),
            Err(Missing::AmbiguousLot(42))
        );
    }
    #[test]
    fn dlc_requires_missing_default_and_unique_lot() {
        let mut host = Packages {
            list: &[],
            index: HashMap::new(),
        };
        let id = ResourceId {
            type_id: PROP,
            group: 0x53f0c000,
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
    fn expansion_alias_requires_own_model_and_unique_normal_state() {
        let root = ResourceId {
            type_id: PROP,
            group: 0x61f0c000,
            instance: 42,
        };
        let key = |type_id, instance| {
            Value::Key(Key {
                type_id,
                group: 0,
                instance,
            })
        };
        let prop = |hash, kind| Property {
            hash,
            kind,
            prop_type: PropType::Key,
            encoding: Default::default(),
        };
        let candidate = |targets: &[u32], ty| Effective {
            props: PropertyFile {
                claimed_count: 3,
                values: vec![
                    prop(LOD_MODEL_HASHES[0], Kind::Scalar(key(ty, 73))),
                    prop(
                        0x0ca5cf4a,
                        Kind::Array(targets.iter().map(|&i| key(0, i)).collect()),
                    ),
                    prop(
                        0x0ca5cf4b,
                        Kind::Array(vec![key(0, 0x4527c498); targets.len()]),
                    ),
                ],
            },
            owners: [Some(root), None, None, None],
        };
        let mut base = candidate(&[42], visual::RW4);
        assert!(identifies_expansion_lot(&base, root));
        base.owners[0] = Some(ResourceId {
            instance: 73,
            ..root
        });
        assert!(!identifies_expansion_lot(&base, root));
        for targets in [&[][..], &[73], &[42, 42]] {
            assert!(!identifies_expansion_lot(
                &candidate(targets, visual::RW4),
                root
            ));
        }
        assert!(!identifies_expansion_lot(&candidate(&[42], PROP), root));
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
        assert_eq!(
            preview_target(&PropertyFile::default(), root, 123, |_| false),
            Some((root, true))
        );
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
        let mut ordinal = file(&[]);
        ordinal.values.pop();
        ordinal.claimed_count = 1;
        assert_eq!(state_target(&ordinal, root, 2), Some(own));
        assert_eq!(state_target(&file(&[2, 1]), root, 2), Some(own));
        let direct = ResourceId {
            instance: 77,
            ..root
        };
        assert_eq!(
            preview_target(&f, root, 77, |id| id == direct),
            Some((direct, false))
        );
        assert_eq!(preview_target(&file(&[77, 77]), root, 77, |_| true), None);
        assert_eq!(preview_target(&f, own, 77, |_| false), Some((own, true)));
        assert_eq!(preview_target(&f, root, 77, |_| false), None);
        assert_eq!(
            preview_target(&f, own, normal, |_| false),
            Some((own, false))
        );
        assert_eq!(
            preview_target(&file(&[normal, normal]), own, 77, |_| false),
            None
        );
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

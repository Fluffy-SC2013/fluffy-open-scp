//! Persistent geometry and sparse instance writes. One resident scene per city.
use super::terrain::Strips;
use super::visibility::{Box3, Plan, Planes, Run, Submission, View};
use super::{CityPass, check_mesh};
use crate::{ResourceId, restoration::Overview, rw4::Mat4, visual::playback::Frame};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
};
use wgpu::{
    Buffer, BufferUsages, Device, Queue,
    util::{BufferInitDescriptor, DeviceExt},
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// Includes the terrain draw, excludes empty batches.
    pub reused_meshes: usize,
    pub geometry_bytes: u64,
    pub transform_bytes: u64,
}
struct Mesh {
    bounds: Option<Box3>,
    vertices: Buffer,
    indices: Buffer,
    count: u32,
    fingerprint: [u8; 32],
}
struct Draw {
    mesh: Mesh,
    range: Range<u32>,
}
struct State {
    matrices: Vec<Mat4>,
    slots: HashMap<u64, (ResourceId, usize)>,
}
pub(super) struct Resident {
    draws: Vec<Draw>,
    lookup: HashMap<Option<ResourceId>, usize>,
    transforms: Buffer,
    state: State,
    pub(super) terrain: Vec<[f32; 3]>,
    terrain_indices: [u8; 32],
    strips: Strips,
}
fn buffer(device: &Device, data: &[u8], usage: BufferUsages) -> Result<Buffer, &'static str> {
    if data.len() as u64 > device.limits().max_buffer_size {
        return Err("city exceeds GPU buffer limit");
    }
    Ok(device.create_buffer_init(&BufferInitDescriptor {
        label: Some("OpenSCP city"),
        contents: data,
        usage,
    }))
}
fn fingerprint(v: &[[f32; 3]], i: &[u32]) -> [u8; 32] {
    Sha256::new()
        .chain_update((v.len() as u64).to_le_bytes())
        .chain_update(bytemuck::cast_slice::<_, u8>(v))
        .chain_update(bytemuck::cast_slice::<_, u8>(i))
        .finalize()
        .into()
}
fn mesh(
    device: &Device,
    previous: Option<&Mesh>,
    v: &[[f32; 3]],
    i: &[u32],
    changes: &mut Changes,
    terrain: bool,
) -> Result<Mesh, &'static str> {
    check_mesh(v, i)?;
    let count = u32::try_from(i.len()).map_err(|_| "index limit")?;
    let fingerprint = fingerprint(v, i);
    if let Some(old) = previous.filter(|p| p.fingerprint == fingerprint) {
        changes.reused_meshes += 1;
        return Ok(Mesh {
            bounds: old.bounds,
            vertices: old.vertices.clone(),
            indices: old.indices.clone(),
            count,
            fingerprint,
        });
    }
    let usage = if terrain {
        BufferUsages::VERTEX | BufferUsages::COPY_DST
    } else {
        BufferUsages::VERTEX
    };
    let vertices = buffer(device, bytemuck::cast_slice(v), usage)?;
    let indices = buffer(device, bytemuck::cast_slice(i), BufferUsages::INDEX)?;
    changes.geometry_bytes += vertices.size() + indices.size();
    Ok(Mesh {
        bounds: (!terrain).then(|| Box3::new(v)),
        vertices,
        indices,
        count,
        fingerprint,
    })
}

// Adjacent changes share a single queue write. The old tail is unreachable
// after a shrink, so treat it as dirty if a later scene grows again.
fn dirty<T: PartialEq>(old: &[T], new: &[T], mut write: impl FnMut(usize, &[T])) -> u64 {
    let mut count = 0;
    let mut start = None;
    for (i, m) in new.iter().enumerate() {
        if old.get(i) != Some(m) {
            start.get_or_insert(i);
            count += 1;
        } else if let Some(first) = start.take() {
            write(first, &new[first..i]);
        }
    }
    if let Some(first) = start {
        write(first, &new[first..])
    }
    count * std::mem::size_of::<T>() as u64
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Layer {
    All,
    Ground,
    Buildings,
    Normals,
}
impl Layer {
    pub(super) fn includes(self, id: usize) -> bool {
        match self {
            Self::All => true,
            Self::Ground => id == 0,
            Self::Buildings | Self::Normals => id != 0,
        }
    }
}

impl Resident {
    pub(super) fn prepare(
        device: &Device,
        scene: &Overview,
        previous: Option<(&Self, &Queue)>,
    ) -> Result<(Self, Changes), &'static str> {
        let mut changes = Changes::default();
        let mut draws = Vec::new();
        let mut lookup = HashMap::new();
        let mut slots = HashMap::new();
        let mut matrices = vec![[
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ]];
        let terrain_indices = Sha256::digest(bytemuck::cast_slice::<_, u8>(&scene.indices)).into();
        let patch = previous.filter(|(r, _)| {
            r.terrain.len() == scene.terrain.len() && r.terrain_indices == terrain_indices
        });
        let mut add = |key, v: &[[f32; 3]], i: &[u32], range| {
            if lookup.insert(key, draws.len()).is_some() {
                return Err("duplicate city model");
            }
            let old = previous.and_then(|(r, _)| r.lookup.get(&key).map(|&j| &r.draws[j].mesh));
            draws.push(Draw {
                mesh: if let (None, Some((r, _))) = (key, patch) {
                    check_mesh(v, i)?;
                    let old = &r.draws[0].mesh;
                    let fingerprint = fingerprint(v, i);
                    if fingerprint == old.fingerprint {
                        changes.reused_meshes += 1;
                    }
                    Mesh {
                        bounds: old.bounds,
                        vertices: old.vertices.clone(),
                        indices: old.indices.clone(),
                        count: old.count,
                        fingerprint,
                    }
                } else {
                    mesh(device, old, v, i, &mut changes, key.is_none())?
                },
                range,
            });
            Ok(())
        };
        add(None, &scene.terrain, &scene.indices, 0..1)?;
        for batch in &scene.batches {
            if batch.instances.is_empty() {
                continue;
            }
            let start = matrices.len() as u32;
            for instance in &batch.instances {
                if !instance.matrix.iter().all(|x| x.is_finite()) {
                    return Err("invalid city transform");
                }
                if slots
                    .insert(instance.key, (batch.model, matrices.len()))
                    .is_some()
                {
                    return Err("duplicate city instance");
                }
                matrices.push(instance.matrix);
            }
            let end = u32::try_from(matrices.len()).map_err(|_| "instance limit")?;
            add(
                Some(batch.model),
                &batch.vertices,
                &batch.indices,
                start..end,
            )?;
        }
        let strips = match patch {
            Some((old, _)) if old.terrain == scene.terrain => old.strips.clone(),
            _ => Strips::new(&scene.terrain, &scene.indices),
        };
        // All fallible validation finishes before touching a shared buffer.
        let transforms = if let Some((old, q)) =
            previous.filter(|(r, _)| r.transforms.size() >= matrices.len() as u64 * 64)
        {
            changes.transform_bytes = dirty(&old.state.matrices, &matrices, |first, values| {
                q.write_buffer(
                    &old.transforms,
                    first as u64 * 64,
                    bytemuck::cast_slice(values),
                )
            });
            old.transforms.clone()
        } else {
            let t = buffer(
                device,
                bytemuck::cast_slice(&matrices),
                BufferUsages::VERTEX | BufferUsages::COPY_DST,
            )?;
            changes.transform_bytes = t.size();
            t
        };
        if let Some((old, q)) = patch {
            changes.geometry_bytes += dirty(&old.terrain, &scene.terrain, |first, values| {
                q.write_buffer(
                    &old.draws[0].mesh.vertices,
                    first as u64 * 12,
                    bytemuck::cast_slice(values),
                )
            });
        }
        Ok((
            Self {
                terrain: scene.terrain.clone(),
                terrain_indices,
                strips,
                draws,
                lookup,
                transforms,
                state: State { matrices, slots },
            },
            changes,
        ))
    }
    pub(super) fn len(&self) -> usize {
        self.draws.len()
    }
    // Preserve submission order for potentially coplanar surfaces. Splitting
    // a multi-material instanced draw also changes part order, so leave a
    // batch intact if any two instances in it can touch.
    fn front_to_back(&self, runs: &[Run], planes: &Planes, m: Mat4) -> Option<Vec<Run>> {
        type Bounds = ([f32; 3], [f32; 3]);
        let touch = |(a, b): Bounds, (c, d): Bounds| {
            (0..3).all(|k| a[k] <= d[k] + 0.05 && c[k] <= b[k] + 0.05)
        };
        let mut candidates = Vec::new();
        for run in runs.iter().filter(|r| r.id != 0) {
            let b = self.draws[run.id].mesh.bounds?;
            let start = candidates.len();
            let mut overlap = false;
            for k in run.instances.clone() {
                let mat = &self.state.matrices[k as usize];
                if !planes.visible(b, mat) {
                    continue;
                }
                let bounds = b.world(mat)?;
                overlap |= candidates[start..].iter().any(|&(a, _)| touch(a, bounds));
                candidates.push((
                    bounds,
                    Run {
                        id: run.id,
                        indices: run.indices.clone(),
                        instances: k..k + 1,
                    },
                ));
            }
            if overlap {
                let mut bounds = candidates[start].0;
                for (other, _) in candidates.drain(start..) {
                    for i in 0..3 {
                        bounds.0[i] = bounds.0[i].min(other.0[i]);
                        bounds.1[i] = bounds.1[i].max(other.1[i]);
                    }
                }
                candidates.push((
                    bounds,
                    Run {
                        id: run.id,
                        indices: run.indices.clone(),
                        instances: run.instances.clone(),
                    },
                ));
            }
        }
        // Sort only ready nodes, with an edge per possible depth tie.
        let mut after = vec![Vec::new(); candidates.len()];
        let mut blockers = vec![0usize; candidates.len()];
        let mut ready = Vec::new();
        for (i, &(bounds, _)) in candidates.iter().enumerate() {
            for j in 0..i {
                if touch(bounds, candidates[j].0) {
                    after[j].push(i);
                    blockers[i] += 1;
                }
            }
            if blockers[i] == 0 {
                ready.push(i);
            }
        }
        let depth = candidates
            .iter()
            .map(|&((lo, hi), _)| {
                (0..3)
                    .map(|i| m[i * 4 + 3] * if m[i * 4 + 3] > 0. { lo[i] } else { hi[i] })
                    .sum::<f32>()
            })
            .collect::<Vec<_>>();
        let mut order = Vec::with_capacity(candidates.len());
        while !ready.is_empty() {
            let slot =
                (0..ready.len()).min_by(|&a, &b| depth[ready[a]].total_cmp(&depth[ready[b]]))?;
            let i = ready.swap_remove(slot);
            let run = &candidates[i].1;
            order.push(Run {
                id: run.id,
                indices: run.indices.clone(),
                instances: run.instances.clone(),
            });
            for &next in &after[i] {
                blockers[next] -= 1;
                if blockers[next] == 0 {
                    ready.push(next);
                }
            }
        }
        Some(order)
    }
    pub(super) fn plan<'a>(&self, view: &'a mut View) -> &'a Plan {
        view.plan.get_or_insert_with(|| {
            let planes = view
                .camera
                .as_ref()
                .filter(|_| !view.disabled)
                .map(Planes::new);
            let mut ranges = Vec::new();
            if let Some(p) = &planes
                && self.draws.len() >= 4096
                && std::thread::available_parallelism().is_ok_and(|n| n.get() >= 4)
                && ranges.try_reserve_exact(self.draws.len()).is_ok()
            {
                ranges.extend(
                    self.draws
                        .iter()
                        .filter_map(|d| d.mesh.bounds.map(|bounds| (bounds, d.range.clone()))),
                );
                super::visibility::prepare_ranges(p, &self.state.matrices, &mut ranges);
            }
            let mut prepared = ranges.into_iter();
            let mut runs = Vec::with_capacity(self.draws.len());
            let mut stats = Submission::default();
            for (id, d) in self.draws.iter().enumerate() {
                let mut range = d.range.clone();
                if let (Some(p), Some(b)) = (&planes, d.mesh.bounds) {
                    // Trim both ends only. Fragmented batches never cost extra draws.
                    range = match prepared.next() {
                        Some((_, range)) => range,
                        None => super::visibility::trim(p, &self.state.matrices, b, range),
                    };
                    if range.is_empty() {
                        continue;
                    }
                }
                let mut indices = 0..d.mesh.count;
                if id == 0 && !view.terrain_disabled {
                    if let Some(p) = &planes {
                        indices = self.strips.range(p);
                        if indices.is_empty() {
                            continue;
                        }
                    }
                }
                stats.draws += 1;
                if id != 0 {
                    stats.instances += range.len();
                }
                stats.triangles += range.len() as u64 * (indices.len() / 3) as u64;
                runs.push(Run {
                    id,
                    indices,
                    instances: range,
                });
            }
            if view.order_opaque
                && stats.instances <= 1024
                && let (Some(p), Some(m)) = (&planes, view.camera)
                && let Some(ordered) = self.front_to_back(&runs, p, m)
            {
                runs.retain(|r| r.id == 0);
                runs.extend(ordered);
                stats.draws = runs.len();
                stats.instances = runs
                    .iter()
                    .filter(|r| r.id != 0)
                    .map(|r| r.instances.len())
                    .sum();
                stats.triangles = runs
                    .iter()
                    .map(|r| r.instances.len() as u64 * (r.indices.len() / 3) as u64)
                    .sum();
            }
            (runs, stats)
        })
    }
    pub(super) fn index_count(&self, slot: usize) -> u32 {
        self.draws[slot].mesh.count
    }
    pub(super) fn is_ground(&self, slot: usize) -> bool {
        self.lookup.get(&None) == Some(&slot)
    }
    pub(super) fn color_slot(&self, id: ResourceId, count: usize) -> Result<usize, &'static str> {
        let i = *self
            .lookup
            .get(&Some(id))
            .ok_or("missing resident color mesh")?;
        if self.draws[i].mesh.vertices.size() != count as u64 * 12 {
            return Err("resident UV count");
        }
        Ok(i)
    }
    pub(super) fn record<'a>(
        &'a self,
        encoder: &mut wgpu::RenderBundleEncoder<'a>,
        runs: &[Run],
        city: &'a CityPass,
    ) {
        encoder.set_vertex_buffer(1, self.transforms.slice(..));
        for run in runs {
            let mesh = &self.draws[run.id].mesh;
            encoder.set_vertex_buffer(0, mesh.vertices.slice(..));
            encoder.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            if city.daylight.is_some() || city.colors.is_some() {
                city.surfaces(run, false, |pipeline, group, indices| {
                    encoder.set_pipeline(pipeline);
                    encoder.set_bind_group(0, group, &[]);
                    encoder.draw_indexed(indices, 0, run.instances.clone());
                });
            } else {
                encoder.draw_indexed(run.indices.clone(), 0, run.instances.clone());
            }
        }
    }

    pub(super) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: &mut View,
        city: Option<&CityPass>,
        layer: Layer,
    ) {
        pass.set_vertex_buffer(1, self.transforms.slice(..));
        for run in &self.plan(view).0 {
            if !layer.includes(run.id) {
                continue;
            }
            let draw = &self.draws[run.id];
            pass.set_vertex_buffer(0, draw.mesh.vertices.slice(..));
            pass.set_index_buffer(draw.mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            if let Some(city) = city.filter(|c| c.daylight.is_some() || c.colors.is_some()) {
                city.surfaces(run, layer == Layer::Normals, |pipeline, group, indices| {
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, group, &[]);
                    pass.draw_indexed(indices, 0, run.instances.clone());
                });
            } else {
                pass.draw_indexed(run.indices.clone(), 0, run.instances.clone());
            }
        }
    }
}

impl State {
    fn staged(
        &self,
        frame: &Frame,
        generation: u64,
        scales: &BTreeMap<u64, f32>,
    ) -> Result<Vec<Mat4>, &'static str> {
        let mut matrices = self.matrices.clone();
        let mut error = None;
        frame.visit(|item| {
            if error.is_some() {
                return;
            }
            let Some(&(model, index)) = self.slots.get(&item.id) else {
                error = Some("unknown city instance");
                return;
            };
            if generation != item.generation || model != item.model {
                error = Some("stale city binding");
                return;
            }
            let Some(&scale) = scales.get(&item.id) else {
                error = Some("missing instance scale");
                return;
            };
            let mut matrix = item.pose.matrix();
            for x in &mut matrix[..12] {
                *x *= scale
            }
            if scale <= 0. || !matrix.iter().all(|v| v.is_finite()) {
                error = Some("invalid city transform");
                return;
            }
            matrices[index] = matrix;
        });
        if let Some(reason) = error {
            return Err(reason);
        }
        Ok(matrices)
    }
}
impl CityPass {
    /// Call between submissions, on the same device and queue as upload.
    /// Keep the old scene on validation failure. Camera remains host-owned.
    pub fn update(
        &mut self,
        device: &Device,
        queue: &Queue,
        scene: &Overview,
    ) -> Result<Changes, &'static str> {
        let (next, changes) = Resident::prepare(device, scene, Some((&self.resident, queue)))?;
        self.resident = next;
        self.roads.clear();
        self.lots = None;
        self.decals = None;
        self.props = None;
        self.colors = None;
        self.daylight = None;
        self.invalidate();
        Ok(changes)
    }
    /// Apply a pose-only frame from the current city's playback channel.
    /// Bind all supplied instances to this generation, with scales from the
    /// matching Prepared snapshot. Omitted IDs keep their pose. Use update
    /// for additions, removals and model changes. Does not change CPU bounds.
    pub fn apply_frame(
        &mut self,
        queue: &Queue,
        frame: &Frame,
        generation: u64,
        scales: &BTreeMap<u64, f32>,
    ) -> Result<u64, &'static str> {
        let r = &mut self.resident;
        let next = r.state.staged(frame, generation, scales)?;
        let bytes = dirty(&r.state.matrices, &next, |first, values| {
            queue.write_buffer(
                &r.transforms,
                first as u64 * 64,
                bytemuck::cast_slice(values),
            )
        });
        r.state.matrices = next;
        if bytes != 0 {
            self.invalidate();
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sparse_ranges() {
        let a = [0f32; 16];
        let b = [1f32; 16];
        let mut ranges = vec![];
        assert_eq!(
            dirty(&[a, a, a, a], &[a, b, b, a, a], |i, v| ranges
                .push((i, v.len()))),
            192
        );
        assert_eq!(ranges, [(1, 2), (4, 1)]);
        assert_eq!(dirty(&[a, b], &[a], |_, _| panic!()), 0);
    }
    #[test]
    fn fingerprints_include_payload_and_boundary() {
        let v = [[0.; 3]; 3];
        let mut other = v;
        other[2][0] = 1.;
        assert_ne!(fingerprint(&v, &[0, 1, 2]), fingerprint(&other, &[0, 1, 2]));
        assert_ne!(fingerprint(&v, &[0, 1, 2]), fingerprint(&v, &[0, 2, 1]));
        assert_ne!(fingerprint(&v, &[0, 0, 0]), fingerprint(&v[..2], &[0; 6]));
    }
    #[test]
    fn playback_validates_generation_identity_and_scale() {
        use crate::visual::{
            playback::{Camera, Instance, Pose, World, channel},
            timeline::Snapshot,
        };
        use std::time::Duration;
        let pose = Pose::new([7., 8., 9.], [0., 0., 0., 1.]).unwrap();
        let model = ResourceId {
            instance: 11,
            group: 0,
            type_id: 1,
        };
        let state = State {
            slots: HashMap::from([(12, (model, 1))]),
            matrices: vec![[0.; 16]; 2],
        };
        let world = World::new(
            Camera { cut: 0, pose },
            vec![Instance {
                id: 12,
                generation: 23,
                model,
                pose,
            }],
            1,
        )
        .unwrap();
        let (_, player) = channel(Snapshot {
            at: Duration::ZERO,
            tick: 1,
            value: world,
        });
        let frame = player.frame(Duration::ZERO, Duration::ZERO);
        let scales = BTreeMap::from([(12, 2.)]);
        assert!(state.staged(&frame, 22, &scales).is_err());
        assert!(state.staged(&frame, 23, &BTreeMap::new()).is_err());
        let next = state.staged(&frame, 23, &scales).unwrap();
        assert_eq!(next[1][0], 2.);
        assert_eq!(&next[1][12..], &[7., 8., 9., 1.]);
        assert_eq!(dirty(&state.matrices, &next, |i, _| assert_eq!(i, 1)), 64);
    }
}
impl State {
    fn plan(&self, p: &super::stream::Packet) -> Result<Vec<(usize, Mat4)>, &'static str> {
        let mut edits = Vec::with_capacity(p.edits.len());
        for &(key, model, m) in &p.edits {
            let &(expected, i) = self.slots.get(&key).ok_or("unknown instance")?;
            if model != expected {
                return Err("model changed");
            }
            if !m.iter().all(|x| x.is_finite()) || [m[3], m[7], m[11], m[15]] != [0., 0., 0., 1.] {
                return Err("invalid affine transform");
            }
            edits.push((i, m));
        }
        edits.sort_unstable_by_key(|e| e.0);
        if edits.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err("duplicate instance");
        }
        edits.retain(|(i, m)| self.matrices[*i] != *m);
        Ok(edits)
    }
}
impl Resident {
    pub(super) fn room_states(&self, saved: &super::SavedBuildings) -> Vec<[f32; 2]> {
        let mut values = vec![[0.5, 1.]; self.state.matrices.len()];
        for (key, (_, slot)) in &self.state.slots {
            if let Some(light) = saved.lights.get(key) {
                values[*slot] = *light;
            }
        }
        values
    }
    pub(super) fn key_for_index(&self, index: u32) -> Option<u64> {
        self.state
            .slots
            .iter()
            .find_map(|(&key, &(_, slot))| (slot == index as usize).then_some(key))
    }
    pub(super) fn validate_packet(&self, p: &super::stream::Packet) -> Result<(), &'static str> {
        self.state.plan(p).map(drop)
    }

    // Only after validation against this resident scene.
    pub(super) fn current_transform(&self, key: u64) -> Mat4 {
        self.state.matrices[self.state.slots[&key].1]
    }
    // Snapshot before applying the packet. Untrusted edits are validated
    // by the receiver before the captured state can be submitted.
    pub(super) fn motion_source(&self, key: u64) -> Option<(usize, Mat4)> {
        let &(model, slot) = self.state.slots.get(&key)?;
        Some((*self.lookup.get(&Some(model))?, self.state.matrices[slot]))
    }
    pub(super) fn motion_mesh(&self, slot: usize) -> (&Buffer, &Buffer, u32) {
        let mesh = &self.draws[slot].mesh;
        (&mesh.vertices, &mesh.indices, mesh.count)
    }
}
impl CityPass {
    pub(super) fn patch(
        &mut self,
        queue: &Queue,
        p: &super::stream::Packet,
    ) -> Result<u64, &'static str> {
        let edits = self.resident.state.plan(p)?;
        if edits.is_empty() {
            return Ok(0);
        }
        // A bundle references the transform buffer, not a copy of its contents.
        // The opaque plan also depends on distances and overlap.
        let view = self.view.get_mut().unwrap();
        let resident = &self.resident;
        let changed = view
            .camera
            .as_ref()
            .filter(|_| !view.disabled && view.plan.is_some())
            .is_some_and(|camera| {
                let planes = Planes::new(camera);
                edits.iter().any(|(index, next)| {
                    // Draws occupy contiguous, ordered ranges starting with terrain at zero.
                    let draw = resident
                        .draws
                        .partition_point(|d| d.range.end as usize <= *index);
                    resident.draws[draw].mesh.bounds.is_some_and(|b| {
                        planes.visible(b, &resident.state.matrices[*index])
                            != planes.visible(b, next)
                    })
                })
            });
        if changed || view.order_opaque {
            self.invalidate();
        } else {
            self.revision
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let matrices = &mut self.resident.state.matrices;
        let mut start = 0;
        while start < edits.len() {
            let first = edits[start].0;
            let mut end = first;
            while start < edits.len() && edits[start].0 == end {
                matrices[end] = edits[start].1;
                start += 1;
                end += 1;
            }
            queue.write_buffer(
                &self.resident.transforms,
                first as u64 * 64,
                bytemuck::cast_slice(&matrices[first..end]),
            );
        }
        Ok(edits.len() as u64 * 64)
    }
}

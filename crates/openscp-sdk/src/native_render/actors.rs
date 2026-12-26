//! Dynamic geometry shares the city camera and depth buffer. Actors are visual
//! only and never enter the persistent building registry or picking pass.
use super::*;

pub(super) struct Actors {
    meshes: Vec<(Buffer, Buffer, u32)>,
    transforms: Buffer,
    draws: Vec<(usize, std::ops::Range<u32>)>,
    matrices: Vec<[f32; 16]>,
}
impl Actors {
    pub(super) fn motion_mesh(&self, slot: usize) -> (&Buffer, &Buffer, u32) {
        let (v, i, count) = &self.meshes[slot];
        (v, i, *count)
    }
}

// Preserve depth ties and source order. Only adjacent identical meshes merge.
fn runs(frame: &[(usize, [f32; 16])]) -> impl Iterator<Item = (usize, std::ops::Range<u32>)> + '_ {
    let mut first = 1;
    frame.chunk_by(|a, b| a.0 == b.0).map(move |group| {
        let start = first;
        first += group.len() as u32;
        (group[0].0, start..first)
    })
}

impl CityPass {
    /// Replace the visual actor mesh library and clear all prior placements.
    /// Pass an empty slice to remove the layer. Use the city's device.
    pub fn set_actor_meshes(
        &mut self,
        device: &Device,
        meshes: &[(Vec<[f32; 3]>, Vec<u32>)],
    ) -> Result<(), &'static str> {
        let mut buffers = Vec::new();
        for (v, i) in meshes {
            check_mesh(v, i)?;
            let upload = |contents: &[u8], usage| {
                if contents.len() as u64 > device.limits().max_buffer_size {
                    return Err("actor geometry exceeds device limit");
                }
                Ok(device.create_buffer_init(&util::BufferInitDescriptor {
                    label: Some("actor geometry"),
                    contents,
                    usage,
                }))
            };
            buffers.push((
                upload(bytemuck::cast_slice(v), BufferUsages::VERTEX)?,
                upload(bytemuck::cast_slice(i), BufferUsages::INDEX)?,
                u32::try_from(i.len()).map_err(|_| "actor index overflow")?,
            ));
        }
        self.actors = (!buffers.is_empty()).then(|| Actors {
            meshes: buffers,
            transforms: device.create_buffer(&BufferDescriptor {
                label: Some("actor positions"),
                size: 64 * 4097,
                usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            draws: Vec::new(),
            matrices: Vec::new(),
        });
        self.revision
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    /// Replace up to 4096 visual placements (mesh index, column-major world matrix).
    pub fn set_actors(
        &mut self,
        queue: &Queue,
        frame: &[(usize, [f32; 16])],
    ) -> Result<(), &'static str> {
        self.validate_actors(frame)?;
        self.update_actors(queue, frame);
        Ok(())
    }
    pub(super) fn validate_actors(&self, frame: &[(usize, [f32; 16])]) -> Result<(), &'static str> {
        let a = self.actors.as_ref().ok_or("no actor meshes")?;
        if frame.len() > 4096
            || frame
                .iter()
                .any(|(id, m)| *id >= a.meshes.len() || !m.iter().all(|x| x.is_finite()))
        {
            return Err("invalid actor placements");
        }
        Ok(())
    }
    pub(super) fn update_actors(&mut self, queue: &Queue, frame: &[(usize, [f32; 16])]) -> u64 {
        let a = self.actors.as_mut().expect("validated mesh library");
        let same_layout = runs(frame).eq(a.draws.iter().cloned());
        let changed = |i: usize| a.matrices.get(i) != Some(&frame[i].1);
        let first = (0..frame.len()).find(|&i| changed(i));
        if same_layout && first.is_none() {
            return 0;
        }
        let last = first.map(|i| (i..frame.len()).rfind(|&j| changed(j)).unwrap() + 1);
        a.matrices.truncate(frame.len());
        let mut bytes = 0;
        if let (Some(start), Some(end)) = (first, last) {
            a.matrices.resize(frame.len(), [0.; 16]);
            for (slot, (_, m)) in a.matrices[start..end].iter_mut().zip(&frame[start..end]) {
                *slot = *m;
            }
            // Instance zero is reserved for terrain in city.wgsl.
            queue.write_buffer(
                &a.transforms,
                64 * (start as u64 + 1),
                bytemuck::cast_slice(&a.matrices[start..end]),
            );
            bytes = (end - start) as u64 * 64;
        }
        if !same_layout {
            a.draws.clear();
            a.draws.extend(runs(frame));
        }
        self.revision
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        bytes
    }
    /// Number of indexed draws per geometry pass, after adjacent instancing.
    pub fn actor_draws(&self) -> usize {
        self.actors.as_ref().map_or(0, |a| a.draws.len())
    }

    pub(super) fn draw_actors(&self, pass: &mut RenderPass<'_>) {
        let Some(a) = &self.actors else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(1, a.transforms.slice(..));
        for (id, instances) in &a.draws {
            let (v, i, count) = &a.meshes[*id];
            pass.set_vertex_buffer(0, v.slice(..));
            pass.set_index_buffer(i.slice(..), IndexFormat::Uint32);
            pass.draw_indexed(0..*count, 0, instances.clone());
        }
    }
}

#[test]
fn adjacent_mesh_instances_preserve_order_and_reserved_zero() {
    let f = [2, 2, 1, 1, 1, 2].map(|i| (i, [0.; 16]));
    assert_eq!(
        runs(&f).collect::<Vec<_>>(),
        [(2, 1..3), (1, 3..6), (2, 6..7)]
    );
    assert_eq!(runs(&[]).count(), 0);
    assert_eq!(
        runs(&vec![(4, [0.; 16]); 4096]).collect::<Vec<_>>(),
        [(4, 1..4097)]
    );
}

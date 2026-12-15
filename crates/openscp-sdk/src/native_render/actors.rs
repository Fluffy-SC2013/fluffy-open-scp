//! Dynamic geometry shares the city camera and depth buffer. Actors are visual
//! only and never enter the persistent building registry or picking pass.
use super::*;

pub(super) struct Actors {
    meshes: Vec<(Buffer, Buffer, u32)>,
    transforms: Buffer,
    draws: Vec<usize>,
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
        let a = self.actors.as_mut().ok_or("no actor meshes")?;
        if frame.len() > 4096
            || frame
                .iter()
                .any(|(id, m)| *id >= a.meshes.len() || !m.iter().all(|x| x.is_finite()))
        {
            return Err("invalid actor placements");
        }
        let matrices: Vec<_> = frame.iter().map(|(_, m)| *m).collect();
        if !matrices.is_empty() {
            // Instance zero is reserved for terrain in city.wgsl.
            queue.write_buffer(&a.transforms, 64, bytemuck::cast_slice(&matrices));
        }
        a.draws.clear();
        a.draws.extend(frame.iter().map(|(id, _)| *id));
        self.revision
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    pub(super) fn draw_actors(&self, pass: &mut RenderPass<'_>) {
        let Some(a) = &self.actors else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(1, a.transforms.slice(..));
        for (n, id) in a.draws.iter().enumerate() {
            let (v, i, count) = &a.meshes[*id];
            let first = n as u32 + 1;
            pass.set_vertex_buffer(0, v.slice(..));
            pass.set_index_buffer(i.slice(..), IndexFormat::Uint32);
            pass.draw_indexed(0..*count, 0, first..first + 1);
        }
    }
}

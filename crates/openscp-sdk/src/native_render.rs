//! GPU-resident geometry pass for restored cities. The host owns the device,
//! queue, render targets, presentation and profiling. No game hooks.
use crate::restoration::Overview;
use std::ops::Range;
pub use wgpu;
use wgpu::{util::DeviceExt, *};

struct Draw {
    indices: Range<u32>,
    vertex: i32,
    instances: Range<u32>,
}

/// One draw per distinct mesh batch plus the terrain. Reuse across frames.
pub struct CityPass {
    pipeline: RenderPipeline,
    camera: Buffer,
    group: BindGroup,
    vertices: Buffer,
    indices: Buffer,
    transforms: Buffer,
    draws: Vec<Draw>,
}

fn check_mesh(vertices: &[[f32; 3]], indices: &[u32]) -> Result<(), &'static str> {
    if indices.is_empty()
        || !indices.len().is_multiple_of(3)
        || indices.iter().any(|&i| i as usize >= vertices.len())
        || !vertices.iter().flatten().all(|v| v.is_finite())
    {
        return Err("invalid city triangle mesh");
    }
    Ok(())
}

impl CityPass {
    /// Single-sampled target with Depth32Float depth (clear to 1).
    pub fn upload(
        device: &Device,
        format: TextureFormat,
        scene: &Overview,
    ) -> Result<Self, &'static str> {
        check_mesh(&scene.terrain, &scene.indices)?;
        let mut vertices = scene.terrain.clone();
        let mut indices = scene.indices.clone();
        let mut transforms = vec![[
            1f32, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ]];
        let mut draws = vec![Draw {
            indices: 0..u32::try_from(indices.len()).map_err(|_| "terrain too large")?,
            vertex: 0,
            instances: 0..1,
        }];
        for batch in &scene.batches {
            if batch.instances.is_empty() {
                continue;
            }
            check_mesh(&batch.vertices, &batch.indices)?;
            let vertex = i32::try_from(vertices.len()).map_err(|_| "vertex limit")?;
            let first = indices.len() as u32;
            let start = transforms.len() as u32;
            vertices.extend_from_slice(&batch.vertices);
            indices.extend_from_slice(&batch.indices);
            for item in &batch.instances {
                if !item.matrix.iter().all(|v| v.is_finite()) {
                    return Err("invalid city transform");
                }
                transforms.push(item.matrix);
            }
            draws.push(Draw {
                indices: first..u32::try_from(indices.len()).map_err(|_| "index limit")?,
                vertex,
                instances: start..u32::try_from(transforms.len()).map_err(|_| "instance limit")?,
            });
        }
        let buffer = |contents: &[u8], usage| {
            if contents.len() as u64 > device.limits().max_buffer_size {
                return Err("city exceeds GPU buffer limit");
            }
            Ok(device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("OpenSCP city"),
                contents,
                usage,
            }))
        };
        let vertices = buffer(bytemuck::cast_slice(&vertices), BufferUsages::VERTEX)?;
        let indices = buffer(bytemuck::cast_slice(&indices), BufferUsages::INDEX)?;
        let transforms = buffer(bytemuck::cast_slice(&transforms), BufferUsages::VERTEX)?;
        let camera = buffer(&[0; 64], BufferUsages::UNIFORM | BufferUsages::COPY_DST)?;
        let shader = device.create_shader_module(include_wgsl!("city.wgsl"));
        let pipeline=device.create_render_pipeline(&RenderPipelineDescriptor{
 label:Some("OpenSCP geometry"),layout:None,
 vertex:VertexState{module:&shader,entry_point:Some("vs"),compilation_options:Default::default(),
 buffers:&[
 VertexBufferLayout{array_stride:12,step_mode:VertexStepMode::Vertex,attributes:&vertex_attr_array![0=>Float32x3]},
 VertexBufferLayout{array_stride:64,step_mode:VertexStepMode::Instance,attributes:&vertex_attr_array![1=>Float32x4,2=>Float32x4,3=>Float32x4,4=>Float32x4]}
 ]},
 fragment:Some(FragmentState{module:&shader,entry_point:Some("fs"),compilation_options:Default::default(),targets:&[Some(format.into())]}),
 primitive:Default::default(),multisample:Default::default(),
 depth_stencil:Some(DepthStencilState{format:TextureFormat::Depth32Float,depth_write_enabled:Some(true),depth_compare:Some(CompareFunction::Less),stencil:Default::default(),bias:Default::default()}),
 multiview_mask:None,cache:None
 });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            }],
        });
        Ok(Self {
            pipeline,
            camera,
            group,
            vertices,
            indices,
            transforms,
            draws,
        })
    }
    /// Column-major world-to-clip transform. Write before submitting the frame.
    pub fn set_camera(&self, queue: &Queue, matrix: &[f32; 16]) {
        queue.write_buffer(&self.camera, 0, bytemuck::bytes_of(matrix));
    }
    pub fn draw_count(&self) -> usize {
        self.draws.len()
    }
    pub fn draw(&self, pass: &mut RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_vertex_buffer(1, self.transforms.slice(..));
        pass.set_index_buffer(self.indices.slice(..), IndexFormat::Uint32);
        for d in &self.draws {
            pass.draw_indexed(d.indices.clone(), d.vertex, d.instances.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_bad_geometry_before_upload() {
        let v = [[0.; 3]; 3];
        assert!(check_mesh(&v, &[0, 1, 2]).is_ok());
        assert!(check_mesh(&v, &[0, 1, 3]).is_err());
        assert!(check_mesh(&v, &[0, 1]).is_err());
        assert!(check_mesh(&[[f32::NAN; 3]; 3], &[0, 1, 2]).is_err());
    }
}

pub mod presentation;

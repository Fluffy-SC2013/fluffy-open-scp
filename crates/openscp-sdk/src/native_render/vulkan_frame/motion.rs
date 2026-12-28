//! Optional unjittered velocity for opaque rigid instances. No CPU depth readback.
use super::*;
use std::collections::HashMap;

type Mat = [f32; 16];
type Placement = (usize, Mat);
/// Texture views and unjittered projection matrices for one accepted frame.
/// Consume on the scene's queue before writing the next frame. On a reset,
/// previous_camera is None and the motion field is zero.
pub struct TemporalInputs<'a> {
    /// Raster displacement in pixels. Motion and camera matrices exclude this offset.
    pub raster_shift: [f32; 2],
    pub sequence: u64,
    pub current_camera: Mat,
    pub previous_camera: Option<Mat>,
    /// SDR sRGB color after the lens pass, before FXAA and UI.
    pub hudless: &'a TextureView,
    /// D32F reverse Z (near 1 m, far 50 km).
    pub depth: &'a TextureView,
    /// RG16F, previous minus current position in internal pixel units.
    pub motion: &'a TextureView,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Mesh {
    Resident(usize),
    Actor(usize),
}
struct Update {
    actors: Option<HashMap<u64, Placement>>,
    moving: Vec<(Mesh, [Mat; 2])>,
}
pub(super) struct Motion {
    camera: CameraMotion,
    pipeline: RenderPipeline,
    group: BindGroup,
    uniforms: Buffer,
    transforms: Buffer,
    output: TextureView,
    actors: HashMap<u64, Placement>,
    sequence: u64,
    previous_camera: Option<Mat>,
}

impl Update {
    fn prepare(
        city: &CityPass,
        frame: &VulkanFrame<'_>,
        ids: &[u64],
        history: Option<&Motion>,
    ) -> Result<Self, &'static str> {
        let mut moving = Vec::new();
        if ids.len() != frame.actors.map_or(0, |a| a.len()) || ids.len() > 4096 {
            return Err("expected one stable key per actor placement");
        }
        if frame.packet.edits.len() > stream::MAX_EDITS {
            return Err("too many edits");
        }
        let actors = if let Some(placements) = frame.actors {
            let mut next = HashMap::with_capacity(ids.len());
            for (&key, &(mesh, current)) in ids.iter().zip(placements) {
                if next.insert(key, (mesh, current)).is_some() {
                    return Err("duplicate actor key");
                }
                if let Some(previous) = history {
                    let old = previous
                        .actors
                        .get(&key)
                        .filter(|(m, _)| *m == mesh)
                        .map_or([0.; 16], |v| v.1);
                    if current != old {
                        moving.push((Mesh::Actor(mesh), [current, old]));
                    }
                }
            }
            Some(next)
        } else {
            None
        };
        if history.is_some() {
            for &(key, _, current) in &frame.packet.edits {
                if let Some((mesh, old)) = city.resident.motion_source(key)
                    && current != old
                {
                    moving.push((Mesh::Resident(mesh), [current, old]));
                }
            }
        }
        // Motion uses a read-only depth test, so group sparse edits by mesh.
        moving.sort_unstable_by_key(|v| v.0);
        Ok(Self { actors, moving })
    }
}

impl VulkanScene {
    /// Render and produce same-resolution RG16F motion, previous minus current
    /// pixel coordinates (right/down positive). Supply lifetime-unique keys in
    /// placement order, or an empty slice if retaining the prior actor set.
    /// Set cut on discontinuous camera changes. Gaps reset history automatically.
    pub fn encode_with_motion(
        &mut self,
        enc: &mut CommandEncoder,
        dest: &TextureView,
        frame: VulkanFrame<'_>,
        actor_keys: &[u64],
        cut: bool,
    ) -> Result<FrameWork, &'static str> {
        self.temporal_frame(enc, dest, frame, actor_keys, cut, false)
    }

    /// Accumulate jittered HDR samples before lens blur. Assumes the same
    /// actor identity and camera-cut contract as encode_with_motion.
    pub fn encode_taa(
        &mut self,
        enc: &mut CommandEncoder,
        dest: &TextureView,
        frame: VulkanFrame<'_>,
        actor_keys: &[u64],
        cut: bool,
    ) -> Result<FrameWork, &'static str> {
        self.temporal_frame(enc, dest, frame, actor_keys, cut, true)
    }
    fn temporal_frame(
        &mut self,
        enc: &mut CommandEncoder,
        dest: &TextureView,
        frame: VulkanFrame<'_>,
        actor_keys: &[u64],
        cut: bool,
        taa: bool,
    ) -> Result<FrameWork, &'static str> {
        let sequence = frame.packet.sequence;
        let overview = frame.overview;
        let cut = cut || taa != self.taa.is_some() || self.last.is_some_and(|v| v.2 != overview);
        let prior = self
            .motion
            .as_ref()
            .filter(|m| !cut && m.sequence.checked_add(1) == Some(sequence));
        let previous = prior.and(self.camera);
        let shift = taa.then(|| {
            if previous.is_none() {
                [0.; 2]
            } else {
                self.taa.as_ref().unwrap().next_shift()
            }
        });
        let update = Update::prepare(&self.city, &frame, actor_keys, prior)?;
        let ui = frame.ui;
        // Invalid frames must leave the accepted transforms and history intact.
        let work = self.encode_inner(enc, dest, frame, shift)?;
        let motion = self
            .motion
            .get_or_insert_with(|| Motion::new(&self.composite.device, &self.depth));
        motion.sequence = sequence;
        motion.previous_camera = previous;
        motion.camera.shift_uv = self.sun.shift_uv;
        if let Some(actors) = update.actors {
            motion.actors = actors;
        }
        motion.encode(
            enc,
            self.camera.as_ref().unwrap(),
            previous.as_ref(),
            &self.depth,
            &self.city,
            &self.queue,
            &update.moving,
        );
        if let Some((q, start)) = &self.timing {
            enc.write_timestamp(q, start + 20);
        }
        if taa {
            let lens = self.sun.lens.as_ref().unwrap();
            let history = self.taa.get_or_insert_with(|| {
                taa::History::new(
                    &self.composite.device,
                    &self.color,
                    lens,
                    &motion.output,
                    &self.depth,
                )
            });
            history.resolve(
                &self.queue,
                enc,
                lens,
                &self.composite.color,
                overview,
                self.camera.unwrap(),
                previous,
                self.sun.shift_uv,
                self.timing.as_ref(),
            );
            self.stamp(enc, 22);
        } else {
            self.taa = None;
        }
        self.composite.encode(enc, dest, ui);
        Ok(work)
    }
    /// Valid after encode_with_motion or encode_taa. An ordinary encode or replacing the
    /// actor library releases this optional target and its history.
    pub fn motion_vectors(&self) -> Option<&TextureView> {
        self.motion.as_ref().map(|m| &m.output)
    }
    /// Same accepted frame as temporal_inputs(). Linear, exposed RGBA16F
    /// before temporal history, aperture, display mapping and UI. Alpha is
    /// log2(view distance), or 1 for the orthographic-style map overview.
    /// Consume on the scene's queue before the next encode.
    pub fn reconstruction_color(&self) -> Option<&TextureView> {
        self.motion.as_ref()?;
        if self.taa.is_some() {
            Some(&self.color)
        } else {
            Some(&self.sun.lens.as_ref()?.scene)
        }
    }
    pub fn temporal_inputs(&self) -> Option<TemporalInputs<'_>> {
        let m = self.motion.as_ref()?;
        Some(TemporalInputs {
            raster_shift: [
                self.sun.shift_uv[0] * self.depth.texture().width() as f32,
                self.sun.shift_uv[1] * self.depth.texture().height() as f32,
            ],
            sequence: m.sequence,
            current_camera: self.camera?,
            previous_camera: m.previous_camera,
            hudless: self.hudless(),
            depth: self.depth(),
            motion: &m.output,
        })
    }
}

impl Motion {
    fn new(device: &Device, depth: &TextureView) -> Self {
        let output = device
            .create_texture(&TextureDescriptor {
                label: Some("Vulkan rigid motion"),
                size: depth.texture().size(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rg16Float,
                usage: TextureUsages::RENDER_ATTACHMENT
                    | TextureUsages::TEXTURE_BINDING
                    | TextureUsages::COPY_SRC,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let shader = device.create_shader_module(include_wgsl!("motion.wgsl"));
        let columns = vertex_attr_array![
            1=>Float32x4,2=>Float32x4,3=>Float32x4,4=>Float32x4,
            5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4
        ];
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("visible rigid motion"),
            layout: None,
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[
                    VertexBufferLayout {
                        array_stride: 12,
                        step_mode: VertexStepMode::Vertex,
                        attributes: &vertex_attr_array![0=>Float32x3],
                    },
                    VertexBufferLayout {
                        array_stride: 128,
                        step_mode: VertexStepMode::Instance,
                        attributes: &columns,
                    },
                ],
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(TextureFormat::Rg16Float.into())],
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::Equal),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let buffer = |size, usage| {
            device.create_buffer(&BufferDescriptor {
                label: Some("motion data"),
                size,
                usage: BufferUsages::COPY_DST | usage,
                mapped_at_creation: false,
            })
        };
        let uniforms = buffer(144, BufferUsages::UNIFORM);
        let transforms = buffer(
            (stream::MAX_EDITS as u64 + 4096) * 128,
            BufferUsages::VERTEX,
        );
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        Self {
            camera: CameraMotion::new(device, depth),
            pipeline,
            group,
            uniforms,
            transforms,
            output,
            actors: HashMap::new(),
            sequence: 0,
            previous_camera: None,
        }
    }
    fn encode(
        &self,
        enc: &mut CommandEncoder,
        current: &Mat,
        previous: Option<&Mat>,
        depth: &TextureView,
        city: &CityPass,
        queue: &Queue,
        moving: &[(Mesh, [Mat; 2])],
    ) {
        let camera_moves = previous.is_some_and(|p| p != current);
        if camera_moves {
            self.camera
                .encode(queue, enc, &self.output, current, previous, [50000., 1.]);
            if moving.is_empty() {
                return;
            }
        }
        // No camera change: clear directly, including on a stationary frame
        // after movement. Never reuse last frame's nonzero motion vectors.
        let mut attachment = clear(&self.output, Color::TRANSPARENT);
        if camera_moves {
            attachment.ops.load = LoadOp::Load;
        }
        let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
            label: Some("visible object velocities"),
            color_attachments: &[Some(attachment)],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: None,
                stencil_ops: None,
            }),
            ..Default::default()
        });
        if moving.is_empty() {
            return;
        }
        let dims = depth.texture().size();
        let mut data = [0f32; 36];
        data[..16].copy_from_slice(&taa::raster(*current, self.camera.shift_uv));
        data[16..32].copy_from_slice(previous.unwrap());
        data[32] = dims.width as f32;
        data[33] = dims.height as f32;
        data[34] = data[32] * self.camera.shift_uv[0];
        data[35] = data[33] * self.camera.shift_uv[1];
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&data));
        let matrices: Vec<_> = moving.iter().map(|v| v.1).collect();
        queue.write_buffer(&self.transforms, 0, bytemuck::cast_slice(&matrices));
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(1, self.transforms.slice(..));
        let mut start = 0;
        for batch in moving.chunk_by(|a, b| a.0 == b.0) {
            let (v, i, count) = match batch[0].0 {
                Mesh::Actor(slot) => city.actors.as_ref().unwrap().motion_mesh(slot),
                Mesh::Resident(slot) => city.resident.motion_mesh(slot),
            };
            let end = start + batch.len() as u32;
            pass.set_vertex_buffer(0, v.slice(..));
            pass.set_index_buffer(i.slice(..), IndexFormat::Uint32);
            pass.draw_indexed(0..count, 0, start..end);
            start = end;
        }
    }
}

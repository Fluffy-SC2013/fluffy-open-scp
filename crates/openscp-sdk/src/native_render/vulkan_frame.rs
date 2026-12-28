//! Vulkan host frame boundary. The caller owns the swapchain and supplies
//! complete frames. There is no game process, file I/O or readback here.
mod hdr10;
mod motion;
mod taa;
use super::{
    presentation::{FullscreenPass, Fxaa, fullscreen_entry},
    stream::{Packet, Receiver},
    *,
};
pub use motion::TemporalInputs;

/// One ordered simulation update, optional replacement visual placements
/// and an optional same-device, output-resolution straight-alpha sRGB HUD.
pub struct VulkanFrame<'a> {
    pub packet: &'a Packet,
    /// None keeps the previous placements. An empty slice clears them.
    pub actors: Option<&'a [(usize, [f32; 16])]>,
    pub ui: Option<&'a Texture>,
    pub visual_seconds: f32,
    pub overview: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct FrameWork {
    pub scene_redrawn: bool,
    /// Camera and transform uploads, excluding shader constants.
    pub transform_bytes: u64,
    pub actor_draws_per_pass: usize,
}

struct Composite {
    device: Device,
    format: TextureFormat,
    base: Fxaa,
    overlay: Option<(Texture, FullscreenPass)>,
    color: TextureView,
}

fn srgb(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::Rgba8UnormSrgb | TextureFormat::Bgra8UnormSrgb
    )
}
fn single(t: &Texture) -> bool {
    t.dimension() == TextureDimension::D2
        && t.depth_or_array_layers() == 1
        && t.sample_count() == 1
        && t.mip_level_count() == 1
}
impl Composite {
    fn validate(&self, dest: &TextureView, ui: Option<&Texture>) -> Result<(), &'static str> {
        let t = dest.texture();
        if !single(t)
            || t.format() != self.format
            || !t.usage().contains(TextureUsages::RENDER_ATTACHMENT)
            || t == self.color.texture()
        {
            return Err("invalid Vulkan presentation target");
        }
        if let Some(u) = ui
            && (!single(u)
                || !srgb(u.format())
                || u.size() != t.size()
                || u == t
                || u == self.color.texture()
                || !u.usage().contains(TextureUsages::TEXTURE_BINDING))
        {
            return Err("invalid UI plane");
        }
        Ok(())
    }
    fn encode(&mut self, enc: &mut CommandEncoder, dest: &TextureView, ui: Option<&Texture>) {
        let Some(ui) = ui else {
            self.base.encode(enc, dest);
            return;
        };
        if self.overlay.as_ref().is_none_or(|(old, _)| old != ui) {
            let device = &self.device;
            let pipeline = if let Some((_, pass)) = &self.overlay {
                pass.pipeline.clone()
            } else {
                let module = device.create_shader_module(ShaderModuleDescriptor {
                    label: Some("FXAA with full resolution UI"),
                    source: ShaderSource::Wgsl(
                        concat!(include_str!("fxaa.wgsl"), include_str!("ui.wgsl")).into(),
                    ),
                });
                fullscreen_entry(
                    device,
                    &module,
                    self.format,
                    "Vulkan UI resolve",
                    "composite",
                )
            };
            let sampler = device.create_sampler(&SamplerDescriptor {
                min_filter: FilterMode::Linear,
                mag_filter: FilterMode::Linear,
                ..Default::default()
            });
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some("scene and UI"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(&self.color),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(&sampler),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::TextureView(
                            &ui.create_view(&Default::default()),
                        ),
                    },
                ],
            });
            self.overlay = Some((ui.clone(), FullscreenPass { pipeline, group }));
        }
        self.overlay.as_ref().unwrap().1.encode(enc, dest);
    }
}

/// One resident scene per generation. Prepare CityPass with TiltShift,
/// reversed Z and lit daylight using the supplied light_target and glass mask.
/// Rebuild on resource, internal resolution or output format changes.
pub struct VulkanScene {
    timing: Option<(QuerySet, u32)>,
    hdr10: Option<hdr10::Resolve>,
    taa: Option<taa::History>,
    motion: Option<motion::Motion>,
    city: CityPass,
    queue: Queue,
    receiver: Receiver,
    camera: Option<[f32; 16]>,
    last: Option<(u64, f32, bool)>,
    light: TextureView,
    color: TextureView,
    depth: TextureView,
    glass: VulkanGlass,
    sun: Sunlight,
    composite: Composite,
}
fn clear(view: &TextureView, value: Color) -> RenderPassColorAttachment<'_> {
    RenderPassColorAttachment {
        view,
        resolve_target: None,
        depth_slice: None,
        ops: Operations {
            load: LoadOp::Clear(value),
            store: StoreOp::Store,
        },
    }
}
// Depth reconstruction and lens distances must use the same projection
// as the host. A forward-Z camera otherwise silently inverts occlusion.
fn check_camera(m: &[f32; 16]) -> Result<(), &'static str> {
    glass::params(m, 1., 50000., true, [0., 0., 1.])?;
    let d = 1. / (1. - 50000.);
    if [2, 6, 10, 14].into_iter().any(|i| {
        let expected = d * (m[i + 1] - if i == 14 { 50000. } else { 0. });
        (m[i] - expected).abs() > 1e-6 * expected.abs().max(1.)
    }) {
        return Err("expected reversed 1 m to 50 km perspective");
    }
    Ok(())
}

impl VulkanScene {
    /// The anchor centers the initial static shadow cascades. Allow scene
    /// construction from in-memory host geometry without requiring a save.
    pub fn new(
        device: &Device,
        queue: &Queue,
        city: CityPass,
        light: TextureView,
        scene: Option<(&Overview, &SavedBuildings)>,
        anchor: &[f32; 16],
        environment: u32,
        base_tick: u64,
        format: TextureFormat,
    ) -> Result<Self, &'static str> {
        let t = light.texture();
        if !city.reversed
            || !city.miniature
            || !srgb(format)
            || !single(t)
            || t.format() != TextureFormat::Rgba16Float
            || !t
                .usage()
                .contains(TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT)
        {
            return Err("expected reversed tilt-shift, RGBA16F lighting and sRGB presentation");
        }
        check_camera(anchor)?;
        if city.actor_draws() != 0 {
            return Err("place dynamic meshes after static shadow setup");
        }
        let size = [t.width(), t.height()];
        let target = |f| sunlight::target(device, size[0], size[1], f);
        let color = target(TextureFormat::Rgba16Float);
        let depth = target(TextureFormat::Depth32Float);
        let glass = VulkanGlass::new(device, color.texture(), depth.texture())?;
        let sun = Sunlight::bake_scene_with_look(
            device,
            queue,
            &city,
            glass.output(),
            &depth,
            anchor,
            Some(&light),
            scene.map(|(view, saved)| (view, saved, size)),
            DaylightLook::TiltShift,
        );
        let out = target(TextureFormat::Rgba8UnormSrgb);
        let composite = Composite {
            device: device.clone(),
            format,
            base: Fxaa::new(device, &out, format),
            overlay: None,
            color: out,
        };
        Ok(Self {
            timing: None,
            hdr10: None,
            taa: None,
            motion: None,
            city,
            queue: queue.clone(),
            receiver: Receiver::new(environment, base_tick),
            camera: None,
            last: None,
            light,
            color,
            depth,
            glass,
            sun,
            composite,
        })
    }
    pub fn set_actor_meshes(
        &mut self,
        meshes: &[(Vec<[f32; 3]>, Vec<u32>)],
    ) -> Result<(), &'static str> {
        self.city.set_actor_meshes(&self.composite.device, meshes)?;
        self.motion = None;
        self.taa = None;
        self.last = None;
        Ok(())
    }
    /// Scene after exposure and lens resolve, before FXAA and UI.
    pub fn hudless(&self) -> &TextureView {
        &self.composite.color
    }
    pub fn depth(&self) -> &TextureView {
        &self.depth
    }

    /// Intervals measured by encode_taa_timed, in submission order.
    pub const GPU_STAGES: [&'static str; 23] = [
        "normal_terrain",
        "normal_buildings",
        "normal_water",
        "normal_lots",
        "normal_roads",
        "normal_props",
        "normal_decals_actors",
        "ao_volumes",
        "gather",
        "lit_terrain",
        "lit_buildings",
        "lit_water",
        "lit_lots",
        "lit_roads",
        "lit_props",
        "lit_decals_actors",
        "glass",
        "particles",
        "sun",
        "motion",
        "taa",
        "lens",
        "composite",
    ];
    /// Supply a timestamp set with GPU_STAGES.len()+1 free entries at start.
    /// The caller writes the two outer timestamps around this call. No readback
    /// or synchronization is added to scene rendering.
    pub fn encode_taa_timed(
        &mut self,
        enc: &mut CommandEncoder,
        dest: &TextureView,
        frame: VulkanFrame<'_>,
        actor_keys: &[u64],
        cut: bool,
        queries: &QuerySet,
        start: u32,
    ) -> Result<FrameWork, &'static str> {
        if !self.composite.device.features().contains(
            Features::TIMESTAMP_QUERY_INSIDE_PASSES | Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
        ) || start.checked_add(Self::GPU_STAGES.len() as u32).is_none()
        {
            return Err("invalid GPU stage queries");
        }
        self.timing = Some((queries.clone(), start));
        let result = self.encode_taa(enc, dest, frame, actor_keys, cut);
        self.timing = None;
        result
    }
    fn stamp(&self, enc: &mut CommandEncoder, i: u32) {
        if let Some((q, start)) = &self.timing {
            enc.write_timestamp(q, start + i);
        }
    }
    fn draw(&self, enc: &mut CommandEncoder, lit: bool) {
        let target = if lit {
            &self.color
        } else {
            self.glass.output()
        };
        let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
            label: Some(if lit {
                "Vulkan lit scene"
            } else {
                "Vulkan scene normals"
            }),
            color_attachments: &[Some(clear(target, Color::BLACK))],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(0.),
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        self.city.draw_stages(
            &mut pass,
            self.timing
                .as_ref()
                .map(|(q, start)| (q, start + if lit { 9 } else { 0 })),
        );
    }
    /// Supply a full default destination view on this device. Matrices use
    /// PerspectiveCamera::reversed_matrix with 1 m / 50 km clipping.
    /// Submit this encoder on the original queue before encoding the next frame.
    pub fn encode(
        &mut self,
        enc: &mut CommandEncoder,
        dest: &TextureView,
        frame: VulkanFrame<'_>,
    ) -> Result<FrameWork, &'static str> {
        let ui = frame.ui;
        let work = self.encode_inner(enc, dest, frame, None)?;
        self.composite.encode(enc, dest, ui);
        self.motion = None;
        self.taa = None;
        Ok(work)
    }

    fn encode_inner(
        &mut self,
        enc: &mut CommandEncoder,
        dest: &TextureView,
        frame: VulkanFrame<'_>,
        sample: Option<[f32; 2]>,
    ) -> Result<FrameWork, &'static str> {
        self.composite.validate(dest, frame.ui)?;
        let m = frame
            .packet
            .camera
            .or(self.camera)
            .ok_or("initial camera required")?;
        check_camera(&m)?;
        if !frame.visual_seconds.is_finite() {
            return Err("invalid visual time");
        }
        if let Some(a) = frame.actors {
            self.city.validate_actors(a)?;
            if a.iter()
                .any(|(_, m)| [m[3], m[7], m[11], m[15]] != [0., 0., 0., 1.])
            {
                return Err("invalid actor matrix");
            }
        }
        let queue = &self.queue;
        let (mut bytes, changed) =
            self.receiver
                .apply_scene(&mut self.city, queue, frame.packet)?;
        self.camera = Some(m);
        let shift = sample.unwrap_or_default();
        let size = self.depth.texture().size();
        let uv = [shift[0] / size.width as f32, shift[1] / size.height as f32];
        if sample.is_some() {
            self.city
                .set_raster_camera(queue, &taa::raster(m, uv), &taa::culling(m, size));
            bytes += 64;
        } else if changed.is_some() || self.taa.is_some() || self.sun.shift_uv != [0.; 2] {
            self.city.set_camera(queue, &m);
            bytes += 64;
        }
        self.sun.shift_uv = uv;
        self.glass.shift_uv = uv;
        if let Some(a) = frame.actors {
            bytes += self.city.update_actors(queue, a);
        }
        let key = (
            self.city
                .revision
                .load(std::sync::atomic::Ordering::Relaxed),
            frame.visual_seconds,
            frame.overview,
        );
        let redraw = sample.is_some() || self.last != Some(key);
        if redraw {
            self.sun.set_map_overview(frame.overview);
            self.city.set_effect_time(queue, frame.visual_seconds);
            drop(enc.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(clear(
                    &self.light,
                    Color {
                        a: -1.,
                        ..Color::TRANSPARENT
                    },
                ))],
                ..Default::default()
            }));
            self.draw(enc, false);
            self.sun.gather_stages(
                queue,
                enc,
                &self.light,
                &m,
                1.,
                50000.,
                self.timing.as_ref().map(|(q, start)| (q, start + 8)),
            );
            self.stamp(enc, 9);
            self.draw(enc, true);
            self.glass.encode_city_stages(
                queue,
                enc,
                &self.city,
                &self.depth,
                &m,
                1.,
                50000.,
                self.timing.as_ref().map(|(q, start)| (q, start + 17)),
            )?;
            self.stamp(enc, 18);
            if sample.is_some() {
                // Gather already uploaded this camera. The glass resolve
                // consumed the lit surface, so reuse that target for HDR.
                self.sun.pass.encode(enc, &self.color);
            } else {
                self.sun
                    .encode(queue, enc, &self.composite.color, &m, 1., 50000.);
            }
            self.stamp(enc, 19);
            self.last = Some(key);
        }
        Ok(FrameWork {
            scene_redrawn: redraw,
            transform_bytes: bytes,
            actor_draws_per_pass: self.city.actor_draws(),
        })
    }
}

#[cfg(test)]
mod tests;

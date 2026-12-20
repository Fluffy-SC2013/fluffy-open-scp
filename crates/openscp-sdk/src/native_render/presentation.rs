//! One presenter per window. Call from the rendering thread. Do not hold
//! acquired images across events or submit concurrently during configure.
use super::CityPass;
use crate::display::Snapshot;
use std::time::{Duration, Instant};
use wgpu::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    Suspended,
    Occluded,
    Timeout,
    Outdated,
}
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// CPU wall times, not GPU durations or display timestamps.
    pub acquire: Duration,
    pub encode_submit: Duration,
    pub present: Duration,
    pub reconfigured: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Unsupported,
    RecreateSurface,
    Validation,
}

#[derive(Default)]
struct Route {
    configured: Option<([u32; 2], Snapshot)>,
}
#[derive(Debug, PartialEq)]
enum Action {
    Suspend,
    Configure,
    Draw,
}
impl Route {
    fn action(&mut self, size: [u32; 2], snapshot: &Snapshot) -> Action {
        if size.contains(&0) || snapshot.minimized {
            self.configured = None;
            return Action::Suspend;
        }
        if let Some((old_size, old)) = &self.configured {
            if *old_size == size
                && old.outputs() == snapshot.outputs()
                && old.window_output() == snapshot.window_output()
            {
                return Action::Draw;
            }
        }
        Action::Configure
    }
}

/// Filter a single-sample sRGB city color target before compositing UI.
/// Recreate the binding when the input view changes.
pub struct Fxaa(FullscreenPass);
pub(super) struct FullscreenPass {
    pub(super) pipeline: RenderPipeline,
    pub(super) group: BindGroup,
}
impl Fxaa {
    pub fn new(device: &Device, input: &TextureView, format: TextureFormat) -> Self {
        let module = device.create_shader_module(include_wgsl!("fxaa.wgsl"));
        let pipeline = fullscreen(device, &module, format, "OpenSCP FXAA");
        let sampler = device.create_sampler(&SamplerDescriptor {
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(input),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&sampler),
                },
            ],
        });
        Self(FullscreenPass { pipeline, group })
    }
    /// Output must be distinct from the input. Filtering uses source texel units.
    pub fn encode(&self, encoder: &mut CommandEncoder, output: &TextureView) {
        self.0.encode(encoder, output);
    }
}
impl FullscreenPass {
    pub(super) fn encode(&self, encoder: &mut CommandEncoder, output: &TextureView) {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            color_attachments: &[Some(RenderPassColorAttachment {
                view: output,
                resolve_target: None,
                depth_slice: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.draw(0..3, 0..1);
    }
}
struct FilteredScene {
    color: TextureView,
    filter: Fxaa,
    // Retain the camera handle to distinguish replacement cities with equal revisions.
    source: Option<(Buffer, u64)>,
}
/// FIFO uses the window system's cadence. No global FPS cap, extra sleep
/// or rate inferred from the first adapter. Resize and route changes rebuild
/// only the presentation targets, keeping the uploaded scene intact.
pub struct Presenter<'a> {
    surface: Surface<'a>,
    config: SurfaceConfiguration,
    route: Route,
    depth: Option<TextureView>,
    fxaa: bool,
    scene: Option<FilteredScene>,
    draws: u64,
}
impl<'a> Presenter<'a> {
    pub fn new(surface: Surface<'a>, adapter: &Adapter) -> Result<Self, Failure> {
        let mut config = surface
            .get_default_config(adapter, 1, 1)
            .ok_or(Failure::Unsupported)?;
        let caps = surface.get_capabilities(adapter);
        config.format = caps
            .formats
            .iter()
            .copied()
            .find(TextureFormat::is_srgb)
            .ok_or(Failure::Unsupported)?;
        config.present_mode = PresentMode::Fifo;
        config.desired_maximum_frame_latency = 2;
        Ok(Self {
            surface,
            config,
            route: Route::default(),
            depth: None,
            fxaa: false,
            scene: None,
            draws: 0,
        })
    }
    /// Enables cached scene color and a separate edge filter. Off by default.
    pub fn set_fxaa(&mut self, enabled: bool) {
        if self.fxaa != enabled {
            self.fxaa = enabled;
            self.scene = None;
            self.route.configured = None;
        }
    }
    /// Number of geometry submissions, excluding presentations of cached color.
    pub fn geometry_frames(&self) -> u64 {
        self.draws
    }
    pub fn format(&self) -> TextureFormat {
        self.config.format
    }
    /// Supply client dimensions in physical pixels, not desktop resolution.
    /// On RecreateSurface drop this presenter before creating a new surface.
    pub fn render(
        &mut self,
        device: &Device,
        queue: &Queue,
        city: &CityPass,
        size: [u32; 2],
        snapshot: &Snapshot,
    ) -> Result<Frame, Failure> {
        let action = self.route.action(size, snapshot);
        match action {
            Action::Suspend => return Ok(Frame::Skipped(Skip::Suspended)),
            Action::Configure => {
                if size
                    .iter()
                    .any(|&v| v > device.limits().max_texture_dimension_2d)
                {
                    return Err(Failure::Unsupported);
                }
                self.config.width = size[0];
                self.config.height = size[1];
                self.surface.configure(device, &self.config);
                self.depth = Some(
                    device
                        .create_texture(&TextureDescriptor {
                            label: Some("OpenSCP window depth"),
                            size: Extent3d {
                                width: size[0],
                                height: size[1],
                                depth_or_array_layers: 1,
                            },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: TextureDimension::D2,
                            format: TextureFormat::Depth32Float,
                            usage: TextureUsages::RENDER_ATTACHMENT,
                            view_formats: &[],
                        })
                        .create_view(&Default::default()),
                );
                self.scene = self.fxaa.then(|| {
                    let color = device
                        .create_texture(&TextureDescriptor {
                            label: Some("OpenSCP scene color"),
                            size: Extent3d {
                                width: size[0],
                                height: size[1],
                                depth_or_array_layers: 1,
                            },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: TextureDimension::D2,
                            format: self.config.format,
                            usage: TextureUsages::RENDER_ATTACHMENT
                                | TextureUsages::TEXTURE_BINDING,
                            view_formats: &[],
                        })
                        .create_view(&Default::default());
                    let filter = Fxaa::new(device, &color, self.config.format);
                    FilteredScene {
                        color,
                        filter,
                        source: None,
                    }
                });
                self.route.configured = Some((size, snapshot.clone()));
            }
            Action::Draw => {}
        }
        let start = Instant::now();
        use CurrentSurfaceTexture as Image;
        let image = match self.surface.get_current_texture() {
            Image::Success(img) => img,
            Image::Suboptimal(img) => {
                self.route.configured = None;
                img
            }
            Image::Outdated => {
                self.route.configured = None;
                return Ok(Frame::Skipped(Skip::Outdated));
            }
            Image::Occluded => return Ok(Frame::Skipped(Skip::Occluded)),
            Image::Timeout => return Ok(Frame::Skipped(Skip::Timeout)),
            Image::Lost => return Err(Failure::RecreateSurface),
            Image::Validation => return Err(Failure::Validation),
        };
        let acquired = Instant::now();
        let color = image.texture.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        let revision = city.revision.load(std::sync::atomic::Ordering::Relaxed);
        let redraw = self
            .scene
            .as_ref()
            .and_then(|s| s.source.as_ref())
            .is_none_or(|(camera, r)| *r != revision || *camera != city.camera);
        if redraw {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: self.scene.as_ref().map_or(&color, |s| &s.color),
                    resolve_target: None,
                    depth_slice: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: self.depth.as_ref().unwrap(),
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            city.draw(&mut pass);
        }
        if let Some(scene) = &mut self.scene {
            scene.filter.encode(&mut encoder, &color);
            if redraw {
                scene.source = Some((city.camera.clone(), revision));
            }
        }
        queue.submit([encoder.finish()]);
        self.draws += u64::from(redraw);
        let submitted = Instant::now();
        image.present();
        Ok(Frame::Presented(Timing {
            acquire: acquired - start,
            encode_submit: submitted - acquired,
            present: submitted.elapsed(),
            reconfigured: action == Action::Configure,
        }))
    }
}
#[derive(Debug)]
pub enum Frame {
    Skipped(Skip),
    Presented(Timing),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::Output;
    #[test]
    fn only_surface_changes_require_reconfiguration() {
        let monitor = |n, hz| Output {
            adapter: n,
            target: 0,
            source: format!("screen{n}"),
            refresh: Some([hz, 1]),
            desktop: None,
            signal: None,
        };
        let a = monitor(1, 165);
        let b = monitor(2, 60);
        let state = |paths, name: &str| Snapshot::new(paths, Some(name.into()), true, false);
        let mut current = state(vec![a.clone(), b.clone()], "screen1");
        let size = [1920, 1080];
        let mut route = Route::default();
        assert_eq!(route.action(size, &current), Action::Configure);
        route.configured = Some((size, current.clone()));
        current.foreground = false;
        assert_eq!(route.action(size, &current), Action::Draw);
        assert_eq!(route.action([1280, 720], &current), Action::Configure);
        for changed in [
            state(vec![a.clone(), b], "screen2"),
            state(vec![a.clone()], "screen1"),
            state(vec![a, monitor(2, 120)], "screen1"),
        ] {
            assert_eq!(route.action(size, &changed), Action::Configure);
        }
        current.minimized = true;
        assert_eq!(route.action(size, &current), Action::Suspend);
        current.minimized = false;
        assert_eq!(route.action(size, &current), Action::Configure);
        assert_eq!(route.action([0, 1080], &current), Action::Suspend);
    }
}

pub(super) fn fullscreen(
    device: &Device,
    module: &ShaderModule,
    format: TextureFormat,
    label: &str,
) -> RenderPipeline {
    fullscreen_entry(device, module, format, label, "fs")
}
pub(super) fn fullscreen_entry(
    device: &Device,
    module: &ShaderModule,
    format: TextureFormat,
    label: &str,
    entry: &str,
) -> RenderPipeline {
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(label),
        layout: None,
        vertex: VertexState {
            module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(FragmentState {
            module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
        }),
        primitive: Default::default(),
        multisample: Default::default(),
        depth_stencil: None,
        multiview_mask: None,
        cache: None,
    })
}
/// Perspective contact AO. Pass distances at depth zero and one to encode,
/// in far-to-near order for a reversed projection.
/// Run after the opaque scene, before FXAA. All views must have equal extents.
pub struct ContactAo {
    pass: FullscreenPass,
    projection: Buffer,
}
impl ContactAo {
    pub fn new(
        device: &Device,
        color: &TextureView,
        depth: &TextureView,
        format: TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(include_wgsl!("occlusion.wgsl"));
        let pipeline = fullscreen(device, &shader, format, "OpenSCP contact AO");
        let projection = device.create_buffer(&BufferDescriptor {
            label: Some("AO camera"),
            size: 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(color),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(depth),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: projection.as_entire_binding(),
                },
            ],
        });
        Self {
            pass: FullscreenPass { pipeline, group },
            projection,
        }
    }
    pub fn encode(
        &self,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        output: &TextureView,
        m: &[f32; 16],
        near: f32,
        far: f32,
    ) {
        let scale = m[1].hypot(m[5]).hypot(m[9]);
        queue.write_buffer(
            &self.projection,
            0,
            bytemuck::bytes_of(&[1. / near, 1. / far, scale, 6.0]),
        );
        self.pass.encode(encoder, output);
    }
}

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

/// FIFO uses the window system's cadence. No global FPS cap, extra sleep
/// or rate inferred from the first adapter. Resize and route changes rebuild
/// only the presentation targets, keeping the uploaded scene intact.
pub struct Presenter<'a> {
    surface: Surface<'a>,
    config: SurfaceConfiguration,
    route: Route,
    depth: Option<TextureView>,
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
        })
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
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color,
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
        queue.submit([encoder.finish()]);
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

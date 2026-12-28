//! Interactive inspection of a static snapshot. GPU resources survive window resizes.
use super::{scene, vulkan_8k as vk, window::Window};
use openscp_sdk::native_render::{
    CityPass, DaylightLook, PerspectiveCamera as Camera, Sunlight, light_target,
    presentation::Fxaa, wgpu::*,
};
use std::{
    ffi::OsString,
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Key = (u32, [f32; 3], [f32; 3], f32, f32);
const SIZE: [u32; 2] = [1920, 1080];

struct Flight {
    poses: [Camera; 3],
    bookmark: usize,
    map_controls: bool,
    camera: Camera,
    held: [bool; 256],
    drag: Option<[i32; 2]>,
    quit: bool,
}
impl Flight {
    fn new(a: Camera, b: Camera) -> Option<Self> {
        Some(Self::bookmarks([a, a.dolly_to(b, 0.58)?, b], false))
    }
    fn bookmarks(poses: [Camera; 3], map_controls: bool) -> Self {
        Self {
            bookmark: 1,
            map_controls,
            camera: poses[1],
            poses,
            held: [false; 256],
            drag: None,
            quit: false,
        }
    }
    fn select(&mut self, index: usize) {
        self.bookmark = index;
        self.camera = self.poses[index];
    }
    fn overview(&self) -> bool {
        self.map_controls && self.bookmark == 0
    }
    fn axes(&self) -> ([f32; 3], [f32; 3]) {
        let [x, y, z] = std::array::from_fn(|i| self.camera.target[i] - self.camera.eye[i]);
        let h = x.hypot(y);
        let len = h.hypot(z);
        ([x / len, y / len, z / len], [y / h, -x / h, 0.])
    }
    fn translate(&mut self, f: f32, r: f32, u: f32) {
        let (forward, right) = self.axes();
        for i in 0..3 {
            let shift = forward[i] * f + right[i] * r + if i == 2 { u } else { 0. };
            self.camera.eye[i] += shift;
            self.camera.target[i] += shift;
        }
    }
    fn speed(&self) -> f32 {
        let scale = if self.overview() { 16. } else { 1. };
        scale
            * if self.held[17] {
                4.
            } else if self.held[16] {
                250.
            } else {
                32.
            }
    }
    fn step(&mut self, dt: f32) {
        let axis =
            |a: u8, b: u8| (self.held[a as usize] as i32 - self.held[b as usize] as i32) as f32;
        let (f, r, u) = (axis(b'W', b'S'), axis(b'D', b'A'), axis(b'E', b'Q'));
        let d = dt.min(0.1) * self.speed() / f.hypot(r).hypot(u).max(1.);
        if self.overview() {
            let (_, right) = self.axes();
            let delta = [right[0] * r - right[1] * f, right[1] * r + right[0] * f, u];
            for (i, v) in delta.into_iter().enumerate() {
                self.camera.eye[i] += v * d;
                self.camera.target[i] += v * d;
            }
        } else {
            self.translate(f * d, r * d, u * d);
        }
    }
    fn release(&mut self) {
        self.held.fill(false);
        self.drag = None;
    }
    fn handle(&mut self, msg: u32, w: usize, l: isize) {
        let xy = [l as i16 as i32, (l >> 16) as i16 as i32];
        match msg {
            WM_KEYDOWN if w < 256 => {
                self.held[w] = true;
                match w {
                    27 => self.quit = true,
                    49..=51 => self.select(w - 49),
                    36 | 82 => self.select(1),
                    _ => {}
                }
            }
            WM_KEYUP if w < 256 => self.held[w] = false,
            WM_KILLFOCUS => self.release(),
            WM_RBUTTONDOWN => self.drag = Some(xy),
            WM_RBUTTONUP => self.drag = None,
            WM_MOUSEMOVE if w & 2 != 0 => {
                if let Some(prev) = self.drag.replace(xy) {
                    let ([x, y, z], _) = self.axes();
                    let yaw = y.atan2(x) - (xy[0] - prev[0]) as f32 * 0.004;
                    let pitch = (z.atan2(x.hypot(y)) - (xy[1] - prev[1]) as f32 * 0.004)
                        .clamp(-1.553, 1.553);
                    let (s, c) = pitch.sin_cos();
                    let dir = [yaw.cos() * c, yaw.sin() * c, s];
                    self.camera.target =
                        std::array::from_fn(|i| self.camera.eye[i] + dir[i] * 100.);
                }
            }
            WM_MOUSEMOVE => self.drag = None,
            WM_MOUSEWHEEL => {
                self.translate((w >> 16) as i16 as f32 / 120. * self.speed() * 0.2, 0., 0.)
            }
            _ => {}
        }
    }
}

pub fn run(args: &[OsString], extras: &[OsString]) -> Result<()> {
    let (look, args) = match args {
        [flag, rest @ ..] if flag == "--tilt-shift" => (DaylightLook::TiltShift, rest),
        [flag, rest @ ..] if flag == "--cinematic" => (DaylightLook::Cinematic, rest),
        _ => (DaylightLook::Original, args),
    };
    let [shot, api, egb, map, data] = args else {
        return Err(
            "city_present --inspect [--cinematic | --tilt-shift] DOLLY.json dx12|vulkan CITY.egb MAP.package SimCityData".into(),
        );
    };
    let keys: Vec<Key> = serde_json::from_reader(std::fs::File::open(shot)?)?;
    let pose = |k: &Key| Camera {
        eye: k.1,
        target: k.2,
        vertical_fov_degrees: k.3,
        roll_degrees: k.4,
    };
    let flight = Flight::new(
        pose(keys.first().ok_or("empty shot")?),
        pose(keys.last().unwrap()),
    )
    .ok_or("invalid camera")?;
    let backend = match api.to_str() {
        Some("dx12") => Backends::DX12,
        Some("vulkan") => Backends::VULKAN,
        _ => return Err("unknown API".into()),
    };
    present(
        egb,
        data,
        extras,
        look,
        Some((map, flight, backend)),
        Output::Interactive,
        false,
        false,
        None,
        false,
    )
}

enum Output<'a> {
    Interactive,
    Export(&'a Path, bool),
    CheckPresent,
}

pub fn vulkan(args: &[OsString], extras: &[OsString], stock: bool) -> Result<()> {
    let (glass, taa, args) = match args {
        [flag, rest @ ..] if flag == "--taa" => (true, true, rest),
        [flag, rest @ ..] if flag == "--glass" => (true, false, rest),
        _ => (false, false, args),
    };
    let (shadow_side, args) = match args {
        [flag, side, rest @ ..] if flag == "--shadow-size" => {
            let side = side
                .to_str()
                .ok_or("invalid shadow resolution")?
                .parse::<u32>()?;
            if !matches!(side, 2048 | 4096 | 8192) {
                return Err("expected 2048, 4096 or 8192 for --shadow-size".into());
            }
            (Some(side), rest)
        }
        _ => (None, args),
    };
    let (mode, args) = match args {
        [flag, dir, rest @ ..] if flag == "--export" || flag == "--export-hdr10" => (
            Output::Export(Path::new(dir), flag == "--export-hdr10"),
            rest,
        ),
        [flag, rest @ ..] if flag == "--check-present" => (Output::CheckPresent, rest),
        _ => (Output::Interactive, args),
    };
    let [save, data] = args else {
        return Err(
            "city_present (--vulkan-stock | --vulkan-8k) [--glass | --taa] [--shadow-size 2048|4096|8192] [--export DIR | --export-hdr10 DIR | --check-present] CITY.egb|CITY_DIR SimCityData"
                .into(),
        );
    };
    let hdr = matches!(mode, Output::Export(_, true));
    let egb = vk::snapshot(Path::new(save))?.into_os_string();
    eprintln!("snapshot={egb:?}");
    present(
        &egb,
        data,
        extras,
        DaylightLook::TiltShift,
        None,
        mode,
        glass || hdr,
        taa || hdr,
        shadow_side,
        stock,
    )
}

fn present(
    egb: &OsString,
    data: &OsString,
    extras: &[OsString],
    look: DaylightLook,
    scripted: Option<(&OsString, Flight, Backends)>,
    mode: Output<'_>,
    glass: bool,
    taa: bool,
    shadow_side: Option<u32>,
    stock: bool,
) -> Result<()> {
    let mut desc = InstanceDescriptor::new_without_display_handle();
    desc.backends = scripted.as_ref().map_or(Backends::VULKAN, |s| s.2);
    let mut day = scene::Daylight {
        refined: true,
        atlas: Default::default(),
        terrain: None,
        sea: 0.,
        saved: Default::default(),
        lots: Default::default(),
    };
    let (view, env, tick, layer) = scene::load_profile(
        egb,
        scripted.as_ref().map(|s| s.0),
        data,
        extras,
        true,
        Some(&mut day),
        stock,
    )?;
    let native = scripted.is_none();
    let mut flight = match scripted {
        Some((_, f, _)) => f,
        None => Flight::bookmarks(vk::bookmarks(&view, day.sea, stock)?, true),
    };
    let win = Window::new(None)?;
    let gpu = Instance::new(desc);
    let mut surface = win.surface(&gpu)?;
    let adapter = pollster::block_on(gpu.request_adapter(&RequestAdapterOptions {
        power_preference: PowerPreference::HighPerformance,
        compatible_surface: Some(&surface),
        ..Default::default()
    }))?;
    let info = adapter.get_info();
    if native && (info.backend != Backend::Vulkan || info.device_type == DeviceType::Cpu) {
        return Err("hardware Vulkan adapter required".into());
    }
    eprintln!(
        "adapter={} backend={:?} device={:?}",
        info.name, info.backend, info.device_type
    );
    let check = matches!(mode, Output::CheckPresent);
    let timestamps = Features::TIMESTAMP_QUERY | Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    let timed = check && taa && adapter.features().contains(timestamps);
    let stages = timed
        && adapter
            .features()
            .contains(Features::TIMESTAMP_QUERY_INSIDE_PASSES)
        && std::env::var_os("OPENSCP_GPU_STAGES").as_deref() == Some("1".as_ref());
    let timestamps = if stages {
        timestamps | Features::TIMESTAMP_QUERY_INSIDE_PASSES
    } else {
        timestamps
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
        required_features: if timed { timestamps } else { Features::empty() },
        ..Default::default()
    }))?;
    let per_view = if taa { 9 } else { 1 };
    let stride = if stages {
        openscp_sdk::native_render::VulkanScene::GPU_STAGES.len() as u32 + 1
    } else {
        2
    };
    let timestamps = timed.then(|| {
        device.create_query_set(&QuerySetDescriptor {
            label: Some("Vulkan bookmark timings"),
            ty: QueryType::Timestamp,
            count: 3 * stride * per_view as u32,
        })
    });
    let mut config = surface
        .get_default_config(&adapter, 1, 1)
        .ok_or("unsupported surface")?;
    config.format = surface
        .get_capabilities(&adapter)
        .formats
        .into_iter()
        .find(TextureFormat::is_srgb)
        .ok_or("sRGB unavailable")?;
    config.present_mode = PresentMode::Fifo;
    let format = TextureFormat::Rgba8UnormSrgb;
    let target = |format| {
        device
            .create_texture(&TextureDescriptor {
                label: None,
                size: Extent3d {
                    width: SIZE[0],
                    height: SIZE[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    day.saved.set_glass_mask(glass);
    let light = light_target(&device, SIZE[0], SIZE[1]);
    let mut city = CityPass::upload_daylight(&device, look, &view, true)?;
    if let Some(side) = shadow_side {
        city.set_shadow_resolution(&device, side)?;
        eprintln!(
            "shadow_cascades=3 side={side} d32_mib={}",
            12 * side * side / 1048576
        );
    }
    if let Some(layer) = &layer {
        city.set_roads(&device, &queue, &layer.0)?;
        city.set_embedded_colors(&device, &queue, &layer.1)?;
    }
    city.set_lit_daylight(
        &device,
        &queue,
        &day.atlas,
        day.sea,
        &day.saved,
        Some(&light),
    )?;
    if let Some(t) = &day.terrain {
        city.set_terrain_material(&device, &queue, t, day.sea)?;
    }
    city.set_lots(&device, &queue, &day.lots)?;
    let anchor = flight.poses[2]
        .reversed_matrix(16. / 9., 1., 50000.)
        .ok_or("invalid anchor")?;
    let dest_format = if matches!(mode, Output::Export(..)) {
        format
    } else {
        config.format
    };
    type Encode<'a> = Box<
        dyn FnMut(&mut CommandEncoder, &[f32; 16], &TextureView, f32, bool, bool) -> Result<()>
            + 'a,
    >;
    let mut encode: Encode<'_> = if glass {
        use openscp_sdk::native_render::{VulkanFrame, VulkanScene, stream::Packet};
        let mut scene = VulkanScene::new(
            &device,
            &queue,
            city,
            light,
            Some((&view, &day.saved)),
            &anchor,
            env,
            tick,
            dest_format,
        )?;
        let mut packet = Packet {
            environment: env,
            base_tick: tick,
            sequence: 0,
            tick,
            camera: None,
            edits: vec![],
        };
        let stage_queries = timestamps.clone().filter(|_| stages);
        let check_motion = matches!(mode, Output::CheckPresent);
        let scratch = matches!(mode, Output::Export(_, true)).then(|| target(format));
        Box::new(move |enc, m, dest, time, overview, cut| {
            packet.camera = Some(*m);
            let frame = VulkanFrame {
                packet: &packet,
                actors: None,
                ui: None,
                visual_seconds: time,
                overview,
            };
            if dest.texture().format() == TextureFormat::Rgb10a2Unorm {
                scene.encode_taa(
                    enc,
                    scratch.as_ref().ok_or("missing SDR output")?,
                    frame,
                    &[],
                    cut,
                )?;
                scene.resolve_hdr10(enc, dest, None, 203., 1000.)?;
            } else if let Some(q) = &stage_queries {
                scene.encode_taa_timed(
                    enc,
                    dest,
                    frame,
                    &[],
                    cut,
                    q,
                    packet.sequence as u32 * stride,
                )?;
            } else if taa {
                scene.encode_taa(enc, dest, frame, &[], cut)?;
            } else if check_motion {
                scene.encode_with_motion(enc, dest, frame, &[], true)?;
            } else {
                scene.encode(enc, dest, frame)?;
            }
            if check_motion {
                let planes = scene.temporal_inputs().ok_or("missing motion output")?;
                let raw = scene
                    .reconstruction_color()
                    .ok_or("missing linear input")?
                    .texture();
                let t = planes.motion.texture();
                if t.format() != TextureFormat::Rg16Float
                    || raw.format() != TextureFormat::Rgba16Float
                    || raw.size() != t.size()
                    || t.size() != planes.depth.texture().size()
                    || t.size() != planes.hudless.texture().size()
                    || planes.previous_camera.is_some() != (taa && !cut)
                    || planes.sequence != packet.sequence
                    || planes.current_camera != *m
                {
                    return Err("invalid motion output".into());
                }
                eprintln!(
                    "motion_rg16f={}x{} reset={} offset={:?}",
                    t.width(),
                    t.height(),
                    planes.previous_camera.is_none(),
                    planes.raster_shift
                );
            }
            packet.sequence += 1;
            Ok(())
        })
    } else {
        let color = target(look.scene_format());
        let depth = target(TextureFormat::Depth32Float);
        let output = target(format);
        let mut sun = Sunlight::bake_scene_with_look(
            &device,
            &queue,
            &city,
            &color,
            &depth,
            &anchor,
            Some(&light),
            Some((&view, &day.saved, SIZE)),
            look,
        );
        let aa = Fxaa::new(&device, &output, dest_format);
        let queue = queue.clone();
        Box::new(
            move |enc: &mut CommandEncoder,
                  m: &[f32; 16],
                  dest: &TextureView,
                  time: f32,
                  overview: bool,
                  _cut: bool| {
                let draw = |enc: &mut CommandEncoder, color_pass: bool| {
                    let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
                        label: Some("inspection city"),
                        color_attachments: &[Some(attachment(&color, Color::BLACK))],
                        depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                            view: &depth,
                            depth_ops: Some(Operations {
                                load: LoadOp::Clear(0.),
                                store: StoreOp::Store,
                            }),
                            stencil_ops: None,
                        }),
                        ..Default::default()
                    });
                    city.draw(&mut pass);
                    if color_pass {
                        city.draw_particles(&mut pass);
                    }
                };
                sun.set_map_overview(overview);
                city.set_effect_time(&queue, time);
                city.set_camera(&queue, m);
                drop(enc.begin_render_pass(&RenderPassDescriptor {
                    color_attachments: &[Some(attachment(
                        &light,
                        Color {
                            a: -1.,
                            ..Color::TRANSPARENT
                        },
                    ))],
                    ..Default::default()
                }));
                draw(enc, false);
                sun.gather(&queue, enc, &light, m, 1., 50000.);
                draw(enc, true);
                sun.encode(&queue, enc, &output, m, 1., 50000.);
                aa.encode(enc, dest);
                Ok::<(), Box<dyn std::error::Error>>(())
            },
        )
    };
    drop((view, layer, day));
    if let Output::Export(dir, hdr) = mode {
        for (i, pose) in flight.poses.iter().enumerate() {
            let m = pose
                .reversed_matrix(16. / 9., 1., 50000.)
                .ok_or("invalid bookmark")?;
            if taa {
                let scratch = target(format);
                for phase in 0..8 {
                    let mut enc = device.create_command_encoder(&Default::default());
                    encode(&mut enc, &m, &scratch, 0., i == 0, phase == 0)?;
                    queue.submit([enc.finish()]);
                }
            }
            vk::export_frame(&device, &queue, SIZE, dir, i + 1, hdr, |enc, dest| {
                encode(enc, &m, dest, 0., i == 0, !taa)
            })?;
        }
        eprintln!("export_ready env={env:08X} tick={tick}");
        return Ok(());
    }
    let mut presented = 0;

    let mut last_bookmark = None;
    if !check {
        win.show();
    }
    let start = Instant::now();
    let mut last = start;
    let mut previous = None;
    let mut last_draw = start;
    let mut configured = None;
    let mut startup = true;
    while let Some([w, h]) = win.poll_with(|msg, w, l| flight.handle(msg, w, l))? {
        if check {
            if start.elapsed() > Duration::from_secs(30) {
                return Err("Vulkan presentation timed out".into());
            }
            flight.select(presented / per_view);
        }
        if flight.quit {
            break;
        }
        let now = Instant::now();
        let dt = (now - last).as_secs_f32();
        last = now;
        // SAFETY: compare the foreground handle only with our owned window.
        if unsafe { GetForegroundWindow() } != win.handle() {
            flight.release();
        }
        if w == 0 || h == 0 {
            flight.release();
            configured = None;
            std::thread::sleep(Duration::from_millis(80));
            continue;
        }
        flight.step(dt);
        if configured != Some([w, h]) {
            config.width = w;
            config.height = h;
            surface.configure(&device, &config);
            configured = Some([w, h]);
            previous = None;
        }
        let m = flight
            .camera
            .reversed_matrix(w as f32 / h as f32, 1., 50000.)
            .ok_or("invalid view")?;
        if previous == Some(m) && now.duration_since(last_draw) < Duration::from_millis(33) {
            std::thread::sleep(Duration::from_millis(12));
            continue;
        }
        use CurrentSurfaceTexture as Image;
        let image = match surface.get_current_texture() {
            Image::Success(t) => t,
            Image::Suboptimal(t) => {
                configured = None;
                t
            }
            Image::Lost => {
                surface = win.surface(&gpu)?;
                configured = None;
                continue;
            }
            Image::Outdated => {
                configured = None;
                continue;
            }
            Image::Timeout | Image::Occluded => {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            Image::Validation => return Err("surface validation".into()),
        };
        last_draw = now;
        let mut enc = device.create_command_encoder(&Default::default());
        if let Some(q) = &timestamps {
            enc.write_timestamp(q, stride * presented as u32);
        }
        encode(
            &mut enc,
            &m,
            &image.texture.create_view(&Default::default()),
            now.duration_since(start).as_secs_f32(),
            flight.overview(),
            previous.is_none() || last_bookmark != Some(flight.bookmark),
        )?;
        if let Some(q) = &timestamps {
            enc.write_timestamp(q, stride * presented as u32 + stride - 1);
        }
        last_bookmark = Some(flight.bookmark);
        queue.submit([enc.finish()]);
        image.present();
        if check {
            presented += 1;
            if presented == 3 * per_view {
                device.poll(PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(10)),
                })?;
                if let Some(q) = &timestamps {
                    vk::report_timings(&device, &queue, q, per_view, stride)?;
                }
                eprintln!("vulkan_presented={presented} surface={w}x{h}");
                return Ok(());
            }
        }
        previous = Some(m);
        if startup {
            eprintln!("inspection_ready env={env:08X} tick={tick}");
            startup = false;
        }
    }
    if check {
        return Err("surface closed before presenting three views".into());
    }
    Ok(())
}
fn attachment(view: &TextureView, clear: Color) -> RenderPassColorAttachment<'_> {
    RenderPassColorAttachment {
        view,
        resolve_target: None,
        depth_slice: None,
        ops: Operations {
            load: LoadOp::Clear(clear),
            store: StoreOp::Store,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn flight() -> Flight {
        let a = Camera {
            eye: [0., -100., 100.],
            target: [0.; 3],
            vertical_fov_degrees: 50.,
            roll_degrees: 0.,
        };
        Flight::new(
            a,
            Camera {
                eye: [0., -10., 0.],
                ..a
            },
        )
        .unwrap()
    }
    #[test]
    fn map_pans_without_diving_and_resets() {
        let mut f = Flight::bookmarks(flight().poses, true);
        f.handle(WM_KEYDOWN, 49, 0);
        f.handle(WM_KEYDOWN, 87, 0);
        f.step(0.0625);
        assert_eq!(f.camera.eye, [0., -68., 100.]);
        assert!(f.overview());
        f.handle(WM_KEYDOWN, 82, 0);
        assert!(!f.overview());
        assert_eq!(f.camera.eye, f.poses[1].eye);
    }
    #[test]
    fn movement_and_focus() {
        let mut f = flight();
        f.handle(WM_KEYDOWN, 51, 0);
        f.handle(WM_KEYDOWN, 87, 0);
        f.step(0.0625);
        assert_eq!(f.camera.eye, [0., -8., 0.]);
        f.release();
        f.step(0.0625);
        assert_eq!(f.camera.eye, [0., -8., 0.]);
        f.handle(WM_MOUSEWHEEL, 120 << 16, 0);
        assert!(f.camera.eye[1] > -8.);
        f.handle(WM_KEYDOWN, 82, 0);
        assert_eq!(f.camera.eye, f.poses[1].eye);
    }
    #[test]
    fn pole_safe_mouse_look() {
        let mut f = flight();
        f.handle(WM_RBUTTONDOWN, 2, 0);
        f.handle(WM_MOUSEMOVE, 2, (3000 << 16) + 32);
        assert!(f.axes().0[2] < -0.99);
        assert!(f.camera.reversed_matrix(1., 1., 50000.).is_some());
        f.handle(WM_KEYDOWN, 27, 0);
        assert!(f.quit);
    }
}

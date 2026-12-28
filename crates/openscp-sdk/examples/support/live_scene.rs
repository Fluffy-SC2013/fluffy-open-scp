//! Headless x64 scene owner. The host supplies render inputs only. No
//! game object, device pointer, or process read handle crosses this ABI.
use super::scene;
use openscp_sdk::{
    ResourceId,
    native_render::{
        CityPass, DaylightLook, VulkanFrame, VulkanScene, light_target, stream::Packet, wgpu::*,
    },
};
use std::{
    ffi::c_void,
    path::PathBuf,
    sync::atomic::{AtomicI32, Ordering::*},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MAGIC: u32 = 0x53433733;
const SLOTS: usize = 4096;
#[repr(C)]
struct Frame {
    magic: u32,
    width: u32,
    height: u32,
    state: AtomicI32,
    stop: AtomicI32,
    count: u32,
    clip: [f32; 16],
    poses: [[f32; 13]; SLOTS],
}
const _: () = assert!(std::mem::size_of::<Frame>() == 88 + 52 * SLOTS);
type Handle = *mut c_void;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn MapViewOfFile(map: Handle, access: u32, hi: u32, lo: u32, size: usize) -> *mut Frame;
    fn UnmapViewOfFile(view: *mut Frame) -> i32;
    fn WaitForMultipleObjects(count: u32, events: *const Handle, all: i32, timeout: u32) -> u32;
}

// cViewer + C0 already includes the view and projection. Retain the
// perspective divide and screen axes, convert only Z to SDK reversed D32.
fn camera(mut m: [f32; 16]) -> Option<[f32; 16]> {
    if !m.iter().all(|v| v.is_finite()) {
        return None;
    }
    let len = (m[3] * m[3] + m[7] * m[7] + m[11] * m[11]).sqrt();
    if !(0.001..1000.).contains(&len) {
        return None;
    }
    for v in &mut m {
        *v /= len;
    }
    for j in [0, 1] {
        let off = m[j] * m[3] + m[j + 4] * m[7] + m[j + 8] * m[11];
        if off.abs() > 0.006 {
            return None;
        }
        for k in [0, 4, 8, 12] {
            m[k + j] -= off * m[k + 3];
        }
    }
    for j in [2, 6, 10, 14] {
        m[j] = (m[j + 1] - if j == 14 { 50000. } else { 0. }) / (1. - 50000.);
    }
    Some(m)
}
fn pose(v: &[f32; 13]) -> Option<[f32; 16]> {
    if !v.iter().all(|n| n.is_finite()) || !(0.0001..1000.).contains(&v[3]) {
        return None;
    }
    let mut m = [0.; 16];
    for i in 0..3 {
        let col = &v[4 + i * 3..7 + i * 3];
        if (col.iter().map(|x| x * x).sum::<f32>() - 1.).abs() > 0.002 {
            return None;
        }
        for j in 0..3 {
            m[4 * i + j] = col[j] * v[3];
        }
    }
    m[12..15].copy_from_slice(&v[..3]);
    m[15] = 1.;
    Some(m)
}
struct Binding {
    key: u64,
    model: ResourceId,
    base: [f32; 16],
    current: [f32; 16],
}
// A saved slot alone is not an identity. Require the same placement
// throughout the trial. Do not reassign a demolished building to a new lot.
fn updates(items: &mut [Binding], slots: &[[f32; 13]], packet: &mut Packet) -> bool {
    packet.edits.clear();
    let mut matches = 0;
    for b in items.iter_mut() {
        let Some(m) = slots.get(b.key as u32 as usize).and_then(pose) else {
            continue;
        };
        if (12..15).any(|i| (m[i] - b.base[i]).abs() > 0.05) {
            continue;
        }
        if (0..12).any(|i| (m[i] - b.base[i]).abs() > 0.2) {
            continue;
        }
        matches += 1;
        if b.current != m {
            packet.edits.push((b.key, b.model, m));
            b.current = m;
        }
    }
    matches >= 32 && matches * 4 >= items.len() * 3
}

pub(super) fn run(args: &[std::ffi::OsString]) -> Result<()> {
    let [map, parent, wake] = args else {
        return Err("expected three inherited handles".into());
    };
    let handle = |x: &std::ffi::OsString| -> Result<Handle> {
        let v = x.to_str().ok_or("handle")?.parse::<u32>()?;
        if v == 0 {
            return Err("null handle".into());
        }
        Ok(v as usize as Handle)
    };
    let map = handle(map)?;
    let events = [handle(parent)?, handle(wake)?];
    let head = std::mem::size_of::<Frame>();
    let header = unsafe { MapViewOfFile(map, 2, 0, 0, head) };
    if header.is_null() {
        return Err("header".into());
    }
    let (magic, width, height) = unsafe {
        let h = &*header;
        (h.magic, h.width, h.height)
    };
    unsafe { UnmapViewOfFile(header) };
    if magic != MAGIC || !(640..=3840).contains(&width) || !(360..=2160).contains(&height) {
        return Err("extent".into());
    }
    let bytes = (width * height * 4) as usize;
    let ptr = unsafe { MapViewOfFile(map, 2, 0, 0, head + bytes) };
    if ptr.is_null() {
        return Err("plane".into());
    }
    // One outstanding frame. Access payload only between acquiring state 2
    // and publishing state 3. Host cannot write until state returns to 1.
    let state = unsafe { &(*ptr).state };
    let stop = unsafe { &(*ptr).stop };
    let result = serve(ptr, events, width, height, state, stop);
    state.store(-1, Release);
    unsafe { UnmapViewOfFile(ptr) };
    result
}
fn serve(
    ptr: *mut Frame,
    events: [Handle; 2],
    width: u32,
    height: u32,
    state: &AtomicI32,
    stop: &AtomicI32,
) -> Result<()> {
    let dir = std::env::current_exe()?.parent().ok_or("home")?.to_owned();
    let data = dir
        .parent()
        .ok_or("data")?
        .join("SimCityData")
        .into_os_string();
    let slot = PathBuf::from(std::env::var_os("USERPROFILE").ok_or("profile")?)
        .join("Documents/SimCity/Games/9a3b6720cd3c03da/25/1031");
    let file = super::vulkan_8k::snapshot(&slot)?.into_os_string();
    let mut day = scene::Daylight {
        refined: true,
        atlas: Default::default(),
        terrain: None,
        sea: 0.,
        saved: Default::default(),
        lots: Default::default(),
    };
    let (view, env, tick, layer) =
        scene::load_profile(&file, None, &data, &[], true, Some(&mut day), true)?;
    if env != 0xde69ffb1 || stop.load(Acquire) != 0 {
        return Err("unexpected city".into());
    }
    let mut items: Vec<_> = view
        .batches
        .iter()
        .flat_map(|batch| {
            batch
                .instances
                .iter()
                .filter(|i| (i.key as u32) < SLOTS as u32)
                .map(move |i| Binding {
                    key: i.key,
                    model: batch.model,
                    base: i.matrix,
                    current: i.matrix,
                })
        })
        .collect();
    let mut desc = InstanceDescriptor::new_without_display_handle();
    desc.backends = Backends::VULKAN;
    let instance = Instance::new(desc);
    let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
        power_preference: PowerPreference::HighPerformance,
        ..Default::default()
    }))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor::default()))?;
    let format = TextureFormat::Bgra8UnormSrgb;
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let output = device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let dest = output.create_view(&Default::default());
    let stride = (width * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&BufferDescriptor {
        label: None,
        size: u64::from(stride) * u64::from(height),
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let light = light_target(&device, width, height);
    let mut city = CityPass::upload_daylight(&device, DaylightLook::TiltShift, &view, true)?;
    city.set_shadow_resolution(&device, 2048)?;
    if let Some(layer) = &layer {
        city.set_roads(&device, &queue, &layer.0)?;
        city.set_embedded_colors(&device, &queue, &layer.1)?;
    }
    day.saved.set_glass_mask(true);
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
    let start = Instant::now();
    let mut scene = None;
    let mut packet = Packet {
        environment: env,
        base_tick: tick,
        tick,
        sequence: 0,
        camera: None,
        edits: vec![],
    };
    let mut setup = Some((city, light, view, day));
    state.store(1, Release);
    while stop.load(Acquire) == 0
        && unsafe { WaitForMultipleObjects(2, events.as_ptr(), 0, u32::MAX) } == 1
    {
        if stop.load(Acquire) != 0 || state.load(Acquire) != 2 {
            break;
        }
        // Do not borrow the entire shared header while the host can
        // concurrently signal stop.
        let f = unsafe { &*ptr };
        let m = camera(f.clip).ok_or("invalid live camera")?;
        if !updates(
            &mut items,
            f.poses.get(..f.count as usize).ok_or("slot count")?,
            &mut packet,
        ) {
            return Err("different scene".into());
        }
        if let Some((city, light, view, day)) = setup.take() {
            scene = Some(VulkanScene::new(
                &device,
                &queue,
                city,
                light,
                Some((&view, &day.saved)),
                &m,
                env,
                tick,
                format,
            )?);
        }
        packet.camera = Some(m);
        let mut enc = device.create_command_encoder(&Default::default());
        scene.as_mut().unwrap().encode_taa(
            &mut enc,
            &dest,
            VulkanFrame {
                packet: &packet,
                actors: None,
                ui: None,
                visual_seconds: start.elapsed().as_secs_f32(),
                overview: false,
            },
            &[],
            packet.sequence == 0,
        )?;
        enc.copy_texture_to_buffer(
            output.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buffer,
                layout: TexelCopyBufferLayout {
                    bytes_per_row: Some(stride),
                    ..Default::default()
                },
            },
            size,
        );
        let submission = queue.submit([enc.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device.poll(PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(10)),
        })?;
        rx.recv_timeout(Duration::from_secs(1))??;
        {
            let mapped = buffer.slice(..).get_mapped_range();
            let out = unsafe {
                std::slice::from_raw_parts_mut(
                    ptr.add(1).cast::<u8>(),
                    (width * height * 4) as usize,
                )
            };
            for (src, dst) in mapped
                .chunks_exact(stride as usize)
                .zip(out.chunks_exact_mut(width as usize * 4))
            {
                dst.copy_from_slice(&src[..dst.len()]);
            }
        }
        buffer.unmap();
        packet.sequence += 1;
        state.store(3, Release);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projection_preserves_xyw_and_reverses_near_depth() {
        let mut m = [0.; 16];
        assert!(camera(m).is_none());
        m[0] = 1.;
        m[5] = 2.;
        m[11] = 1.;
        m[14] = -100.;
        let a = camera(m).unwrap();
        assert_eq!((a[0], a[5], a[11]), (1., 2., 1.));
        assert!((a[10] + a[14] - 1.).abs() < 1e-6);
        m[7] = f32::NAN;
        assert!(camera(m).is_none());
    }
}

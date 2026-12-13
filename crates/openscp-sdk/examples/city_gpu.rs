//! Offscreen geometry only. No Present, simulation, material or UI cost.
use openscp_sdk::{
    native_render::{CityPass, wgpu::*},
    package::Package,
    restoration,
    save::{Limits, Save},
};
use std::{
    fs::File,
    io::Read,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn wait(device: &Device) -> Result<()> {
    device.poll(PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_secs(10)),
    })?;
    Ok(())
}
fn read(device: &Device, buffer: &Buffer) -> Result<Vec<u8>> {
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    wait(device)?;
    rx.recv_timeout(Duration::from_secs(1))??;
    let bytes = buffer.slice(..).get_mapped_range().to_vec();
    buffer.unmap();
    Ok(bytes)
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [api, egb, map, data, out] = args.as_slice() else {
        return Err("city_gpu dx12|vulkan CITY.egb MAP.package SimCityData NEW.png".into());
    };
    let mut desc = InstanceDescriptor::new_without_display_handle();
    desc.backends = match api.to_str() {
        Some("dx12") => Backends::DX12,
        Some("vulkan") => Backends::VULKAN,
        _ => return Err("unknown API".into()),
    };
    let gpu = Instance::new(desc);
    let adapter = pollster::block_on(gpu.request_adapter(&RequestAdapterOptions {
        power_preference: PowerPreference::HighPerformance,
        ..Default::default()
    }))?;
    let info = adapter.get_info();
    println!(
        "adapter={} backend={:?} device={:?}",
        info.name, info.backend, info.device_type
    );
    if info.device_type == DeviceType::Cpu {
        return Err("software adapter".into());
    }
    let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
        required_features: Features::TIMESTAMP_QUERY,
        ..Default::default()
    }))?;
    let limits = Limits::default();
    let mut input = Vec::new();
    File::open(egb)?
        .take(limits.max_input_bytes as u64 + 1)
        .read_to_end(&mut input)?;
    let save = Save::parse(&input, limits)?;
    let city = restoration::City::read(&save, 100000, 200000)?;
    let packs = restoration::package_paths(data.as_ref())?
        .iter()
        .map(Package::open)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let view = restoration::inspection(&city, &Package::open(map)?, &packs, 2_000_000)?;
    if view.batches.is_empty() {
        return Err("no model batches".into());
    }
    let format = TextureFormat::Rgba8UnormSrgb;
    let renderer = CityPass::upload(&device, format, &view)?;
    let instances = view
        .batches
        .iter()
        .map(|b| b.instances.len())
        .sum::<usize>();
    let triangles = view.indices.len() / 3
        + view
            .batches
            .iter()
            .map(|b| b.instances.len() * b.indices.len() / 3)
            .sum::<usize>();
    println!(
        "env={:08X} tick={} models={} instances={} unresolved={} draws={} triangles={}",
        city.header.environment,
        city.header.ticks,
        view.batches.len(),
        instances,
        view.unresolved.len(),
        renderer.draw_count(),
        triangles
    );
    let (s, c) = 0.72f32.sin_cos();
    let datum = view.terrain.iter().map(|p| p[2]).sum::<f32>() / view.terrain.len() as f32;
    // Fit the projected terrain and all instance bounds, including tall plops.
    let mut radius = 0f32;
    let mut include = |[px, py, pz]: [f32; 3], [ex, ey, ez]: [f32; 3]| {
        let vertical = (py * c + (pz - datum) * s).abs() + ey * c + ez * s;
        radius = radius.max(px.abs() + ex).max(vertical * 1920. / 1080.);
    };
    for &p in &view.terrain {
        include(p, [0.; 3]);
    }
    for i in view.batches.iter().flat_map(|b| &b.instances) {
        include(i.bounds.center, i.bounds.extent);
    }
    let x = 0.96 / radius;
    let y = x * 1920. / 1080.;
    renderer.set_camera(
        &queue,
        &[
            x,
            0.,
            0.,
            0.,
            0.,
            c * y,
            s / 20000.,
            0.,
            0.,
            s * y,
            -c / 20000.,
            0.,
            0.,
            -datum * s * y,
            0.5 + datum * c / 20000.,
            1.,
        ],
    );
    let size = Extent3d {
        width: 1920,
        height: 1080,
        depth_or_array_layers: 1,
    };
    let target = |format, usage| {
        device.create_texture(&TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let color = target(
        format,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
    );
    let depth = target(
        TextureFormat::Depth32Float,
        TextureUsages::RENDER_ATTACHMENT,
    );
    let cv = color.create_view(&Default::default());
    let dv = depth.create_view(&Default::default());
    let queries = device.create_query_set(&QuerySetDescriptor {
        label: None,
        ty: QueryType::Timestamp,
        count: 2,
    });
    let buffer = |size, usage| {
        device.create_buffer(&BufferDescriptor {
            label: None,
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let resolve = buffer(256, BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC);
    let staging = buffer(16, BufferUsages::COPY_DST | BufferUsages::MAP_READ);
    let mut gpu_ms = Vec::new();
    let mut wall_ms = Vec::new();
    for i in 0..65 {
        let start = Instant::now();
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &cv,
                    resolve_target: None,
                    depth_slice: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &dv,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: Some(RenderPassTimestampWrites {
                    query_set: &queries,
                    beginning_of_pass_write_index: Some(0),
                    end_of_pass_write_index: Some(1),
                }),
                ..Default::default()
            });
            renderer.draw(&mut pass);
        }
        enc.resolve_query_set(&queries, 0..2, &resolve, 0);
        enc.copy_buffer_to_buffer(&resolve, 0, &staging, 0, 16);
        queue.submit([enc.finish()]);
        let bytes = read(&device, &staging)?;
        let elapsed = start.elapsed().as_secs_f64() * 1e3;
        let a = u64::from_le_bytes(bytes[..8].try_into()?);
        let b = u64::from_le_bytes(bytes[8..].try_into()?);
        if i >= 5 {
            if b <= a {
                return Err("invalid GPU timestamps".into());
            }
            gpu_ms.push((b - a) as f64 * queue.get_timestamp_period() as f64 / 1e6);
            wall_ms.push(elapsed);
        }
    }
    for (label, mut values) in [("gpu_pass", gpu_ms), ("submit_and_readback", wall_ms)] {
        values.sort_by(f64::total_cmp);
        println!(
            "{label} 1920x1080 n=60 p50_ms={:.3} p95_ms={:.3} max_ms={:.3}",
            (values[29] + values[30]) / 2.,
            values[56],
            values[59]
        );
    }
    let image = buffer(
        1920 * 1080 * 4,
        BufferUsages::COPY_DST | BufferUsages::MAP_READ,
    );
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        color.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: &image,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(1920 * 4),
                rows_per_image: Some(1080),
            },
        },
        size,
    );
    queue.submit([enc.finish()]);
    let pixels = read(&device, &image)?;
    if !pixels.chunks_exact(4).any(|p| p[0] > 120) {
        return Err("no building pixels".into());
    }
    let mut png = png::Encoder::new(File::create_new(out)?, 1920, 1080);
    png.set_color(png::ColorType::Rgba);
    let mut writer = png.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    Ok(())
}

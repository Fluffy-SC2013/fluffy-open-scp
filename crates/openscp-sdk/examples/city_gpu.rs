//! Offscreen geometry only. No Present, simulation, material or UI cost.
#[path = "support/scene.rs"]
mod scene;
#[path = "support/shot.rs"]
mod shot;
use openscp_sdk::native_render::{CityPass, DaylightLook, wgpu::*};
use std::{
    fs::File,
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
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    let extras = scene::extra_packages(&mut args)?;
    let roads = scene::road_option(&mut args);
    let glass = args.first().is_some_and(|a| a == "--glass");
    if glass {
        args.remove(0);
    }
    let look = if args.first().is_some_and(|a| a == "--tilt-shift") {
        DaylightLook::TiltShift
    } else if args.first().is_some_and(|a| a == "--cinematic") {
        DaylightLook::Cinematic
    } else {
        DaylightLook::Original
    };
    let refined = look != DaylightLook::Original || args.first().is_some_and(|a| a == "--refined");
    let mut daylight = (refined || args.first().is_some_and(|a| a == "--daylight")).then(|| {
        args.remove(0);
        scene::Daylight {
            refined,
            atlas: Default::default(),
            sea: 0.,
            terrain: None,
            saved: Default::default(),
            lots: Default::default(),
        }
    });
    let dolly = args.first().is_some_and(|x| x == "--dolly");
    let shot = if dolly || args.first().is_some_and(|x| x == "--shot") {
        let frames = shot::load(args.get(1).ok_or("expected shot JSON")?, dolly)?;
        args.drain(..2);
        Some(frames)
    } else {
        None
    };
    let detail = if args.first().is_some_and(|x| x == "--detail") {
        args.remove(0);
        if args.is_empty() {
            return Err("expected detail PNG path".into());
        }
        Some(args.remove(0))
    } else {
        None
    };
    let uhd = args.last().is_some_and(|x| x == "--uhd");
    if uhd {
        if shot.is_none() {
            return Err("--uhd requires a shot".into());
        }
        args.pop();
    }
    let timings = args.last().is_some_and(|x| x == "--timings-only");
    if timings {
        if shot.is_none() {
            return Err("--timings-only requires a shot".into());
        }
        args.pop();
    }
    let fxaa = args.last().is_some_and(|x| x == "--fxaa");
    if fxaa {
        args.pop();
    }
    let replay = args.last().is_some_and(|x| x == "--replay");
    if replay {
        args.pop();
    }
    let verify = args.last().is_some_and(|x| x == "--verify-deltas");
    if verify {
        args.pop();
    }
    if shot.is_some() && (verify || detail.is_some()) {
        return Err("--shot cannot verify deltas".into());
    }
    if detail.is_some() && !verify {
        return Err("--detail requires --verify-deltas".into());
    }
    if look == DaylightLook::Cinematic && (shot.is_none() || timings) {
        return Err("--cinematic requires --shot or --dolly with color output".into());
    }
    if look == DaylightLook::TiltShift && (shot.is_none() || timings) {
        return Err("--tilt-shift requires --shot or --dolly with color output".into());
    }
    let [api, egb, map, data, out] = args.as_slice() else {
        return Err(
            "city_gpu [--extra-package FILE] [--roads] [--glass] [--daylight | --refined | --cinematic | --tilt-shift] [--shot KEYS.json | --dolly KEYS.json | --detail NEW.png] dx12|vulkan CITY.egb MAP.package SimCityData NEW.png|NEW_DIR [--verify-deltas] [--replay] [--fxaa | --timings-only] [--uhd]"
                .into(),
        );
    };
    if glass && (api != "vulkan" || look == DaylightLook::Original || verify) {
        return Err("--glass requires Vulkan cinematic or tilt-shift shots without deltas".into());
    }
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
    let glass_timer = glass
        && adapter
            .features()
            .contains(Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);
    let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
        required_features: Features::TIMESTAMP_QUERY
            | if glass_timer {
                Features::TIMESTAMP_QUERY_INSIDE_ENCODERS
            } else {
                Features::empty()
            },
        ..Default::default()
    }))?;
    let (mut view, environment, tick, layer) =
        scene::load_scene(egb, Some(map), data, &extras, roads, daylight.as_mut())?;
    if let Some(day) = &mut daylight {
        day.saved.set_glass_mask(glass);
    }
    let format = TextureFormat::Rgba8UnormSrgb;
    let mut renderer = CityPass::upload_daylight(&device, look, &view, shot.is_some())?;
    let size = Extent3d {
        width: if uhd { 3840 } else { 1920 },
        height: if uhd { 2160 } else { 1080 },
        depth_or_array_layers: 1,
    };
    let lights = (refined && shot.is_some() && !timings)
        .then(|| openscp_sdk::native_render::light_target(&device, size.width, size.height));
    let attach = |pass: &mut CityPass| -> Result<()> {
        if let Some(layer) = &layer {
            pass.set_roads(&device, &queue, &layer.0)?;
            pass.set_embedded_colors(&device, &queue, &layer.1)?;
        }
        if let Some(day) = &daylight {
            let surfaces = pass.set_lit_daylight(
                &device,
                &queue,
                &day.atlas,
                day.sea,
                &day.saved,
                lights.as_ref(),
            )?;
            if let Some(t) = &day.terrain {
                pass.set_terrain_material(&device, &queue, t, day.sea)?;
            }
            pass.set_lots(&device, &queue, &day.lots)?;
            println!(
                "daylight sea={} surfaces={} textures={} models_with_facades={}",
                day.sea,
                surfaces,
                day.atlas.textures.len(),
                day.atlas
                    .models
                    .values()
                    .filter(|m| m.surfaces.iter().any(|s| s.maps.is_some()))
                    .count()
            );
        }
        Ok(())
    };
    attach(&mut renderer)?;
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
        "env={:08X} tick={} models={} instances={} unresolved={} resident_draws={} resident_triangles={}",
        environment,
        tick,
        view.batches.len(),
        instances,
        view.unresolved.len(),
        renderer.draw_count(),
        triangles
    );
    if shot.is_some() {
        if let Some(tall) = view
            .batches
            .iter()
            .flat_map(|b| &b.instances)
            .max_by(|a, b| a.bounds.extent[2].total_cmp(&b.bounds.extent[2]))
        {
            println!(
                "tallest center={:?} half_size={:?}",
                tall.bounds.center, tall.bounds.extent
            );
        }
    }
    if replay {
        renderer.set_command_replay(Some(&device));
    }
    scene::fit(&view, &renderer, &queue, [1920, 1080]);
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
        look.scene_format(),
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::TEXTURE_BINDING,
    );
    let depth = target(
        TextureFormat::Depth32Float,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
    );
    let cv = color.create_view(&Default::default());
    let dv = depth.create_view(&Default::default());
    let reflections = glass
        .then(|| openscp_sdk::native_render::VulkanGlass::new(&device, &color, &depth))
        .transpose()?;
    let resolved = reflections.as_ref().map_or(&cv, |g| g.output());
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
    let mut encode_ms = Vec::new();
    let encode = std::cell::Cell::new(0.0);
    let color_pass = std::cell::Cell::new(false);
    let render = |renderer: &CityPass| -> Result<(u64, u64, f64)> {
        let start = Instant::now();
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: if color_pass.get() { &cv } else { resolved },
                    resolve_target: None,
                    depth_slice: None,
                    ops: Operations {
                        load: LoadOp::Clear(if shot.is_some() {
                            Color {
                                r: 0.48,
                                g: 0.71,
                                b: 0.94,
                                a: 1.,
                            }
                        } else {
                            Color::BLACK
                        }),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &dv,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(if shot.is_some() { 0. } else { 1. }),
                        store: if refined && shot.is_some() && !timings {
                            StoreOp::Store
                        } else {
                            StoreOp::Discard
                        },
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
            let before = Instant::now();
            renderer.draw(&mut pass);
            if color_pass.get() && !glass {
                renderer.draw_particles(&mut pass);
            }
            encode.set(before.elapsed().as_secs_f64() * 1e3);
        }
        enc.resolve_query_set(&queries, 0..2, &resolve, 0);
        enc.copy_buffer_to_buffer(&resolve, 0, &staging, 0, 16);
        queue.submit([enc.finish()]);
        let bytes = read(&device, &staging)?;
        let elapsed = start.elapsed().as_secs_f64() * 1e3;
        let a = u64::from_le_bytes(bytes[..8].try_into()?);
        let b = u64::from_le_bytes(bytes[8..].try_into()?);
        Ok((a, b, elapsed))
    };
    if shot.is_none() {
        for i in 0..65 {
            let (a, b, elapsed) = render(&renderer)?;
            if i >= 5 {
                if b <= a {
                    return Err("invalid GPU timestamps".into());
                }
                gpu_ms.push((b - a) as f64 * queue.get_timestamp_period() as f64 / 1e6);
                wall_ms.push(elapsed);
                encode_ms.push(encode.get());
            }
        }
        for (label, mut values) in [
            ("cpu_draw_encode", encode_ms),
            ("gpu_pass", gpu_ms),
            ("submit_and_readback", wall_ms),
        ] {
            values.sort_by(f64::total_cmp);
            println!(
                "{label} 1920x1080 n=60 p50_ms={:.3} p95_ms={:.3} max_ms={:.3}",
                (values[29] + values[30]) / 2.,
                values[56],
                values[59]
            );
        }
    }
    let image = buffer(
        u64::from(size.width * size.height * 4),
        BufferUsages::COPY_DST | BufferUsages::MAP_READ,
    );
    let read_color = |color: &Texture| -> Result<Vec<u8>> {
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            color.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &image,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size.width * 4),
                    rows_per_image: Some(size.height),
                },
            },
            size,
        );
        queue.submit([enc.finish()]);
        read(&device, &image)
    };
    let pixels_from_target = || read_color(&color);
    if let Some(frames) = &shot {
        let dir = std::path::Path::new(out);
        if !timings {
            std::fs::create_dir(dir)?;
        }
        let sunlight = lights.as_ref().map(|light| {
            let texture = target(
                format,
                TextureUsages::RENDER_ATTACHMENT
                    | TextureUsages::TEXTURE_BINDING
                    | TextureUsages::COPY_SRC,
            );
            let output = texture.create_view(&Default::default());
            (
                openscp_sdk::native_render::Sunlight::bake_scene_with_look(
                    &device,
                    &queue,
                    &renderer,
                    resolved,
                    &dv,
                    frames.last().unwrap(),
                    Some(light),
                    Some((
                        &view,
                        &daylight.as_ref().unwrap().saved,
                        [size.width, size.height],
                    )),
                    look,
                ),
                texture,
                output,
            )
        });
        let aa = fxaa.then(|| {
            (
                openscp_sdk::native_render::presentation::Fxaa::new(
                    &device,
                    sunlight.as_ref().map_or(&cv, |a| &a.2),
                    format,
                ),
                target(
                    format,
                    TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
                ),
            )
        });
        for m in frames.iter().cycle().take(if timings { 240 } else { 0 }) {
            renderer.set_camera(&queue, m);
            render(&renderer)?;
        }
        println!("frame,gpu_ms,cpu_encode_ms,submit_wait_ms");
        for (i, m) in frames.iter().enumerate() {
            renderer.set_effect_time(&queue, i as f32 / 30.);
            renderer.set_camera(&queue, m);
            if let Some(light) = &lights {
                let mut enc = device.create_command_encoder(&Default::default());
                drop(enc.begin_render_pass(&RenderPassDescriptor {
                    label: Some("clear deferred lighting"),
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: light,
                        resolve_target: None,
                        depth_slice: None,
                        ops: Operations {
                            // Negative FP16 alpha requests a facade normal prepass.
                            load: LoadOp::Clear(Color {
                                a: -1.,
                                ..Color::TRANSPARENT
                            }),
                            store: StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                }));
                queue.submit([enc.finish()]);
            }
            let (a, b, elapsed) = render(&renderer)?;
            if b < a {
                return Err("invalid GPU timestamps".into());
            }
            println!(
                "{i},{:.6},{:.6},{elapsed:.6}",
                (b - a) as f64 * queue.get_timestamp_period() as f64 / 1e6,
                encode.get()
            );
            if timings {
                continue;
            }
            if let (Some((pass, _, output)), Some(light)) = (&sunlight, &lights) {
                let mut encoder = device.create_command_encoder(&Default::default());
                pass.gather(&queue, &mut encoder, light, m, 1., 50000.);
                queue.submit([encoder.finish()]);
                color_pass.set(true);
                render(&renderer)?;
                color_pass.set(false);
                let mut encoder = device.create_command_encoder(&Default::default());
                if let Some(g) = &reflections {
                    if glass_timer {
                        encoder.write_timestamp(&queries, 0);
                    }
                    g.encode_city(&queue, &mut encoder, &renderer, &dv, m, 1., 50000.)?;
                    if glass_timer {
                        encoder.write_timestamp(&queries, 1);
                        encoder.resolve_query_set(&queries, 0..2, &resolve, 0);
                        encoder.copy_buffer_to_buffer(&resolve, 0, &staging, 0, 16);
                    }
                }
                pass.encode(&queue, &mut encoder, output, m, 1., 50000.);
                queue.submit([encoder.finish()]);
                if glass_timer {
                    let bytes = read(&device, &staging)?;
                    let a = u64::from_le_bytes(bytes[..8].try_into()?);
                    let b = u64::from_le_bytes(bytes[8..].try_into()?);
                    let ms = b.checked_sub(a).ok_or("invalid glass timestamps")? as f64
                        * queue.get_timestamp_period() as f64
                        / 1e6;
                    eprintln!("frame={i} glass_and_particles_gpu_ms={ms:.4}");
                }
            }
            let pixels = if let Some((filter, output)) = &aa {
                let mut encoder = device.create_command_encoder(&Default::default());
                filter.encode(&mut encoder, &output.create_view(&Default::default()));
                queue.submit([encoder.finish()]);
                read_color(output)?
            } else if let Some((_, texture, _)) = &sunlight {
                read_color(texture)?
            } else {
                pixels_from_target()?
            };
            let file = File::create_new(dir.join(format!("{i:06}.png")))?;
            let mut png = png::Encoder::new(std::io::BufWriter::new(file), size.width, size.height);
            png.set_color(png::ColorType::Rgba);
            png.set_compression(png::Compression::Fast);
            let mut writer = png.write_header()?;
            writer.write_image_data(&pixels)?;
            writer.finish()?;
        }
        println!("frames={}", frames.len());
        return Ok(());
    }
    let pixels = pixels_from_target()?;
    let mut filtered_output = None;
    if verify || fxaa {
        let output = target(
            format,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        let filter = openscp_sdk::native_render::presentation::Fxaa::new(&device, &cv, format);
        let mut encoder = device.create_command_encoder(&Default::default());
        filter.encode(&mut encoder, &output.create_view(&Default::default()));
        queue.submit([encoder.finish()]);
        let filtered = read_color(&output)?;
        let mut changed = 0;
        for (a, b) in pixels.chunks_exact(4).zip(filtered.chunks_exact(4)) {
            assert_eq!(a[3], b[3]);
            changed += usize::from(a != b);
        }
        assert!(changed < pixels.len() / 4);
        if fxaa {
            filtered_output = Some(filtered);
        }
        println!("fxaa_changed_pixels={changed} alpha_exact=true");
    }
    if replay {
        renderer.set_command_replay(None);
        render(&renderer)?;
        assert!(
            pixels == pixels_from_target()?,
            "command replay changed pixels"
        );
        renderer.set_command_replay(Some(&device));
    }
    if verify {
        use openscp_sdk::visual::{
            playback::{Camera, Instance as Entity, Pose, World, channel},
            timeline::Snapshot,
        };
        let unchanged = renderer.update(&device, &queue, &view)?;
        attach(&mut renderer)?;
        assert_eq!(unchanged.reused_meshes, renderer.draw_count());
        assert_eq!(
            (unchanged.geometry_bytes, unchanged.transform_bytes),
            (0, 0)
        );
        let (batch, inst) = view
            .batches
            .iter()
            .flat_map(|b| b.instances.iter().map(move |i| (b, i)))
            .max_by(|(_, a), (_, b)| a.bounds.extent[2].total_cmp(&b.bounds.extent[2]))
            .ok_or("no instances")?;
        let [x, y, _] = inst.bounds.center;
        let sx = 1. / 640.;
        let sy = 1. / 360.;
        let closeup = [
            sx,
            0.,
            0.,
            0.,
            0.,
            sy,
            0.,
            0.,
            0.,
            0.,
            -1. / 20000.,
            0.,
            -sx * x,
            -sy * y,
            0.5,
            1.,
        ];
        renderer.set_camera(&queue, &closeup);
        let mut reference = None;
        let mut times = [Vec::new(), Vec::new(), Vec::new()];
        for i in 0..22 {
            for j in 0..3 {
                let mode = (i + j) % 3;
                renderer.set_culling(mode != 0);
                renderer.set_terrain_culling(mode == 2);
                let (a, b, _) = render(&renderer)?;
                if i == 0 {
                    let image = pixels_from_target()?;
                    if let Some(other) = &reference {
                        assert!(&image == other, "culling changed pixels");
                    } else {
                        if let Some(file) = &detail {
                            write_png(file, &image)?;
                        }
                        reference = Some(image);
                    }
                    println!("closeup culling={mode} {:?}", renderer.submission());
                }
                if i >= 2 && b > a {
                    times[mode].push((b - a) as f64 * queue.get_timestamp_period() as f64 / 1e6);
                }
            }
        }
        for (enabled, mut samples) in times.into_iter().enumerate() {
            samples.sort_by(f64::total_cmp);
            if samples.len() == 20 {
                println!(
                    "closeup culling={enabled} identical=true gpu_p50_ms={:.3}",
                    (samples[9] + samples[10]) / 2.
                );
            }
        }
        renderer.set_culling(true);
        renderer.set_terrain_culling(true);
        scene::fit(&view, &renderer, &queue, [1920, 1080]);
        // Synthetic clock, real GPU readback. Check sparse updates against direct draws.
        use openscp_sdk::native_render::stream::{
            InstanceSlot, InstanceSource, InstanceUpdate, Packet, Receiver, SmoothReceiver,
        };
        // Synthetic host slot assignments. No assumption that an EGB key is a graphics slot.
        let mut table = Vec::new();
        let mut graphics = std::collections::HashMap::new();
        let mut bindings = Vec::new();
        for item in view.batches.iter().flat_map(|b| &b.instances) {
            let gfx = item.binding.graphics;
            let key = (u64::from(gfx.group) << 32) | u64::from(gfx.instance);
            let (model_id, slot) = graphics.entry(key).or_insert_with(|| {
                let index = table.len() as u32;
                table.push((key, index as i32));
                (index, 0u32)
            });
            bindings.push((
                InstanceSlot {
                    model_id: *model_id,
                    slot: *slot,
                    generation: 1,
                },
                item,
            ));
            *slot += 1;
        }
        // Reconstruct the offline slot layout from a saved scene for this test.
        // Real hosts supply the hash of the loaded executable and copied bytes.
        use openscp_sdk::native_render::stream::OFFLINE_EXE_SHA256;
        let mut vectors = vec![Vec::new(); table.len()];
        for &(id, item) in &bindings {
            let vector = &mut vectors[id.model_id as usize];
            assert_eq!(vector.len(), id.slot as usize * 60);
            vector.extend_from_slice(&0u32.to_le_bytes());
            vector.extend_from_slice(&6u16.to_le_bytes());
            vector.extend_from_slice(&0u16.to_le_bytes());
            for index in [12, 13, 14, 15, 0, 1, 2, 4, 5, 6, 8, 9, 10] {
                vector.extend_from_slice(&item.matrix[index].to_le_bytes());
            }
        }
        for v in &mut vectors {
            let last = v.chunks_exact_mut(60).next_back().unwrap();
            last[..4].copy_from_slice(&0x4000_0000u32.to_le_bytes());
        }
        let inputs = bindings
            .iter()
            .map(|&(id, _)| {
                InstanceUpdate::from_offline_slots(
                    &OFFLINE_EXE_SHA256,
                    id,
                    &vectors[id.model_id as usize],
                )
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        // Exercise the graphics table join independent of save and batch order.
        let reversed: Vec<_> = inputs.iter().rev().copied().collect();
        let mut source =
            match InstanceSource::from_snapshot(environment, tick, &view, &table, &reversed) {
                Ok(source) => {
                    println!(
                        "graphics_keys={} exact_matches={}",
                        table.len(),
                        inputs.len()
                    );
                    source
                }
                Err("ambiguous graphics instance") => {
                    println!("coincident instances require explicit host bindings");
                    InstanceSource::new(environment, tick, &bindings)?
                }
                Err(e) => return Err(e.into()),
            };
        let mut smooth = SmoothReceiver::new(environment, tick);
        let ms = Duration::from_millis;
        for chunk in inputs.chunks(openscp_sdk::native_render::stream::MAX_EDITS) {
            let baseline = source.packet(environment, tick, chunk)?;
            assert!(baseline.edits.is_empty());
            smooth.apply(&mut renderer, &queue, baseline, ms(0))?;
        }
        let id = bindings
            .iter()
            .find(|(_, item)| item.key == inst.key)
            .unwrap()
            .0;
        let vector = &mut vectors[id.model_id as usize];
        let offset = id.slot as usize * 60;
        vector[offset + 6..offset + 8].copy_from_slice(&1u16.to_le_bytes());
        vector[offset + 8..offset + 12].copy_from_slice(&(inst.matrix[12] + 30.).to_le_bytes());
        let moved = InstanceUpdate::from_offline_slot(
            &OFFLINE_EXE_SHA256,
            id,
            vector[offset..offset + 60].try_into()?,
        )?;
        let mut reused = moved;
        reused.id.generation += 1;
        assert_eq!(
            source.packet(environment, tick + 1, &[moved, reused]),
            Err("instance generation changed")
        );
        assert!(
            source
                .packet(environment, tick + 1, &[moved, moved])
                .is_err()
        );
        let mut wire = Vec::new();
        source
            .packet(environment, tick + 1, &[moved])?
            .write(&mut wire)?;
        let mut packet = Packet::read(&mut wire.as_slice())?.unwrap();
        assert_eq!(packet.edits.len(), 1);
        assert_eq!(packet.edits[0].0, inst.key);
        assert_eq!(packet.edits[0].1, batch.model);
        println!(
            "source_slots={} moved=1 packet_bytes={} reuse_rejected=true",
            bindings.len(),
            wire.len()
        );
        assert_eq!(
            smooth.apply(&mut renderer, &queue, packet.clone(), ms(250))?,
            0
        );
        let mut wrong = packet.clone();
        wrong.environment ^= 1;
        wrong.sequence += 1;
        assert_eq!(
            smooth.apply(&mut renderer, &queue, wrong, ms(260)),
            Err("wrong scene")
        );
        let mut idle = source.packet(environment, tick + 1, &[moved])?;
        assert!(idle.edits.is_empty());
        assert_eq!(
            smooth.apply(&mut renderer, &queue, idle.clone(), ms(261))?,
            0
        );
        let mut prev = pixels.clone();
        let mut changes = 0;
        for i in 1..=15 {
            assert_eq!(
                smooth.advance(&mut renderer, &queue, ms(250 + i * 250 / 15))?,
                64
            );
            render(&renderer)?;
            let next = pixels_from_target()?;
            changes += usize::from(next != prev);
            prev = next;
        }
        assert_eq!(smooth.advance(&mut renderer, &queue, ms(600))?, 0);
        assert_eq!(
            Receiver::new(environment, tick).apply(&mut renderer, &queue, &packet)?,
            0
        );
        // Verify lifetime transitions through the ordinary sparse receiver.
        assert!(source.recreate(environment, tick + 1, reused).is_err());
        let remove = source.retire(environment, tick + 1, moved.id)?;
        assert_eq!(smooth.apply(&mut renderer, &queue, remove, ms(601))?, 64);
        render(&renderer)?;
        let hidden = pixels_from_target()?;
        assert!(source.retire(environment, tick + 1, moved.id).is_err());
        assert!(source.packet(environment, tick + 1, &[moved]).is_err());
        assert!(source.recreate(environment, tick + 1, moved).is_err());
        assert!(source.recreate(environment ^ 1, tick + 1, reused).is_err());
        let create = source.recreate(environment, tick + 2, reused)?;
        assert_eq!(smooth.apply(&mut renderer, &queue, create, ms(650))?, 64);
        assert_eq!(smooth.advance(&mut renderer, &queue, ms(660))?, 0);
        assert!(source.packet(environment, tick + 2, &[moved]).is_err());
        render(&renderer)?;
        assert!(pixels_from_target()? == prev, "recreated slot differs");
        let removed_pixels = hidden
            .chunks_exact(4)
            .zip(prev.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        println!(
            "retired_pixels={removed_pixels} recreate_exact=true stale_generation_rejected=true"
        );
        idle = source.packet(environment, tick + 2, &[])?;
        // Move across the frustum and back. Compare the trimmed plan and image
        // with a full redraw to catch stale bundles in either direction.
        let mut direct = Receiver::new(environment, tick);
        for offset in [100_000., 0.] {
            packet.sequence += 1;
            packet.edits[0].2[12] = inst.matrix[12] + offset;
            direct.apply(&mut renderer, &queue, &packet)?;
            render(&renderer)?;
            let trimmed = pixels_from_target()?;
            renderer.set_culling(false);
            render(&renderer)?;
            assert!(
                trimmed == pixels_from_target()?,
                "visibility change left stale commands"
            );
            renderer.set_culling(true);
            render(&renderer)?;
        }
        renderer.update(&device, &queue, &view)?;
        attach(&mut renderer)?;
        render(&renderer)?;
        assert!(pixels_from_target()? == pixels);
        println!(
            "smooth_samples=15 visible_transitions={changes} endpoint_exact=true wrong_scene_rejected=true"
        );
        idle.sequence += 1;
        idle.camera = Some([
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ]);
        assert_eq!(
            smooth.apply(&mut renderer, &queue, idle.clone(), ms(701))?,
            64
        );
        idle.sequence += 1;
        assert_eq!(
            smooth.apply(&mut renderer, &queue, idle.clone(), ms(702))?,
            0
        );
        // Keep simulation time frozen. Move the camera by exactly 240 physical
        // pixels and verify the foremost visible object follows the color image.
        let ids = target(
            TextureFormat::R32Uint,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        let id_view = ids.create_view(&Default::default());
        let pick = |city: &CityPass| -> Result<_> {
            let mut encoder = device.create_command_encoder(&Default::default());
            let frame = {
                let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: &id_view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: Operations {
                            load: LoadOp::Clear(Color::TRANSPARENT),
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
                    ..Default::default()
                });
                city.draw_pick(&device, &mut pass)
            };
            queue.submit([encoder.finish()]);
            let data = read_color(&ids)?;
            let indices: Vec<u32> = data
                .chunks_exact(4)
                .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
                .collect();
            Ok((frame, indices))
        };
        idle.sequence += 1;
        idle.camera = Some(closeup);
        smooth.apply(&mut renderer, &queue, idle.clone(), ms(703))?;
        render(&renderer)?;
        let original = pixels_from_target()?;
        let (first, indices) = pick(&renderer)?;
        assert_eq!(first.resolve(&renderer, 0)?, None);
        assert!(first.resolve(&renderer, u32::MAX).is_err());
        let pixel = (1920..indices.len() - 1920)
            .find(|&i| {
                let col = i % 1920;
                col > 240
                    && col < 1679
                    && indices[i] != 0
                    && indices[i] != indices[i - 240]
                    && [i - 1, i + 1, i - 1920, i + 1920]
                        .iter()
                        .all(|&n| indices[n] == indices[i])
            })
            .ok_or("no stable visible pick target")?;
        let key = first
            .resolve(&renderer, indices[pixel])?
            .ok_or("missing pick key")?;
        let mut shifted = closeup;
        shifted[12] += 0.25;
        idle.sequence += 1;
        idle.camera = Some(shifted);
        assert_eq!(idle.tick, tick + 2);
        assert!(idle.edits.is_empty());
        assert_eq!(smooth.apply(&mut renderer, &queue, idle, ms(720))?, 64);
        assert_eq!(first.resolve(&renderer, 0), Err("stale pick frame"));
        render(&renderer)?;
        let translated = pixels_from_target()?;
        assert!(original != translated);
        let (second, after) = pick(&renderer)?;
        assert_eq!(
            &original[pixel * 4..pixel * 4 + 4],
            &translated[(pixel + 240) * 4..(pixel + 241) * 4]
        );
        assert_eq!(second.resolve(&renderer, after[pixel + 240])?, Some(key));
        assert_ne!(second.resolve(&renderer, after[pixel])?, Some(key));
        println!(
            "paused_tick={} shift_px=240 key={key} pick_follows_camera=true stale_rejected=true",
            tick + 2
        );
        scene::fit(&view, &renderer, &queue, [1920, 1080]);
        let mut rebuilt = CityPass::upload(&device, format, &view)?;
        attach(&mut rebuilt)?;
        rebuilt.set_command_replay(replay.then_some(&device));
        scene::fit(&view, &rebuilt, &queue, [1920, 1080]);
        assert_eq!(
            second.resolve(&rebuilt, after[pixel + 240]),
            Err("stale pick frame")
        );
        render(&rebuilt)?;
        assert!(pixels_from_target()? == pixels, "fresh snapshot differs");
        println!("snapshot_pixels_exact=true previous_pick_rejected=true");
        let pose = Pose::new([0., 0., 0.], [0., 0., 0., 1.])?;
        let id = inst.key;
        let world = World::new(
            Camera { cut: 0, pose },
            vec![Entity {
                id,
                generation: tick,
                model: batch.model,
                pose,
            }],
            1,
        )?;
        let (_, player) = channel(Snapshot {
            at: Duration::ZERO,
            tick,
            value: world,
        });
        let frame = player.frame(Duration::ZERO, Duration::ZERO);
        let scales = std::collections::BTreeMap::from([(id, 1.)]);
        let written = renderer.apply_frame(&queue, &frame, tick, &scales)?;
        assert_eq!(written, 64);
        render(&renderer)?;
        let moved = pixels_from_target()?;
        let changed = pixels
            .chunks_exact(4)
            .zip(moved.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert!(changed > 0, "no visible movement");
        view.batches[0].indices.push(u32::MAX);
        assert!(renderer.update(&device, &queue, &view).is_err());
        view.batches[0].indices.pop();
        render(&renderer)?;
        assert!(
            pixels_from_target()? == moved,
            "failed update changed image"
        );
        let restored = renderer.update(&device, &queue, &view)?;
        attach(&mut renderer)?;
        assert_eq!((restored.geometry_bytes, restored.transform_bytes), (0, 64));
        render(&renderer)?;
        assert!(pixels_from_target()? == pixels, "restored image differs");
        let center = view.terrain.len() / 2;
        let height = view.terrain[center][2];
        view.terrain[center][2] += 50.;
        let terrain = renderer.update(&device, &queue, &view)?;
        attach(&mut renderer)?;
        assert_eq!((terrain.geometry_bytes, terrain.transform_bytes), (12, 0));
        render(&renderer)?;
        view.terrain[center][2] = height;
        renderer.update(&device, &queue, &view)?;
        attach(&mut renderer)?;
        render(&renderer)?;
        assert!(pixels_from_target()? == pixels, "restored terrain differs");
        println!(
            "reused={} pose_bytes={written} terrain_bytes=12 changed_pixels={changed} rollback_ok=true restored_identical=true",
            restored.reused_meshes
        );
    }
    if !pixels.chunks_exact(4).any(|p| p[0] > 120) {
        return Err("no building pixels".into());
    }
    write_png(out, filtered_output.as_deref().unwrap_or(&pixels))
}
fn write_png(out: &std::ffi::OsStr, bytes: &[u8]) -> Result<()> {
    let mut png = png::Encoder::new(File::create_new(out)?, 1920, 1080);
    png.set_color(png::ColorType::Rgba);
    let mut writer = png.write_header()?;
    writer.write_image_data(bytes)?;
    writer.finish()?;
    Ok(())
}

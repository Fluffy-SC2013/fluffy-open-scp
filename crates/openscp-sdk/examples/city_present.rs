//! Bounded native presentation benchmark. Never attaches to the game.
#[cfg(windows)]
#[path = "support/follow.rs"]
mod follow;
#[cfg(windows)]
#[path = "support/display_windows.rs"]
mod host;
#[cfg(windows)]
#[path = "support/inspect.rs"]
mod inspect;
#[cfg(windows)]
#[path = "support/live_scene.rs"]
mod live_scene;
#[cfg(windows)]
#[path = "support/pixel.rs"]
mod pixel;
#[cfg(windows)]
#[path = "support/scene.rs"]
mod scene;
#[cfg(windows)]
#[path = "support/sessions.rs"]
mod sessions;
#[cfg(windows)]
#[path = "support/traffic.rs"]
mod traffic;
#[cfg(windows)]
#[path = "support/vulkan_8k.rs"]
mod vulkan_8k;
#[cfg(windows)]
#[path = "support/window.rs"]
mod window;
#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only");
    std::process::exit(1)
}
#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use openscp_sdk::native_render::{
        CityPass,
        presentation::{Failure, Frame, Presenter},
        wgpu::*,
    };
    use std::time::{Duration, Instant};
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|s| s == "--scene73") {
        return live_scene::run(&args[1..]);
    }
    let extras = scene::extra_packages(&mut args)?;
    if let Some(mode) = args
        .first()
        .filter(|s| *s == "--vulkan-8k" || *s == "--vulkan-stock")
    {
        return inspect::vulkan(&args[1..], &extras, mode == "--vulkan-stock");
    }
    if args.first().is_some_and(|s| s == "--inspect") {
        return inspect::run(&args[1..], &extras);
    }
    let roads = scene::road_option(&mut args);
    let benchmark = if args.first().is_some_and(|s| s == "--benchmark") {
        let (w, h) = args
            .get(1)
            .and_then(|s| s.to_str())
            .and_then(|s| s.split_once('x'))
            .ok_or("expected WIDTHxHEIGHT")?;
        let size = [w.parse::<i32>()?, h.parse::<i32>()?];
        if !size.iter().all(|n| (1..=8192).contains(n)) {
            return Err("unsupported client size".into());
        }
        args.drain(..2);
        Some(size)
    } else {
        None
    };
    if let [mode, egb, map, data] = args.as_slice() {
        if mode == "bindings" {
            let (view, env, tick) = scene::load(egb, map, data, &extras)?;
            let mut rows: Vec<_> = view
                .batches
                .iter()
                .flat_map(|b| b.instances.iter())
                .filter(|i| i.key >> 32 != 0)
                .collect();
            rows.sort_unstable_by_key(|i| i.key as u32);
            let units: Vec<_> = rows
                .into_iter()
                .take(128)
                .map(|i| {
                    let m = i.binding.model;
                    serde_json::json!([
                        i.key,
                        i.binding.root.instance,
                        m.type_id,
                        m.group,
                        m.instance,
                        i.matrix
                    ])
                })
                .collect();
            println!(
                "{}",
                serde_json::json!({"environment":env,"tick":tick,"units":units})
            );
            return Ok(());
        }
    }
    let fxaa = args.last().is_some_and(|s| s == "--fxaa");
    if fxaa {
        args.pop();
    }
    let replay = args.last().is_some_and(|s| s == "--replay");
    if replay {
        args.pop();
    }
    let smooth = args.last().is_some_and(|s| s == "--smooth");
    if smooth {
        args.pop();
    }
    let traffic = if args.len() >= 2 && args[args.len() - 2] == "--traffic" {
        let path = args.pop().unwrap();
        args.pop();
        Some(path)
    } else {
        None
    };
    let exercise = args.last().is_some_and(|s| s == "--exercise");
    let follow = args.last().is_some_and(|s| s == "--follow");
    let catalog = if args.len() >= 2 && args[args.len() - 2] == "--sessions" {
        let path = args.pop().unwrap();
        args.pop();
        Some(sessions::catalog(&path)?)
    } else {
        None
    };
    let framed = catalog.is_some();
    // Explicit benchmark-only track: a new static snapshot may have replaced
    // the source save. Never apply saved unit edits across that boundary.
    let track = args.last().is_some_and(|s| s == "--benchmark-track");
    if track && (benchmark.is_none() || smooth) {
        return Err("track requires --benchmark and direct packets".into());
    }
    let mut track_base = None;
    let live = track || args.last().is_some_and(|s| s == "--live-traffic");
    let stream = live || framed || args.last().is_some_and(|s| s == "--stream");
    if smooth && !stream {
        return Err("--smooth requires --stream or --sessions".into());
    }
    if !framed && (exercise || follow || stream) {
        args.pop();
    }
    let [api, egb, map, data, seconds] = args.as_slice() else {
        return Err(
            "city_present [--extra-package FILE] [--roads] [--benchmark WIDTHxHEIGHT] dx12|vulkan CITY.egb|SLOT_DIR MAP.package SimCityData SECONDS [--traffic replay.json|--exercise|--follow|--live-traffic|--benchmark-track|--stream [--smooth]|--sessions FILE [--smooth]] [--replay] [--fxaa]".into(),
        );
    };
    let seconds = seconds.to_str().ok_or("invalid duration")?.parse::<u64>()?;
    if !(1..=120).contains(&seconds) {
        return Err("duration must be 1..120".into());
    }
    if exercise && seconds < 5 {
        return Err("exercise requires at least five seconds".into());
    }
    let mut desc = InstanceDescriptor::new_without_display_handle();
    desc.backends = match api.to_str() {
        Some("dx12") => Backends::DX12,
        Some("vulkan") => Backends::VULKAN,
        _ => return Err("unknown API".into()),
    };
    if roads && (follow || framed) {
        return Err("--roads requires a fixed city snapshot".into());
    }
    let (mut view, env, mut tick, updates, layer) = if follow {
        let (initial, updates) = follow::start(egb, map, data, &extras)?;
        (
            initial.scene,
            initial.header.environment,
            u64::from(initial.header.ticks),
            Some(updates),
            None,
        )
    } else {
        let (view, env, tick, layer) = scene::load_layers(egb, map, data, &extras, roads)?;
        (view, env, tick, None, layer)
    };
    if traffic.is_some() && (follow || stream || exercise) {
        return Err("traffic replay requires a fixed city".into());
    }
    let window = window::Window::new(benchmark)?;
    let gpu = Instance::new(desc);
    let surface = window.surface(&gpu)?;
    let adapter = pollster::block_on(gpu.request_adapter(&RequestAdapterOptions {
        power_preference: PowerPreference::HighPerformance,
        compatible_surface: Some(&surface),
        ..Default::default()
    }))?;
    let info = adapter.get_info();
    eprintln!(
        "env={env:08X} tick={tick} adapter={} backend={:?}",
        info.name, info.backend
    );
    if info.device_type == DeviceType::Cpu {
        return Err("software adapter".into());
    }
    let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor::default()))?;
    let make = |surface| {
        Presenter::new(surface, &adapter)
            .map(|mut p| {
                p.set_fxaa(fxaa);
                p
            })
            .map_err(|e| format!("{e:?}"))
    };
    let mut presenter = make(surface)?;
    let mut city = CityPass::upload(&device, presenter.format(), &view)?;
    if let Some(layer) = &layer {
        city.set_roads(&device, &queue, &layer.0)?;
        city.set_embedded_colors(&device, &queue, &layer.1)?;
    }
    city.set_command_replay(replay.then_some(&device));
    use openscp_sdk::native_render::stream::{Receiver, SmoothReceiver};
    type Recording = (
        u32,
        Vec<(Vec<[f32; 3]>, Vec<u32>)>,
        Vec<(Option<[f32; 3]>, Vec<(usize, [f32; 16])>)>,
    );
    let mut traffic_index = None;
    let recording = if let Some(path) = traffic {
        use std::io::Read;
        let (environment, meshes, frames): Recording = serde_json::from_reader(
            std::io::BufReader::new(std::fs::File::open(path)?.take(128 << 20)),
        )?;
        if environment != env || frames.is_empty() || meshes.is_empty() {
            return Err("traffic scene mismatch or empty recording".into());
        }
        city.set_actor_meshes(&device, &meshes)?;
        eprintln!(
            "traffic meshes={} frames={} first_draws={}",
            meshes.len(),
            frames.len(),
            frames[0].1.len()
        );
        Some(frames)
    } else {
        None
    };
    let mesh_count = if live {
        let meshes = traffic::library(&mut std::io::stdin().lock(), env)?;
        city.set_actor_meshes(&device, &meshes)?;
        eprintln!("live traffic meshes={}", meshes.len());
        meshes.len()
    } else {
        0
    };
    let mut placements = 0u64;
    let mut cursor = sessions::Cursor::default();
    let mut motion = SmoothReceiver::new(env, tick);
    let mut receiver = Receiver::new(env, tick);
    let mut accepted = 0u64;
    let mut rejected = 0u64;
    let mut written = 0u64;
    let mut input = stream.then(|| {
        if let Some((model, i)) = view
            .batches
            .iter()
            .flat_map(|b| b.instances.iter().map(move |i| (b.model, i)))
            .next()
        {
            eprintln!(
                "binding key={} tgi={},{},{} matrix={:?}",
                i.key, model.type_id, model.group, model.instance, i.matrix
            );
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut r = std::io::stdin().lock();
            loop {
                let result = sessions::read(&mut r, framed).and_then(|item| {
                    let Some((generation, slot, p)) = item else {
                        return Ok(None);
                    };
                    let actors = if live {
                        Some(traffic::placements(&mut r, &p, mesh_count)?)
                    } else {
                        None
                    };
                    Ok(Some((generation, slot, p, actors)))
                });
                let done = !matches!(result, Ok(Some(_)));
                if tx.send(result).is_err() || done {
                    break;
                }
            }
        });
        rx
    });
    window.show();
    let sample = || host::sample(std::process::id(), window.handle()).map(|v| v.0);
    let mut snapshot = sample()?;
    let start = Instant::now();
    let mut next = start;
    let mut controls = window::Controls::default();
    let mut last = start;
    let mut playback = Duration::ZERO;
    let mut external = None;
    let mut base = [0.; 16];
    let mut size = [0; 2];
    let mut lost = 0;
    let mut pickable = false;
    let mut shown = 0u64;
    let mut geometry = 0u64;
    let mut interpolated = 0u64;
    let mut pending_motion = false;
    let mut rates = (start, 0u64, 0u64);
    let mut segment = 0;
    let mut step = 0;
    let mut suspended = false;
    let mut resized = false;
    let mut resumed = false;
    let suffix = if benchmark.is_some() {
        ",geometry,sequence,qpc"
    } else {
        ""
    };
    println!(
        "segment,elapsed_us,width,height,foreground,acquire_us,encode_submit_us,present_us,configure,tick{suffix}"
    );
    while start.elapsed() < Duration::from_secs(seconds) {
        if exercise && step < 3 && start.elapsed().as_secs() > u64::from(step) {
            step += 1;
            window.exercise(step)?;
            next = Instant::now();
        }
        let paused = controls.paused;
        let Some(client) = window.poll(&mut controls)? else {
            break;
        };
        let instant = Instant::now();
        if !paused {
            playback += instant - last;
        }
        last = instant;
        if paused != controls.paused {
            eprintln!("paused={} tick={tick}", controls.paused);
        }
        // Resolve the last presented view before consuming another simulation update.
        if let Some([x, y]) = controls.click.take()
            && client == size
            && x < size[0]
            && y < size[1]
            && pickable
            && !snapshot.minimized
        {
            let key = pixel::pick(&device, &queue, &city, size, [x, y])?;
            eprintln!("pick tick={tick} x={x} y={y} key={key:?}");
        }
        pickable = false;
        let mut change = client != size;
        if change || Instant::now() >= next {
            let current = sample()?;
            change |= snapshot != current;
            snapshot = current;
            next = Instant::now() + Duration::from_millis(500);
        }
        let mut replaced = false;
        if !controls.paused
            && let Some(rx) = &updates
        {
            match rx.frames.try_recv() {
                Ok(update) => {
                    let next_tick = update.header.ticks;
                    if update.scene.batches.is_empty() {
                        eprintln!("tick={next_tick} rejected: no model batches");
                    } else {
                        match city.update(&device, &queue, &update.scene) {
                            Ok(changes) => {
                                eprintln!(
                                    "delta tick={next_tick} reused={} geometry_bytes={} transform_bytes={}",
                                    changes.reused_meshes,
                                    changes.geometry_bytes,
                                    changes.transform_bytes
                                );
                                view = update.scene;
                                tick = u64::from(next_tick);
                                replaced = true;
                                change = true;
                                eprintln!(
                                    "snapshot tick={tick} saved_ms={} draws={} unresolved={}",
                                    update.file.saved_unix_ms,
                                    city.draw_count(),
                                    view.unresolved.len()
                                );
                            }
                            Err(e) => eprintln!("tick={next_tick} upload rejected: {e}"),
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    return Err("snapshot worker stopped".into());
                }
            }
        }
        let now = playback;
        if !controls.paused
            && let Some(rx) = &input
        {
            use std::sync::mpsc::TryRecvError;
            match rx.try_recv() {
                Ok(Ok(Some((generation, slot, p, actors)))) => 'packet: {
                    if framed {
                        use sessions::Action;
                        match cursor.route(generation, slot, p.sequence) {
                            Action::Reject(reason) => {
                                rejected += 1;
                                eprintln!(
                                    "rejected generation={generation} seq={} {reason}",
                                    p.sequence
                                );
                                break 'packet;
                            }
                            Action::Replace => {
                                let paths = if slot == 0 {
                                    Some((egb, map, data, extras.as_slice()))
                                } else {
                                    catalog
                                        .as_ref()
                                        .and_then(|rows| rows.get((slot - 1) as usize))
                                        .map(|entry| {
                                            (
                                                &entry.egb,
                                                &entry.map,
                                                &entry.data,
                                                entry.extras.as_slice(),
                                            )
                                        })
                                };
                                let rebuilt = paths
                                    .ok_or_else(|| "unknown snapshot".into())
                                    .and_then(|(file, map, data, extras)| {
                                        let (next, environment, base_tick) =
                                            scene::load(file, map, data, extras)?;
                                        if (environment, base_tick) != (p.environment, p.base_tick)
                                        {
                                            return Err("wrong scene".into());
                                        }
                                        let mut pass =
                                            CityPass::upload(&device, presenter.format(), &next)?;
                                        pass.set_command_replay(replay.then_some(&device));
                                        let mut direct = Receiver::new(environment, base_tick);
                                        let mut interpolated =
                                            SmoothReceiver::new(environment, base_tick);
                                        let bytes = if smooth {
                                            interpolated.apply(&mut pass, &queue, p.clone(), now)?
                                        } else {
                                            direct.apply(&mut pass, &queue, &p)?
                                        };
                                        Ok::<_, Box<dyn std::error::Error>>((
                                            next,
                                            pass,
                                            direct,
                                            interpolated,
                                            bytes,
                                        ))
                                    });
                                match rebuilt {
                                    Ok((next, pass, direct, interpolated, bytes)) => {
                                        view = next;
                                        city = pass;
                                        receiver = direct;
                                        motion = interpolated;
                                        external = p.camera;
                                        controls = window::Controls::default();
                                        tick = p.tick;
                                        written += bytes;
                                        pending_motion = false;
                                        cursor.accepted(0);
                                        accepted += 1;
                                        replaced = true;
                                        change = true;
                                        eprintln!(
                                            "snapshot generation={generation} slot={slot} env={:08X} tick={tick} models={} unresolved={}",
                                            p.environment,
                                            view.batches.len(),
                                            view.unresolved.len()
                                        );
                                    }
                                    Err(e) => {
                                        rejected += 1;
                                        eprintln!("snapshot generation={generation} rejected: {e}");
                                    }
                                }
                                break 'packet;
                            }
                            Action::Apply => {}
                        }
                    }
                    if track {
                        if !p.edits.is_empty() || p.environment != env || p.sequence != accepted {
                            return Err("invalid benchmark camera track".into());
                        }
                        if track_base.is_none() {
                            eprintln!("camera track base={} static scene tick={tick}", p.base_tick);
                            receiver = Receiver::new(env, p.base_tick);
                            track_base = Some(p.base_tick);
                        }
                    }
                    let (seq, new_tick, camera) = (p.sequence, p.tick, p.camera);
                    match if smooth {
                        motion.apply(&mut city, &queue, p, now)
                    } else {
                        receiver.apply(&mut city, &queue, &p)
                    } {
                        Ok(bytes) => {
                            if let Some(frame) = actors {
                                city.set_actors(&queue, &frame)?;
                                placements += frame.len() as u64;
                            }
                            if let Some(matrix) = camera
                                && external != Some(matrix)
                            {
                                external = Some(matrix);
                                controls.changed = true;
                            }
                            if framed {
                                cursor.accepted(seq);
                            }
                            tick = new_tick;
                            accepted += 1;
                            written += bytes;
                        }
                        Err(e) => {
                            rejected += 1;
                            if framed {
                                cursor.frozen = true;
                            }
                            if rejected <= 5 || framed {
                                eprintln!("rejected seq={seq} {e}")
                            }
                        }
                    }
                }
                Ok(Ok(None)) => input = None,
                Ok(Err(e)) => return Err(e.into()),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => return Err("stream worker stopped".into()),
            }
        }
        if smooth && !controls.paused && !cursor.frozen {
            let bytes = motion.advance(&mut city, &queue, now)?;
            pending_motion |= bytes != 0;
            written += bytes;
        }
        if change {
            segment += 1;
            eprintln!("segment={segment} size={client:?} route={snapshot:?}");
            controls.changed |= client != size || replaced;
            size = client;
        }
        if let Some(frames) = &recording {
            let index = (playback.as_millis() / 50) as usize % frames.len();
            if traffic_index != Some(index) || change {
                let (focus, actors) = &frames[index];
                city.set_actors(&queue, actors)?;
                traffic_index = Some(index);
                if let Some(point) = focus
                    && !size.contains(&0)
                {
                    external = Some(scene::actor_camera(*point, size));
                    controls.changed = true;
                }
            }
        }
        if controls.changed && !size.contains(&0) {
            if external.is_none() && (change || base == [0.; 16]) {
                base = scene::fit_matrix(&view, size);
            }
            city.set_camera(&queue, &controls.camera(external.unwrap_or(base), size));
            controls.changed = false;
        }
        let before = presenter.geometry_frames();
        match presenter.render(&device, &queue, &city, size, &snapshot) {
            Ok(Frame::Presented(t)) => {
                pickable = true;
                shown += 1;
                let drew = presenter.geometry_frames() != before;
                geometry += u64::from(drew);
                interpolated += u64::from(drew && pending_motion);
                pending_motion = false;
                let elapsed = rates.0.elapsed().as_secs_f64();
                if elapsed >= 0.5 {
                    window.rates(
                        (geometry - rates.1) as f64 / elapsed,
                        (shown - rates.2) as f64 / elapsed,
                        fxaa,
                    );
                    rates = (Instant::now(), geometry, shown);
                }
                resized |= step == 1 && t.reconfigured;
                resumed |= step == 3 && suspended && t.reconfigured;
                let extra = if benchmark.is_some() {
                    let mut stamp = 0i64;
                    #[link(name = "kernel32")]
                    unsafe extern "system" {
                        fn QueryPerformanceCounter(value: *mut i64) -> i32;
                    }
                    // SAFETY: the kernel receives a valid writable 64-bit counter.
                    if unsafe { QueryPerformanceCounter(&mut stamp) } == 0 {
                        return Err("QPC unavailable".into());
                    }
                    format!(",{},{},{stamp}", u8::from(drew), accepted)
                } else {
                    String::new()
                };
                println!(
                    "{segment},{},{},{},{},{},{},{},{},{tick}{extra}",
                    start.elapsed().as_micros(),
                    size[0],
                    size[1],
                    snapshot.foreground,
                    t.acquire.as_micros(),
                    t.encode_submit.as_micros(),
                    t.present.as_micros(),
                    t.reconfigured
                );
                if follow && !snapshot.foreground {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            Ok(Frame::Skipped(reason)) => {
                suspended |= step == 2
                    && reason == openscp_sdk::native_render::presentation::Skip::Suspended;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(Failure::RecreateSurface) if lost < 3 => {
                lost += 1;
                let old = presenter.format();
                drop(presenter);
                presenter = make(window.surface(&gpu)?)?;
                if old != presenter.format() {
                    if stream || recording.is_some() {
                        return Err("surface format changed, restart stream".into());
                    }
                    city = CityPass::upload(&device, presenter.format(), &view)?;
                    if let Some(layer) = &layer {
                        city.set_roads(&device, &queue, &layer.0)?;
                        city.set_embedded_colors(&device, &queue, &layer.1)?;
                    }
                    city.set_command_replay(replay.then_some(&device));
                }
                size = [0; 2];
            }
            Err(e) => return Err(format!("{e:?}").into()),
        }
    }
    eprintln!(
        "geometry={geometry} motion_draws={interpolated} cached={} fxaa={fxaa}",
        shown - geometry
    );
    eprintln!("presented={shown} surface_losses={lost} segments={segment}");
    if stream {
        if live {
            eprintln!("traffic placements={placements}");
        }
        eprintln!("accepted={accepted} rejected={rejected} gpu_bytes={written} tick={tick}");
        if cursor.frozen {
            return Err("stream ended without a valid replacement snapshot".into());
        }
        if accepted == 0 {
            return Err("no valid stream packets".into());
        }
    }
    if exercise && !(resized && suspended && resumed) {
        return Err("missing resize, suspend or restore transition".into());
    }
    if shown == 0 {
        return Err("no frame presented".into());
    }
    Ok(())
}

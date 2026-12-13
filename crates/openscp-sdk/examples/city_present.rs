//! Bounded native presentation benchmark. Never attaches to the game.
#[cfg(windows)]
#[path = "support/follow.rs"]
mod follow;
#[cfg(windows)]
#[path = "support/display_windows.rs"]
mod host;
#[cfg(windows)]
#[path = "support/scene.rs"]
mod scene;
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
    let exercise = args.last().is_some_and(|s| s == "--exercise");
    let follow = args.last().is_some_and(|s| s == "--follow");
    if exercise || follow {
        args.pop();
    }
    let [api, egb, map, data, seconds] = args.as_slice() else {
        return Err(
            "city_present dx12|vulkan CITY.egb|SLOT_DIR MAP.package SimCityData SECONDS [--exercise|--follow]".into(),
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
    let (mut view, env, mut tick, updates) = if follow {
        let (initial, updates) = follow::start(egb, map, data)?;
        (
            initial.scene,
            initial.header.environment,
            u64::from(initial.header.ticks),
            Some(updates),
        )
    } else {
        let (view, env, tick) = scene::load(egb, map, data)?;
        (view, env, tick, None)
    };
    let window = window::Window::new()?;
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
    let make = |surface| Presenter::new(surface, &adapter).map_err(|e| format!("{e:?}"));
    let mut presenter = make(surface)?;
    let mut city = CityPass::upload(&device, presenter.format(), &view)?;
    window.show();
    let sample = || host::sample(std::process::id(), window.handle()).map(|v| v.0);
    let mut snapshot = sample()?;
    let start = Instant::now();
    let mut next = start;
    let mut size = [0; 2];
    let mut lost = 0;
    let mut shown = 0;
    let mut segment = 0;
    let mut step = 0;
    let mut suspended = false;
    let mut resized = false;
    let mut resumed = false;
    println!(
        "segment,elapsed_us,width,height,foreground,acquire_us,encode_submit_us,present_us,configure,tick"
    );
    while start.elapsed() < Duration::from_secs(seconds) {
        if exercise && step < 3 && start.elapsed().as_secs() > u64::from(step) {
            step += 1;
            window.exercise(step)?;
            next = Instant::now();
        }
        let Some(client) = window.poll()? else { break };
        let mut change = client != size;
        if change || Instant::now() >= next {
            let current = sample()?;
            change |= snapshot != current;
            snapshot = current;
            next = Instant::now() + Duration::from_millis(500);
        }
        let mut replaced = false;
        if let Some(rx) = &updates {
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
        if change {
            segment += 1;
            eprintln!("segment={segment} size={client:?} route={snapshot:?}");
            if client != size || replaced {
                scene::fit(&view, &city, &queue, client);
            }
            size = client;
        }
        match presenter.render(&device, &queue, &city, size, &snapshot) {
            Ok(Frame::Presented(t)) => {
                shown += 1;
                resized |= step == 1 && t.reconfigured;
                resumed |= step == 3 && suspended && t.reconfigured;
                println!(
                    "{segment},{},{},{},{},{},{},{},{},{tick}",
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
                    city = CityPass::upload(&device, presenter.format(), &view)?;
                }
                size = [0; 2];
            }
            Err(e) => return Err(format!("{e:?}").into()),
        }
    }
    eprintln!("presented={shown} surface_losses={lost} segments={segment}");
    if exercise && !(resized && suspended && resumed) {
        return Err("missing resize, suspend or restore transition".into());
    }
    if shown == 0 {
        return Err("no frame presented".into());
    }
    Ok(())
}

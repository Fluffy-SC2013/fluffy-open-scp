//! Paired, local-only SDK consumer. The validation stream is observational.
use openscp_sdk::{extensions::*, launch::*};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    io::{self, Write},
    os::windows::io::{AsRawHandle, FromRawHandle},
    path::Path,
    sync::{
        Mutex, Once,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND},
    System::Pipes::*,
};

pub const GAME: &str = "2b0aff527baa3aa536aca6c68332c208d1dbd904695f0f985d17d56b128d48ab";
pub const READ: &str = "map.catalog";
pub const EVENT: &str = "map.observe";
pub const CHECK: &str = "pilot.fallback";
pub const CHANNEL: &str = "OPENSCP_PILOT_OWNER";
pub const LIVE: &str =
    r"D:\ea-games\simcity_offline\SimCity：Cites of Tomorrow\SimCity\SimCity.exe";
pub type Any<T> = Result<T, Box<dyn std::error::Error>>;
pub fn hash(path: &Path) -> io::Result<String> {
    Ok(format!("{:x}", Sha256::digest(fs::read(path)?)))
}
pub fn observe(path: &Path, pid: u32) -> Any<process::GameProcess> {
    Ok(process::ProcessScanner::for_executable(path)?
        .scan()?
        .processes
        .into_iter()
        .find(|p| p.pid == pid)
        .ok_or("process identity unavailable")?)
}

pub fn profile(path: &Path, fixture: bool) -> Any<(RuntimeFacts, Vec<CapabilityOffer>)> {
    let build = hash(path)?;
    if !fixture && build != GAME {
        return Err("unsupported build".into());
    }
    let revision = if fixture {
        build.clone()
    } else {
        hash(&path.with_file_name("d3d9.dll"))?
    };
    let mut evidence = RuntimeEvidence {
        execution_os: Some("windows".into()),
        process_arch: Some(Architecture::X86),
        build: Some(build),
        graphics: Some(if fixture { "fixture" } else { "system-d3d9" }.into()),
        interfaces: [("pilot".into(), 1)].into(),
        ..Default::default()
    };
    for id in [READ, EVENT, CHECK] {
        evidence.set_adapter_revision(id, &revision);
    }
    let plan = LaunchPlan::selected(path, Target::MainMenu, Options::default())?;
    let facts = LaunchIntent::from(&plan).inspect(evidence);
    if facts.image_arch != Some(Architecture::X86) {
        return Err("not x86".into());
    }
    let offers = [READ, EVENT, CHECK]
        .into_iter()
        .map(|id| CapabilityOffer {
            id: id.into(),
            authorized: true,
            verified_for: Some(facts.clone()),
            interfaces: [("pilot".into(), 1..=1)].into(),
            ..Default::default()
        })
        .collect();
    Ok((facts, offers))
}

fn name(pid: u32) -> String {
    format!(r"\\.\pipe\openscp-pilot-{pid}")
}
pub fn listen() -> io::Result<File> {
    let path: Vec<_> = name(std::process::id()).encode_utf16().chain([0]).collect();
    // SAFETY: NUL-terminated name, no borrowed OVERLAPPED state, own the handle.
    unsafe {
        let h = CreateNamedPipeW(
            path.as_ptr(),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            65536,
            0,
            std::ptr::null(),
        );
        if h == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_handle(h))
    }
}
pub fn peer(pipe: &File, client: bool) -> io::Result<u32> {
    let mut id = 0;
    // SAFETY: pipe remains open and id is writable throughout the query.
    let ok = unsafe {
        if client {
            GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut id)
        } else {
            GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut id)
        }
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(id)
    }
}

#[derive(Serialize, Deserialize)]
pub struct Sample {
    pub report: RuntimeReport,
    pub tick: u64,
    pub generation: u32,
    pub environment: u32,
    pub maps: usize,
    pub listed: bool,
    pub subscribers: Vec<String>,
    pub fallback_ok: bool,
}

static MAPS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static CURRENT: AtomicU64 = AtomicU64::new(0);
static START: Once = Once::new();

/// Catalog is populated once, at the end of existing map discovery.
#[unsafe(no_mangle)]
pub extern "C" fn pilot_map(id: u32) {
    if let Ok(mut maps) = MAPS.lock() {
        maps.push(id)
    }
}
/// No callbacks or filesystem work on the terrain thread.
#[unsafe(no_mangle)]
pub extern "C" fn pilot_terrain(id: u32) {
    let _ = CURRENT.fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| {
        Some(((v >> 32).wrapping_add(1) << 32) | u64::from(id))
    });
}
#[unsafe(no_mangle)]
pub extern "C" fn pilot_start() {
    let _ = std::panic::catch_unwind(|| {
        START.call_once(|| {
            if env::var_os(SESSION_KEY).is_some() && env::var_os(CHANNEL).is_some() {
                let _ = std::thread::Builder::new()
                    .name("OpenSCP receipt".into())
                    .spawn(|| {
                        let _ = stream(false);
                    });
            }
        })
    });
}

fn observers(scope: &str, end: Instant) -> Any<ModDispatcher<u32>> {
    let req = ["pilot.first", "pilot.second"].map(|owner| CapabilityRequest {
        owner: owner.into(),
        id: EVENT.into(),
        min_major: 1,
        max_major: 1,
        mode: CapabilityMode::Event,
        required: true,
        scope: scope.into(),
        order: 0,
    });
    let provider = CapabilityProvider {
        provider: "openscp.r11".into(),
        id: EVENT.into(),
        major: 1,
        mode: CapabilityMode::Event,
        authorized: true,
        requires: Default::default(),
        conflicts: Default::default(),
    };
    let events = ModDispatcher::open(scope, &req, &[provider], end)
        .1
        .ok_or("admission")?;
    for r in req {
        events
            .register(EVENT, &r.owner, Callback::Event(Box::new(|_| Ok(()))))
            .map_err(|_| "registration")?;
    }
    Ok(events)
}

pub fn stream(fixture: bool) -> Any<()> {
    let owner: u32 = env::var(CHANNEL)?.parse()?;
    let mut pipe = File::options().write(true).open(name(owner))?;
    if peer(&pipe, false)? != owner {
        return Err("wrong receiver".into());
    }
    let exe = env::current_exe()?;
    let process = observe(&exe, std::process::id())?;
    let (facts, offers) = profile(&exe, fixture)?;
    let end = Instant::now() + Duration::from_secs(4 * 3600);
    let mut adapter =
        CooperativeRuntime::<u64, bool>::bind(&env::var(SESSION_KEY)?, &facts, &offers, end)
            .ok_or("session")?;
    let maps = MAPS.lock().map_err(|_| "map list")?.clone();
    let mut scope = String::new();
    let mut events = None::<ModDispatcher<u32>>;
    let mut age = 0;
    for tick in 1u64.. {
        if fixture && tick == 4 {
            pilot_terrain(42)
        }
        if fixture && tick == 7 {
            pilot_terrain(0)
        }
        let state = CURRENT.load(Ordering::Acquire);
        let generation = (state >> 32) as u32;
        let environment = state as u32;
        if !adapter.active(READ) {
            break;
        }
        let listed = adapter.call(
            READ,
            state,
            |_| Ok::<_, ()>(true),
            || environment != 0 && maps.contains(&environment),
        );
        // Isolated canary. No simulated faults run in the map or graphics path.
        let fallback_ok = adapter.call(
            CHECK,
            0,
            |_| if tick == 3 { Err(()) } else { Ok(true) },
            || true,
        );
        let next = generation.to_string();
        if scope != next {
            if let Some(old) = events.take() {
                old.disconnect();
            }
            scope = next;
            events = Some(observers(&scope, end)?);
            age = 0;
        }
        age += 1;
        let d = events.as_ref().ok_or("observer")?;
        if age == 3 {
            d.unload("pilot.second").map_err(|_| "unload")?;
        }
        let subscribers = d
            .dispatch(&scope, EVENT, &environment, |id| adapter.active(id))
            .map_err(|_| "dispatch")?
            .invoked;
        let row = Sample {
            report: adapter.report(process.clone()),
            tick,
            generation,
            environment,
            maps: maps.len(),
            listed,
            subscribers,
            fallback_ok,
        };
        let data = serde_json::to_vec(&row)?;
        if pipe.write(&data).ok() != Some(data.len()) {
            break;
        }
        if fixture && tick == 9 {
            std::thread::sleep(Duration::from_millis(300));
            break;
        }
        std::thread::sleep(Duration::from_millis(if fixture { 60 } else { 1000 }));
    }
    if let Some(d) = events {
        d.disconnect();
    }
    adapter.disconnect();
    Ok(())
}

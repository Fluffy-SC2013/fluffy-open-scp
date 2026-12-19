use openscp_pilot::*;
use openscp_sdk::launch::*;
use std::{
    env,
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::io::AsRawHandle,
    path::Path,
    time::{Duration, Instant, SystemTime},
};
use windows_sys::Win32::System::Pipes::ConnectNamedPipe;

fn connected(pipe: &File) -> io::Result<bool> {
    // SAFETY: synchronous pipe, handle is borrowed for this call.
    if unsafe { ConnectNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut()) } != 0 {
        return Ok(true);
    }
    let err = io::Error::last_os_error();
    match err.raw_os_error() {
        Some(535) => Ok(true),
        Some(536) => Ok(false),
        _ => Err(err),
    }
}
fn run(mode: &str) -> Any<()> {
    if mode == "--fixture-child" {
        pilot_map(42);
        return stream(true);
    }
    let fixture = mode == "--self-test";
    let ordinary = matches!(mode, "--ordinary" | "--ordinary-preflight");
    if !matches!(
        mode,
        "" | "--ordinary" | "--ordinary-preflight" | "--preflight" | "--self-test"
    ) {
        return Err("invalid mode".into());
    }
    let me = env::current_exe()?;
    let base = me.parent().unwrap();
    let exe = if fixture {
        me.clone()
    } else {
        base.join("SimCity").join("SimCity.exe")
    };
    let (facts, offers) = profile(&exe, fixture)?;
    let intent = if fixture {
        LaunchIntent::new(me.clone(), base.into(), vec!["--fixture-child".into()])?
    } else {
        if base != Path::new(env!("OPENSCP_LAB"))
            || base.canonicalize()?
                == Path::new(LIVE)
                    .parent()
                    .unwrap()
                    .parent()
                    .unwrap()
                    .canonicalize()?
            || hash(&exe.with_file_name("d3d9.dll"))? != env!("PILOT_DLL_SHA256")
        {
            return Err("隔离目录或组件不匹配 / Pilot path or DLL mismatch".into());
        }
        for dir in ["SimCity", "SimCityData", "SimCityUserData"] {
            let path = base.join(dir);
            if !path.is_dir() || path.canonicalize()? != base.canonicalize()?.join(dir) {
                return Err("隔离目录异常 / Invalid isolated directory".into());
            }
        }
        for path in [&exe, Path::new(LIVE)] {
            process::ProcessScanner::for_executable(path)?.ensure_stopped()?;
        }
        LaunchIntent::from(&LaunchPlan::direct(
            &exe,
            Target::MainMenu,
            Options {
                no_updates: true,
                user_id: None,
            },
        )?)
    };
    if env::var_os(CHANNEL).is_some() || env::var_os(SESSION_KEY).is_some() {
        return Err("已有会话 / Existing session".into());
    }
    let logs = base.join(if fixture { "fixtures" } else { "receipts" });
    fs::create_dir_all(&logs)?;
    let mut vars = std::collections::BTreeMap::new();
    if !ordinary {
        vars.insert(CHANNEL.into(), std::process::id().to_string().into());
    }
    for k in ["TMP", "TEMP"] {
        vars.insert(k.into(), logs.clone().into_os_string());
    }
    let plan = intent.with_environment(vars).negotiate(
        if ordinary {
            Route::Ordinary
        } else {
            Route::IsolatedChild
        },
        facts.evidence,
        &offers,
    );
    let expected = if ordinary {
        Decision::Ordinary
    } else {
        Decision::Selected
    };
    if plan.decisions().len() != 3 || !plan.decisions().values().all(|d| *d == expected) {
        return Err(format!("{:?}", plan.decisions()).into());
    }
    if ordinary {
        if mode == "--ordinary-preflight" {
            println!("普通启动预检通过 / Ordinary preflight OK");
            return Ok(());
        }
        plan.spawn()?;
        return Ok(());
    }
    let mut pipe = listen()?;
    if mode == "--preflight" {
        println!("预检通过 / Preflight OK");
        return Ok(());
    }
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_millis();
    let mut log = File::create_new(logs.join(format!("{stamp}.jsonl")))?;
    let mut run = plan.spawn()?;
    let pid = run.child().id();
    println!("等待回执 / Waiting for receipts PID={pid}");
    let mut attached = false;
    let mut tick = 0;
    let mut last = Instant::now();
    let mut buf = vec![0; 65536];
    loop {
        if let LaunchState::Exited(code) = run.state()? {
            writeln!(log, "{}", serde_json::json!({"exit":code,"samples":tick}))?;
            if tick == 0 || code != Some(0) || fixture && tick != 9 {
                return Err(format!("退出 / Exit {code:?} samples={tick}").into());
            }
            println!("正常退出 / Exit OK samples={tick}");
            return Ok(());
        }
        if last.elapsed() > Duration::from_secs(if fixture { 10 } else { 90 }) {
            return Err("回执超时，请退出本次验证 / Receipt timeout, exit the test game".into());
        }
        std::thread::sleep(Duration::from_millis(if fixture { 10 } else { 100 }));
        if !attached {
            if !connected(&pipe)? {
                continue;
            }
            if peer(&pipe, true)? != pid {
                return Err("进程不匹配 / PID mismatch".into());
            }
            attached = true;
        }
        let n = match pipe.read(&mut buf) {
            Ok(0) => continue,
            Ok(n) => n,
            Err(e) if matches!(e.raw_os_error(), Some(232 | 109)) => continue,
            Err(e) => return Err(e.into()),
        };
        let row: Sample = serde_json::from_slice(&buf[..n])?;
        let seen = observe(&exe, pid)?;
        if fixture && tick == 0 {
            let mut bad = row.report.clone();
            bad.receipt.session.push('!');
            if run.verified_runtime(&bad, &seen).is_some() {
                return Err("错误会话被接受 / Wrong session accepted".into());
            }
        }
        if run.verified_runtime(&row.report, &seen).is_none()
            || row.tick != tick + 1
            || ![READ, CHECK, EVENT]
                .iter()
                .all(|id| row.report.receipt.usage.contains_key(*id))
        {
            return Err("回执无效 / Invalid receipt".into());
        }
        tick = row.tick;
        last = Instant::now();
        let usage = &row.report.receipt.usage;
        let u = &usage[READ];
        let failures = usage[CHECK].failures;
        writeln!(log, "{}", std::str::from_utf8(&buf[..n])?)?;
        if fixture
            && (row.listed != (4..7).contains(&tick)
                || row.subscribers.len() != if tick % 3 == 0 { 1 } else { 2 }
                || !row.fallback_ok
                || failures != u64::from(tick >= 3)
                || tick == 9 && (u.hits, u.invalidations, row.report.originals[READ]) != (6, 2, 3))
        {
            return Err("自检失败 / Fixture mismatch".into());
        }
        println!(
            "回执 / Verified #{tick} maps={} env={:08x} listed={} hits={} invalidations={} observers={} canary={failures}",
            row.maps,
            row.environment,
            row.listed,
            u.hits,
            u.invalidations,
            row.subscribers.len()
        );
    }
}
fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() > 1 {
        std::process::exit(2)
    }
    if let Err(e) = run(args.first().map(String::as_str).unwrap_or("")) {
        eprintln!("验证失败 / Validation failed: {e}");
        if args.is_empty() {
            std::thread::sleep(Duration::from_secs(20))
        }
        std::process::exit(1)
    }
}

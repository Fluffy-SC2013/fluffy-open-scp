//! Static x86 map-runtime adapter. Bounded prefetch and numeric host operations.
//! No retained game pointers, save writes or telemetry.
#[cfg(all(windows, feature = "skyline-vulkan"))]
mod vulkan;
use openscp_sdk::{launch::ReadAhead, package::parse_header, save::metadata::SnapshotName};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const CAP: u64 = 32 << 20;
const TIME: Duration = Duration::from_millis(160);

fn regular(path: &Path, dir: bool) -> bool {
    let Ok(m) = path.symlink_metadata() else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !m.is_symlink() && if dir { m.is_dir() } else { m.is_file() }
}

// Only consider the game's Games/account/region/slot layout. Skip the
// regional slot (0) and retain only the latest city by persisted timestamp.
fn latest(root: &Path, until: Instant) -> Option<PathBuf> {
    let mut dirs = vec![root.to_owned()];
    let mut best = None;
    let mut remaining = 4096usize;
    for depth in 0..=3 {
        let mut children = Vec::new();
        for dir in dirs {
            if Instant::now() >= until || !regular(&dir, true) {
                continue;
            }
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            for e in entries.flatten() {
                if remaining == 0 || Instant::now() >= until {
                    return None;
                }
                remaining -= 1;
                let name = e.file_name();
                let Some(name) = name.to_str() else { continue };
                if depth < 3 {
                    if depth == 2 && !matches!(name.parse::<u32>(), Ok(1..)) {
                        continue;
                    }
                    if depth == 1 && name.parse::<u32>().is_err() {
                        continue;
                    }
                    if depth == 0 && !name.bytes().all(|b| b.is_ascii_hexdigit()) {
                        continue;
                    }
                    children.push(e.path());
                } else if let Ok(s) = SnapshotName::parse(name) {
                    let candidate = (s.saved_unix_ms, s.ticks, e.path());
                    if regular(&candidate.2, false) && best.as_ref().is_none_or(|b| b < &candidate)
                    {
                        best = Some(candidate);
                    }
                }
            }
        }
        dirs = children;
    }
    best.map(|(_, _, p)| p)
}

fn warm(path: &Path, index: bool, left: u64, until: Instant, window: &mut [u8]) -> Option<u64> {
    if left == 0 || Instant::now() >= until || !regular(path, false) {
        return None;
    }
    let mut f = File::open(path).ok()?;
    let m = f.metadata().ok()?;
    let len = m.len();
    let range = if index {
        let mut raw = [0; 120];
        f.read_exact(&mut raw).ok()?;
        let h = parse_header(&raw).ok()?;
        h.index_offset..h.index_offset.checked_add(h.index_size)?
    } else {
        0..len
    };
    let rev = format!("{}:{:?}", len, m.modified().ok()?);
    let plan = ReadAhead::from_observations(rev.clone(), len, vec![range]).ok()?;
    let time = until.checked_duration_since(Instant::now())?;
    plan.run_with_buffer(f, &rev, left, time, || Instant::now() >= until, window)
        .ok()
        .map(|r| r.bytes)
}

fn preload(data: &Path, saves: Option<&Path>, until: Instant) -> u64 {
    let mut left = CAP;
    let mut window = vec![0; 256 * 1024];
    if let Some(city) = saves.and_then(|p| latest(p, until)) {
        left -= warm(&city, false, left.min(24 << 20), until, &mut window).unwrap_or(0);
    }
    if regular(data, true) {
        for name in [
            "SimCity_Game.package",
            "SimCity_Graphics.package",
            "SimCity_App.package",
            "SimCityDataEP1.package",
        ] {
            if left == 0 || Instant::now() >= until {
                break;
            }
            left -= warm(&data.join(name), true, left, until, &mut window).unwrap_or(0);
        }
    }
    CAP - left
}

// 0 is reserved for unprofiled legacy launches. An unreadable or malformed
// V2 envelope must never select the old all-on path.
#[unsafe(no_mangle)]
pub extern "C" fn openscp_native_selection() -> u32 {
    use openscp_sdk::launch::{NATIVE_SESSION_KEY, NativeSelection, SESSION_KEY};
    std::panic::catch_unwind(|| {
        let Some(raw) = std::env::var_os(NATIVE_SESSION_KEY) else {
            return 0;
        };
        if std::env::var_os(SESSION_KEY).is_some() {
            return 2;
        }
        let Some(plan) = raw.to_str().and_then(NativeSelection::decode) else {
            return 2;
        };
        1 | ((plan.pathfinding as u32) << 2)
            | ((plan.sun_motion as u32) << 3)
            | ((plan.require_pathfinding as u32) << 4)
            | ((plan.require_sun as u32) << 5)
            | ((plan.swell_percent.is_some() as u32) << 6)
            | ((plan.glass as u32) << 7)
            | ((plan.require_water as u32) << 8)
            | ((plan.require_glass as u32) << 9)
            | (u32::from(plan.swell_percent.unwrap_or(0)) << 10)
            | ((plan.clouds as u32) << 18)
            | ((plan.require_clouds as u32) << 19)
            | ((plan.facade_tier.is_some() as u32) << 20)
            | ((plan.require_facade as u32) << 21)
            | (u32::from(plan.facade_tier.unwrap_or(0)) << 22)
    })
    .unwrap_or(2)
}

// Called once by the host outside DllMain. Failures leave the ordinary loader intact.
#[unsafe(no_mangle)]
pub extern "C" fn openscp_sdk_preload() {
    let _ = std::panic::catch_unwind(|| {
        if !enabled(std::env::var_os("OPENSCP_X86_PRELOAD").as_deref()) {
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let Some(root) = exe.parent().and_then(Path::parent) else {
            return;
        };
        let saves = std::env::var_os("OPENSCP_X86_SAVES")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        preload(
            &root.join("SimCityData"),
            saves.as_deref(),
            Instant::now() + TIME,
        );
    });
}

fn enabled(value: Option<&std::ffi::OsStr>) -> bool {
    value == Some(std::ffi::OsStr::new("1"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_by_default() {
        assert!(!enabled(None));
        assert!(!enabled(Some("0".as_ref())));
        assert!(enabled(Some("1".as_ref())));
    }
    #[test]
    #[ignore = "requires a local read-only game data and saves directory"]
    fn local_files_only() {
        let data = PathBuf::from(std::env::var_os("TEST_DATA").unwrap());
        let saves = PathBuf::from(std::env::var_os("TEST_SAVES").unwrap());
        let until = Instant::now() + Duration::from_secs(15);
        let city = latest(&saves, until).unwrap();
        assert_ne!(city.parent().unwrap().file_name().unwrap(), "0");
        let mut buffer = vec![0; 256 * 1024];
        let len = city.metadata().unwrap().len();
        assert_eq!(
            warm(&city, false, 4096, until, &mut buffer),
            Some(len.min(4096))
        );
        assert_eq!(warm(&city, false, CAP, Instant::now(), &mut buffer), None);
        let game = data.join("SimCity_Game.package");
        assert!(warm(&game, true, CAP, until, &mut buffer).unwrap() > 0);
        let bytes = preload(&data, Some(&saves), until);
        assert!(bytes > len.min(24 << 20) && bytes <= CAP);
        assert_eq!(preload(&data, Some(&saves), Instant::now()), 0);
    }
}
mod host;
mod load;
mod mesh_disk;
mod city;
mod simulation;
mod pedestrian;
mod snapshot;

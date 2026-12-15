use openscp_sdk::{
    native_render::{CityPass, wgpu::Queue},
    package::Package,
    restoration,
    save::{Limits, Save},
};
use std::{ffi::OsString, fs::File, io::Read};
/// Explicit fallback packages only. Never discover archives beside the game.
pub fn extra_packages(args: &mut Vec<OsString>) -> Result<Vec<OsString>, &'static str> {
    let mut extras = Vec::new();
    while args.first().is_some_and(|a| a == "--extra-package") {
        let path = args
            .get(1)
            .filter(|p| !p.is_empty() && *p != "--extra-package")
            .ok_or("--extra-package requires a file")?;
        extras.push(path.clone());
        args.drain(..2);
    }
    Ok(extras)
}
pub fn packages(
    data: &OsString,
    extras: &[OsString],
) -> Result<Vec<Package>, Box<dyn std::error::Error>> {
    let mut packs = restoration::package_paths(data.as_ref())?
        .iter()
        .map(Package::open)
        .collect::<Result<Vec<_>, _>>()?;
    for path in extras {
        let package = Package::open(path).map_err(|e| format!("--extra-package {path:?}: {e}"))?;
        eprintln!("extra_package={path:?}");
        packs.push(package);
    }
    Ok(packs)
}
pub fn load(
    egb: &OsString,
    map: &OsString,
    data: &OsString,
    extras: &[OsString],
) -> Result<(restoration::Overview, u32, u64), Box<dyn std::error::Error>> {
    let limits = Limits::default();
    let mut input = Vec::new();
    File::open(egb)?
        .take(limits.max_input_bytes as u64 + 1)
        .read_to_end(&mut input)?;
    let save = Save::parse(&input, limits)?;
    let city = restoration::City::read(&save, 100000, 200000)?;
    let packs = crate::scene::packages(data, extras)?;
    let view = restoration::inspection(&city, &Package::open(map)?, &packs, 2_000_000)?;
    if view.batches.is_empty() {
        return Err("no model batches".into());
    }
    Ok((view, city.header.environment, city.header.ticks as u64))
}
#[allow(dead_code)] // Used by the offscreen example.
pub fn fit(view: &restoration::Overview, renderer: &CityPass, queue: &Queue, [w, h]: [u32; 2]) {
    if w > 0 && h > 0 {
        renderer.set_camera(queue, &fit_matrix(view, [w, h]));
    }
}
pub fn fit_matrix(view: &restoration::Overview, [w, h]: [u32; 2]) -> [f32; 16] {
    let aspect = w as f32 / h as f32;
    let (s, c) = 0.72f32.sin_cos();
    let datum = view.terrain.iter().map(|p| p[2]).sum::<f32>() / view.terrain.len() as f32;
    // Fit the projected terrain and all instance bounds, including tall plops.
    let mut radius = 0f32;
    let mut include = |[px, py, pz]: [f32; 3], [ex, ey, ez]: [f32; 3]| {
        let vertical = (py * c + (pz - datum) * s).abs() + ey * c + ez * s;
        radius = radius.max(px.abs() + ex).max(vertical * aspect);
    };
    for &p in &view.terrain {
        include(p, [0.; 3]);
    }
    for i in view.batches.iter().flat_map(|b| &b.instances) {
        include(i.bounds.center, i.bounds.extent);
    }
    let x = 0.96 / radius;
    let y = x * aspect;
    [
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
    ]
}

/// Z-up inspection view, with a 6 m vertical span around the tracked actor.
#[allow(dead_code)]
pub fn actor_camera([px, py, pz]: [f32; 3], [w, h]: [u32; 2]) -> [f32; 16] {
    let (s, c) = 0.96f32.sin_cos();
    let y = 1. / 3.;
    let x = y * h as f32 / w as f32;
    [
        x,
        0.,
        0.,
        0.,
        0.,
        c * y,
        s / 40.,
        0.,
        0.,
        s * y,
        -c / 40.,
        0.,
        -px * x,
        -(py * c + pz * s) * y,
        0.5 + (pz * c - py * s) / 40.,
        1.,
    ]
}

#[cfg(test)]
#[test]
fn tracked_point_is_at_screen_center() {
    let [x, y, z] = [2019.08, 156.11, -804.47];
    let m = actor_camera([x, y, z], [960, 540]);
    for (i, expected) in [0., 0., 0.5, 1.].into_iter().enumerate() {
        let projected = x * m[i] + y * m[i + 4] + z * m[i + 8] + m[i + 12];
        assert!((projected - expected).abs() < 0.0001);
    }
}

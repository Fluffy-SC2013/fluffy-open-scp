use openscp_sdk::{package::Package, restoration, save::Save, save_visualization::Scene};
use std::{
    fs::File,
    io::{Read, Write},
    path::PathBuf,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [egb, map, data, output, detail] = args.as_slice() else {
        return Err("save_view CITY.egb MAP.package SimCityData NEW.png DETAIL.png".into());
    };
    let mut bytes = vec![];
    File::open(egb)?
        .take((128 << 20) + 1)
        .read_to_end(&mut bytes)?;
    let save = Save::parse(&bytes, Default::default())?;
    let mut packages = restoration::package_paths(data)?
        .iter()
        .map(Package::open)
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(scripts) = restoration::SnapshotScripts::for_install(&save, data, &packages)? {
        eprintln!(
            "missing_scripts={:X?} ambiguous_scripts={:X?}",
            scripts.missing, scripts.ambiguous
        );
        packages.extend(scripts.packages);
    }
    let scene = Scene::read(&save, &Package::open(map)?, &packages, 8_000_000, [0; 3])?;
    let mut camera = scene.overview(1536);
    println!(
        "width={} units={} paths={} models={} unresolved={}",
        scene.width_m,
        scene.city.units.len(),
        scene.city.curves.len(),
        scene.geometry.batches.len(),
        scene.geometry.unresolved.len()
    );
    let write = |path: &PathBuf, bytes: Vec<u8>| File::create_new(path)?.write_all(&bytes);
    write(output, scene.png(camera)?)?;
    if let Some(tall) = scene
        .geometry
        .batches
        .iter()
        .flat_map(|b| &b.instances)
        .max_by(|a, b| a.bounds.extent[2].total_cmp(&b.bounds.extent[2]))
    {
        camera.center = tall.bounds.center;
        camera.pixels = [1280, 800];
        camera.horizontal_m = (tall.bounds.extent[2] * 5.).max(400.);
        camera.tilt = 0.85;
        camera.yaw = 0.35;
        write(detail, scene.png(camera)?)?;
    }
    Ok(())
}

//! Offline WebGL2 inspection. Markers are intentionally schematic.
use openscp_sdk::{
    ResourceId,
    package::Package,
    save::{Limits, Save},
    visual::{
        city::City,
        playback::{Camera, Pose, channel},
    },
};
use std::{
    fs::File,
    io::{Read, Write},
    time::Duration,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [egb, package, out] = args.as_slice() else {
        return Err("city_draw CITY.egb MAP.package NEW.html".into());
    };
    let limits = Limits::default();
    let mut input = Vec::new();
    File::open(egb)?
        .take(limits.max_input_bytes as u64 + 1)
        .read_to_end(&mut input)?;
    let save = Save::parse(&input, limits)?;
    let city = City::read(&save, 100_000, 200_000)?;
    let terrain = city.terrain_8k(&Package::open(package)?)?;
    let camera = Camera {
        cut: 0,
        pose: Pose::new([0., 0., 0.], [0., 0., 0., 1.])?,
    };
    // The viewer owns this local marker key. It is never looked up in DBPF.
    let marker = ResourceId {
        type_id: 0,
        group: 0,
        instance: 1,
    };
    let prepared = city.prepare(Duration::ZERO, camera, |_| Some((marker, 0)))?;
    let (_, player) = channel(prepared.snapshot);
    let frame = player.frame(Duration::ZERO, Duration::ZERO);
    let mut points = Vec::new();
    frame.visit(|e| points.push(e.pose.position()));
    let mut curves = Vec::new();
    for segment in &city.curves {
        curves.extend(segment.controls);
    }
    let mut heights = Vec::new();
    for y in 0..=256 {
        for x in 0..=256 {
            heights.push(
                terrain
                    .vertex((x * 4).min(1023), (y * 4).min(1023))
                    .unwrap()[2],
            );
        }
    }
    let env = city.header.environment;
    let tick = city.header.ticks;
    println!(
        "env={env:08X} tick={tick} units={} paths={} terrain={} uid_zero={}",
        points.len(),
        curves.len() / 4,
        heights.len(),
        city.units.iter().filter(|u| u.identity.uid == 0).count()
    );
    let html=include_str!("city_draw.html").replace("/*DATA*/",&format!(
        "const points={points:?},curves={curves:?},heights={heights:?},tick={tick},env='{env:08X}';"));
    let mut output = File::create_new(out)?;
    output.write_all(html.as_bytes())?;
    Ok(())
}

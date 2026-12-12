//! Offline WebGL2 inspection.
use openscp_sdk::{
    package::Package,
    restoration,
    save::{Limits, Save},
};
use std::{
    fmt::Write as _,
    fs::File,
    io::{Read, Write},
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [egb, package, out, resources @ ..] = args.as_slice() else {
        return Err("city_draw CITY.egb MAP.package NEW.html [RESOURCES.package ...]".into());
    };
    let limits = Limits::default();
    let mut input = Vec::new();
    File::open(egb)?
        .take(limits.max_input_bytes as u64 + 1)
        .read_to_end(&mut input)?;
    let save = Save::parse(&input, limits)?;
    let city = restoration::City::read(&save, 100_000, 200_000)?;
    let map = Package::open(package)?;
    let packs = resources
        .iter()
        .map(Package::open)
        .collect::<Result<Vec<_>, _>>()?;
    let view = restoration::overview(&city, &map, &packs, 2_000_000)?;
    let mut data = format!(
        "const points={:?},lines={:?},vertices={:?},indices={:?},segments={},tick={},env='{:08X}',models=[",
        view.points,
        view.lines,
        view.terrain,
        view.indices,
        city.curves.len(),
        city.header.ticks,
        city.header.environment
    );
    let mut count = 0;
    for batch in &view.batches {
        write!(data, "[{:?},{:?},[", batch.vertices, batch.indices)?;
        for i in &batch.instances {
            write!(
                data,
                "[{:?},{:?},{:?}],",
                i.matrix, i.bounds.center, i.bounds.extent
            )?;
            count += 1;
        }
        data.push_str("]],");
    }
    data.push_str("];");
    println!(
        "units={} models={} instances={} unresolved={} paths={}",
        city.units.len(),
        view.batches.len(),
        count,
        view.unresolved.len(),
        city.curves.len()
    );
    for (key, reason) in view.unresolved.iter().take(2) {
        println!("{key}: {reason:?}");
    }
    let html = include_str!("city_draw.html").replace("/*DATA*/", &data);
    let mut output = File::create_new(out)?;
    output.write_all(html.as_bytes())?;
    Ok(())
}

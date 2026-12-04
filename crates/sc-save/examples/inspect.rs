//! Inspect an explicitly supplied file without game discovery or writes.
use std::io::Read;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("usage: inspect <snapshot.egb>")?;
    let limits = sc_save::Limits::default();
    let mut input = Vec::new();
    std::fs::File::open(path)?
        .take(limits.max_input_bytes as u64 + 1)
        .read_to_end(&mut input)?;
    let save = sc_save::Save::parse(&input, limits)?;
    let view = save.inspect()?;
    let clock = sc_save::inspection::RETAIL_DAY_CLOCK.at_tick(view.header.ticks)?;
    println!(
        "clock_profile=retail_day game_clock={:02}:{:02}:{:02}",
        clock.hour, clock.minute, clock.second
    );
    println!(
        "encoding={:?} version={} environment={:08x} ticks={} maps={}",
        save.encoding(),
        view.header.version,
        view.header.environment,
        view.header.ticks,
        view.maps.len()
    );
    for map in &view.maps {
        println!(
            "map={:08x} side={} cells={}",
            map.id,
            map.side,
            map.values().len()
        );
    }
    for grid in view.resource_grids() {
        println!("{}", serde_json::to_string(&grid)?);
    }
    println!("unvalidated_tail_bytes={}", view.opaque_tail.len());
    Ok(())
}

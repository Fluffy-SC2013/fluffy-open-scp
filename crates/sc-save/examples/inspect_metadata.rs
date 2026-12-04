//! Explicit companion metadata path only, no save discovery or writes.
use std::io::Read;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("usage: inspect_metadata <misc/MetaData>")?;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(1_048_577)
        .read_to_end(&mut bytes)?;
    let summary = sc_save::metadata::RegionSummary::parse(&bytes, 1_048_576, 1024)?;
    println!("game_ui_last_played_ms={:?}", summary.last_played_unix_ms);
    // Do not echo the raw document: it may contain account details.
    println!(
        "region={:?} box={:?} name={:?} template={:?} updated_ms={:?} cities={}",
        summary.region_id,
        summary.region_box_id,
        summary.name,
        summary.template_name,
        summary.updated_unix_ms,
        summary.cities.len()
    );
    for c in summary.cities {
        println!(
            "agents={:?} displayed_simoleons={:?}",
            c.residential_agents, c.displayed_simoleons
        );
        println!(
            "box={} slot={} name={:?} claimed={:?} simulated={:?} ticks={:?} population={:?} simoleons={:?} frontend={:?} updated_ms={:?} position={:?}",
            c.box_id,
            c.slot_uid,
            c.name,
            c.claimed,
            c.has_simulated,
            c.ticks,
            c.population,
            c.simoleons,
            c.simoleons_for_front_end,
            c.updated_unix_ms,
            c.position
        );
    }
    Ok(())
}

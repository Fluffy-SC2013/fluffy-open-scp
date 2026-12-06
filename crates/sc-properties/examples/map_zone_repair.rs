//! Repair only EcoZones of an already-expanded EGB; writes a new offline file.
use std::io::Write;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 3 {
        return Err("expected: input.bin old_side output.bin".into());
    }
    let input = std::fs::read(&args[0])?;
    let old: u32 = args[1].to_str().ok_or("invalid old_side")?.parse()?;
    let out = sc_properties::region_zones::repair_expanded_state(&input, old)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args[2])?;
    file.write_all(&out)?;
    file.sync_all()?;
    if std::fs::read(&args[2])? != out {
        return Err("zone output readback mismatch".into());
    }
    println!(
        "zone repair: {} -> {} bytes; prefix preserved",
        input.len(),
        out.len()
    );
    Ok(())
}

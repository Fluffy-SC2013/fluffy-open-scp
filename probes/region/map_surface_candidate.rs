//! Write the two shared surface resources to an offline inspection package.
mod city_surface_resources;
mod half_coast_surface_variants;
use std::io::Write;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [app, side, physics, output] = args.as_slice() else {
        return Err("expected App.package meters physicsFace new-output.package".into());
    };
    let app = dbpf::Package::open(app)?;
    let entries = if side == "halfcoast-all" && physics == "1024" {
        half_coast_surface_variants::complete(&app)?
    } else {
        city_surface_resources::candidate(
            &app,
            side.to_str().ok_or("side")?.parse()?,
            physics.to_str().ok_or("physicsFace")?.parse()?,
        )?
    };
    let data = dbpf::write_uncompressed_overlay(&entries)?;
    std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(output)?
        .write_all(&data)?;
    let package = dbpf::Package::open(output)?;
    for entry in entries {
        if package.read(package.entry(entry.id).ok_or("missing output entry")?)? != entry.data {
            return Err("surface resource readback mismatch".into());
        }
    }
    Ok(())
}

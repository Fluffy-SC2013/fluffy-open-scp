//! Stage the Half Coast map alongside the two UI providers in an isolated test install.
use dbpf::{OverlayEntry, Package};
use sc_properties::region_authoring::{
    CoastalRegionSpec, coastal_ui_registries, verify_coastal_region,
};
use std::{error::Error, fs::OpenOptions, io::Write, path::Path};

fn write_checked(path: &Path, entries: Vec<OverlayEntry>) -> Result<(), Box<dyn Error>> {
    let data = dbpf::write_uncompressed_overlay(&entries)?;
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?
        .write_all(&data)?;
    let pkg = Package::open(path)?;
    if pkg.entries().len() != entries.len() {
        return Err("entry count mismatch".into());
    }
    for row in entries {
        if pkg.read(pkg.entry(row.id).ok_or("missing written resource")?)? != row.data {
            return Err("UI integration readback mismatch".into());
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [map, game_data, output] = args.as_slice() else {
        return Err("usage: half_coast_joint_ui r5.package SimCityData new-output-dir".into());
    };
    std::fs::create_dir(output)?;
    let map_package = Package::open(map)?;
    verify_coastal_region(&map_package, CoastalRegionSpec::default())?;
    let game_data = Path::new(game_data);
    let output = Path::new(output);
    let names = [
        "000_LauncherTweak.package",
        "openscp-panel-runtime-v1.package",
    ];
    let providers = [
        Package::open(game_data.join(names[0]))?,
        Package::open(game_data.join(names[1]))?,
    ];
    let additions = coastal_ui_registries(&providers[0], &providers[1])?;
    let mut remaining = Vec::new();
    for row in map_package.entries() {
        if !additions.iter().any(|a| a.id == row.id) {
            remaining.push(OverlayEntry::new(row.id, map_package.read(row)?));
        }
    }
    if remaining.len() + 2 != map_package.entries().len() {
        return Err("missing r5 UI registries".into());
    }
    write_checked(
        &output.join("000_OpenSCP_HalfCoast_8192_Claim.package"),
        remaining,
    )?;
    for ((provider, name), addition) in providers.iter().zip(names).zip(additions) {
        let mut entries = Vec::new();
        for row in provider.entries() {
            let bytes = if row.id == addition.id {
                addition.data.clone()
            } else {
                provider.read(row)?
            };
            entries.push(OverlayEntry::new(row.id, bytes));
        }
        write_checked(&output.join(name), entries)?;
    }
    Ok(())
}

//! Offline artifact compiler: sc-map document.json NEW-output-directory
use std::{fs, path::PathBuf};
fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err("usage: sc-map document.json NEW-output-directory".into());
    }
    let document =
        sc_map::MapDocument::from_json(&fs::read_to_string(&args[0]).map_err(|e| e.to_string())?)?;
    // Compile and validate all products before any filesystem mutation.
    let json = document.to_json()?;
    let paths = sc_map::transport::encode_paths(&document.routes)?;
    let artwork = sc_map::artwork::entry_png(&document, 1280, 720)?;
    let (ground, water) = document.terrain.simulation_maps()?;
    let maps = serde_json::to_vec(
        &serde_json::json!({"ground":ground,"waterDepth":water,"ecology":document.ecology}),
    )
    .map_err(|e| e.to_string())?;
    let heights: Vec<u8> = document
        .terrain
        .heights
        .iter()
        .flat_map(|v| v.to_be_bytes())
        .collect();
    let output = PathBuf::from(&args[1]);
    fs::create_dir(&output).map_err(|e| e.to_string())?;
    for (name, bytes) in [
        ("document.json", json.as_bytes()),
        ("height.u16be", heights.as_slice()),
        ("paths.v6", paths.as_slice()),
        ("entry.png", artwork.as_slice()),
        ("simulation.json", maps.as_slice()),
    ] {
        fs::write(output.join(name), bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

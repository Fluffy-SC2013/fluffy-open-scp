//! Explicit read-only source and explicit output directory. Existing exports are not overwritten.
use sc_save::{
    Limits, Save,
    resource_output::{ImageScale, OutputMode},
};
use std::{
    io::{Read, Write},
    path::PathBuf,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let source = PathBuf::from(
        args.next()
            .ok_or("usage: export_resources <snapshot.egb> <output-dir> [parameters|png|both]")?,
    );
    let directory = PathBuf::from(args.next().ok_or("output directory required")?);
    let mode = match args
        .next()
        .as_deref()
        .and_then(|s| s.to_str())
        .unwrap_or("both")
    {
        "parameters" => OutputMode::Parameters,
        "png" => OutputMode::Png,
        "both" => OutputMode::Both,
        _ => return Err("expected parameters, png or both".into()),
    };
    let limits = Limits::default();
    let mut bytes = Vec::new();
    std::fs::File::open(source)?
        .take(limits.max_input_bytes as u64 + 1)
        .read_to_end(&mut bytes)?;
    let save = Save::parse(&bytes, limits)?;
    let snapshot = save.inspect()?;
    std::fs::create_dir_all(&directory)?;
    for grid in snapshot.resource_grids() {
        let output = snapshot
            .resource_output(grid.map_id, mode, ImageScale::default())?
            .ok_or("resource missing")?;
        if let Some(parameters) = output.parameters {
            let path = directory.join(format!("{}.json", grid.kind));
            std::fs::File::create_new(&path)?
                .write_all(&serde_json::to_vec_pretty(&parameters)?)?;
            println!("{}", path.display());
        }
        if let Some(png) = output.png {
            let path = directory.join(format!("{}.png", grid.kind));
            std::fs::File::create_new(&path)?.write_all(&png)?;
            println!("{}", path.display());
        }
    }
    Ok(())
}

//! Run with a closed region folder and a new output file.
use openscp_sdk::{
    distribution::{self, manifest::Game},
    save::share::RegionArchive,
};
use std::{fs::File, path::PathBuf};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [region, output] = args.as_slice() else {
        return Err("share_region REGION NEW.scmod".into());
    };
    let mut source = RegionArchive::read(region)?;
    let id = format!(
        "org.example.region-{}",
        source.summary().region_id.ok_or("no region ID")?
    );
    let name = source
        .summary()
        .name
        .clone()
        .unwrap_or_else(|| "Region".into());
    let file = File::options()
        .create_new(true)
        .read(true)
        .write(true)
        .open(output)?;
    let game = Game {
        id: "simcity-2013".into(),
        platforms: vec!["windows-x86".into()],
        build_ids: vec!["openscp-local-development".into()],
        required_products: vec!["base".into()],
    };
    let (file, report) = source.write(file, &id, "1.0.0", &name, game)?;
    let checked = distribution::verify(file, &Default::default(), &Default::default())?;
    assert_eq!(report.archive_sha256, checked.report().archive_sha256);
    println!(
        "files={} environments={:x?} sha256={}",
        report.file_count,
        source.native_environments(),
        report.archive_sha256
    );
    Ok(())
}

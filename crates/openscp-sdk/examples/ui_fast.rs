//! Compose a staged UI overlay or report an explicit detach. No game directory writes.
use openscp_sdk::resource::UiFastProfile;
use std::{error::Error, fs, io::Write};
fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let config = args.next().ok_or("expected a profile JSON path")?;
    let profile: UiFastProfile = serde_json::from_slice(&fs::read(config)?)?;
    if profile == UiFastProfile::Off {
        println!("detach");
        return Ok(());
    }
    let base = fs::read(args.next().ok_or("expected the local 3.2 carrier")?)?;
    let dst = args.next().ok_or("expected a new staging path")?;
    if args.next().is_some() {
        return Err("unexpected arguments".into());
    }
    let bytes = profile.compose(&base)?.ok_or("no overlay")?;
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(dst)?;
    out.write_all(&bytes)?;
    out.sync_all()?;
    println!("stage {}", bytes.len());
    Ok(())
}

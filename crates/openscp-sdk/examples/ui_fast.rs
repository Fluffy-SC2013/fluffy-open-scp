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
    let input = args
        .next()
        .ok_or("expected --installed or a legacy carrier")?;
    let candidate = if input == "--installed" {
        #[cfg(feature = "ui-fast-installed")]
        {
            use openscp_sdk::distribution::{UiFastInstallation, UiFastManaged};
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Sources {
                paths: Vec<std::path::PathBuf>,
                managed: Option<UiFastManaged>,
            }
            let manifest = args.next().ok_or("expected ordered source manifest")?;
            let sources: Sources = serde_json::from_slice(&fs::read(manifest)?)?;
            let snapshot = UiFastInstallation::scan(&sources.paths, sources.managed.as_ref())?;
            println!(
                "{}",
                serde_json::json!({
                    "key":snapshot.selection_key(profile),
                    "providers":snapshot.providers(),
                })
            );
            snapshot.compose(profile)?
        }
        #[cfg(not(feature = "ui-fast-installed"))]
        return Err("enable ui-fast-installed".into());
    } else {
        profile.compose(&fs::read(input)?)?
    };
    let dst = args.next().ok_or("expected a new staging path")?;
    if args.next().is_some() {
        return Err("unexpected arguments".into());
    }
    let bytes = candidate.ok_or("no overlay")?;
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(dst)?;
    out.write_all(&bytes)?;
    out.sync_all()?;
    println!("stage {}", bytes.len());
    Ok(())
}

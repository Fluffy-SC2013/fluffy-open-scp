//! Read-only game preflight; writes candidates only beneath the supplied staging directory.
use scmod::{self as codec, manifest::Target};
use std::{fs, path::PathBuf};
fn main() -> Result<(), String> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 3 {
        return Err("usage: prepare-map <archive.scmod> <SimCityData> <staging>".into());
    }
    let staging = PathBuf::from(&args[2]);
    fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let mut archive = codec::verify(
        fs::File::open(&args[0]).map_err(|e| e.to_string())?,
        &Default::default(),
        &Default::default(),
    )
    .map_err(|e| e.to_string())?;
    let manifest = archive.manifest().clone();
    let mut files = Vec::new();
    for file in manifest
        .files
        .iter()
        .filter(|f| f.target == Target::GameData)
    {
        let path = staging.join(file.sha256.package_name());
        let mut output = fs::File::create(&path).map_err(|e| e.to_string())?;
        archive
            .copy_file(&file.path, &mut output, &Default::default())
            .map_err(|e| e.to_string())?;
        files.push(serde_json::json!({"source":path}));
    }
    let plan = scmod_install::prepare(
        &files,
        &manifest.extensions,
        std::path::Path::new(&args[1]),
        &staging,
    )?;
    println!(
        "{}",
        serde_json::json!({"archiveSha256":archive.report().archive_sha256,"payloads":files.len(),"runtime":plan.runtime,"ui":plan.ui,"applied":false})
    );
    Ok(())
}

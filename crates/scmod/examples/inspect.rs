//! Read-only third-party launcher integration example. Never installs content.
use scmod::{Limits, OperationContext, verify};
use std::{env, fs::File};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::args_os().nth(1).ok_or("usage: inspect <file.scmod>")?;
    let archive = verify(
        File::open(path)?,
        &Limits::default(),
        &OperationContext::default(),
    )?;
    println!("{} {}", archive.manifest().id, archive.manifest().version);
    println!("SHA-256 {}", archive.report().archive_sha256);
    for file in &archive.manifest().files {
        println!("{} {} {}", file.sha256, file.size, file.path);
    }
    Ok(())
}

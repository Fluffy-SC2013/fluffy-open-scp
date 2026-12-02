//! Standalone host test: no OpenSCP/Tauri state, game data or workspace APIs.
use scmod::{ArtifactSource, Limits, Manifest, OperationContext, Sha256Digest, verify, write};
use std::io::{Cursor, Read};

struct Source { path: String, bytes: Vec<u8> }
impl ArtifactSource for Source {
    fn open(&mut self, path: &str) -> scmod::Result<Box<dyn Read + '_>> {
        if path != self.path { return Err(std::io::Error::from(std::io::ErrorKind::NotFound).into()); }
        Ok(Box::new(Cursor::new(self.bytes.as_slice())))
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = b"synthetic consumer fixture; not a game package".to_vec();
    let sha256 = Sha256Digest::of(&bytes);
    let path = format!("payload/packages/{}", sha256.package_name());
    let raw = serde_json::to_vec(&serde_json::json!({
        "format":"openscp.distribution","format_version":1,
        "id":"org.example.consumer","version":"1.0.0","name":{"en-US":"Consumer fixture"},
        "content_kinds":["building"],"runtime":{"game":{"id":"simcity-2013",
            "platforms":["windows-x86"],"build_ids":["synthetic"],"required_products":["base"]}},
        "files":[{"path":path,"size":bytes.len(),"sha256":sha256,"kind":"dbpf-package",
            "role":"building-main","target":"game-data","install_policy":"resource-deploy",
            "naming_policy":"content-addressed"}]
    }))?;
    let limits = Limits::default();
    let context = OperationContext::default();
    let manifest = Manifest::from_slice(&raw, &limits)?;
    let (output, report) = write(Cursor::new(Vec::new()), &manifest,
        &mut Source { path: path.clone(), bytes: bytes.clone() }, &limits, &context)?;
    let mut archive = verify(Cursor::new(output.get_ref()), &limits, &context)?;
    let mut copied = Vec::new();
    archive.copy_file(&path, &mut copied, &context)?;
    assert_eq!(copied, bytes);
    assert_eq!(report.archive_sha256, Sha256Digest::of(output.get_ref()));
    if let Some(directory) = std::env::args_os().nth(1) {
        let target = std::path::PathBuf::from(directory).join(report.archive_sha256.archive_name());
        std::fs::write(&target, output.get_ref())?;
        println!("{}", target.display());
    }
    println!("PASS: independent host write/verify/copy and full archive SHA-256");
    Ok(())
}

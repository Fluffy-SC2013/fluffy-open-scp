//! Read-only inspection. This never starts a game or changes installed files.
use sc_launch::process::ProcessScanner;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let roots: Vec<_> = std::env::args_os().skip(1).collect();
    if roots.is_empty() {
        return Err("usage: scan_installations <absolute-install-root> [...]".into());
    }
    for root in roots {
        let scanner = ProcessScanner::for_installation(std::path::PathBuf::from(&root))?;
        let snapshot = scanner.scan()?;
        println!(
            "{}",
            serde_json::json!({
                "installation": root.to_string_lossy(),
                "snapshot": snapshot,
                "write_guard": snapshot.ensure_stopped().map_err(|error| error.code()).err(),
            })
        );
    }
    Ok(())
}

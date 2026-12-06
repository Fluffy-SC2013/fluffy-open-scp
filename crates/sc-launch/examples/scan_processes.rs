//! Enumerates only; never invokes LaunchPlan::spawn or starts SimCity.
use sc_launch::process::ProcessScanner;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let executable = std::env::args_os()
        .nth(1)
        .ok_or("usage: scan_processes <absolute-SimCity.exe>")?;
    let snapshot = ProcessScanner::new(executable)?.scan()?;
    println!("{}", serde_json::to_string_pretty(&snapshot)?);
    Ok(())
}

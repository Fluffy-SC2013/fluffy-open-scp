//! Offline JSON entry point; input is a plan request, never a deployment command.
use sc_properties::map_expansion::{ExpansionRequest, plan};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("map.expansion.requestPathRequired")?;
    let input = std::fs::read(path)?;
    let request: ExpansionRequest = serde_json::from_slice(&input)?;
    let report = plan(&request)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

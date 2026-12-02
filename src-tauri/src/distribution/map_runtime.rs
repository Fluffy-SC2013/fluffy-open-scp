//! Native-map capability boundary. Publication declares what compiled bytes
//! require; installation verifies or additively extends a recognized runtime.
use super::*;
use std::{
    io::Write,
    process::{Command, Stdio},
};

pub(super) const EXTENSION: &str = "org.openscp.map-runtime";
pub(super) const VERSION: &str = ">=1.0.0 <2.0.0";

pub(super) fn cities(path: &Path) -> Result<Vec<sc_map::runtime_contract::City>, CommandError> {
    let package = dbpf::Package::open(path).map_err(error)?;
    sc_map::runtime_contract::inspect(&package).map_err(error)
}

pub(super) fn invoke(request: Value, staging: &Path) -> Result<Value, CommandError> {
    let mut command = Command::new("python");
    command
        .args([
            "-c",
            include_str!("../../../scripts/map_runtime_contract.py"),
        ])
        .env("TMP", staging)
        .env("TEMP", staging)
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command.spawn().map_err(error)?;
    child
        .stdin
        .take()
        .ok_or_else(|| error("mapEditor.runtimeContractInvalid"))?
        .write_all(&serde_json::to_vec(&request).map_err(error)?)
        .map_err(error)?;
    let output = child.wait_with_output().map_err(error)?;
    if !output.status.success() {
        return Err(error(String::from_utf8_lossy(&output.stderr).trim()));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(
        text.lines()
            .last()
            .ok_or_else(|| error("mapEditor.runtimeContractInvalid"))?,
    )
    .map_err(error)
}

pub(super) fn prepare(
    files: &[Value],
    declared: Option<&Value>,
    directory: &Path,
    staging: &Path,
) -> Result<Value, CommandError> {
    let mut required = Vec::new();
    for file in files {
        required.extend(cities(Path::new(
            file["source"]
                .as_str()
                .ok_or_else(|| error("invalid_source"))?,
        ))?);
    }
    required.sort();
    required.dedup();
    if let Some(declared) = declared {
        let authored: Vec<sc_map::runtime_contract::City> =
            serde_json::from_value(declared.clone()).map_err(error)?;
        if authored != required {
            return Err(error("mapEditor.runtimeContractInvalid"));
        }
    }
    if required.is_empty() {
        return Ok(Value::Null);
    }
    let plan = invoke(
        json!({"action":"prepare","directory":directory,"cities":required,"staging":staging}),
        staging,
    )?;
    crate::atomic_fs::write_atomic(
        &staging.join("map-runtime-plan.json"),
        &serde_json::to_vec_pretty(&plan).map_err(error)?,
        false,
    )
    .map_err(error)?;
    Ok(plan)
}

pub(super) fn apply(plan: &Value, staging: &Path) -> Result<Value, CommandError> {
    if plan.is_null() {
        return Ok(Value::Null);
    }
    invoke(json!({"action":"apply","plan":plan}), staging)
}

pub(super) fn verify_legacy(artifact: &Path, directory: &Path) -> Result<(), CommandError> {
    let required = cities(artifact)?;
    if required.is_empty() {
        return Ok(());
    }
    let staging = artifact
        .parent()
        .ok_or_else(|| error("mapEditor.runtimeContractInvalid"))?;
    invoke(
        json!({"action":"verify","directory":directory,"cities":required}),
        staging,
    )?;
    Ok(())
}

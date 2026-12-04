//! Native-map capability boundary. Publication declares what compiled bytes
//! require; installation verifies or additively extends a recognized runtime.
use super::*;
pub const EXTENSION: &str = "org.openscp.map-runtime";
pub const VERSION: &str = ">=1.0.0 <2.0.0";

pub fn cities(path: &Path) -> Result<Vec<crate::runtime_contract::City>, String> {
    let package = dbpf::Package::open(path).map_err(error)?;
    crate::runtime_contract::inspect(&package).map_err(error)
}

pub fn invoke(request: Value, staging: &Path) -> Result<Value, String> {
    crate::runtime_native::invoke(&request, staging)
}

pub fn prepare(
    files: &[Value],
    declared: Option<&Value>,
    directory: &Path,
    staging: &Path,
) -> Result<Value, String> {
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
        let authored: Vec<crate::runtime_contract::City> =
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
    fs::write(
        staging.join("map-runtime-plan.json"),
        serde_json::to_vec_pretty(&plan).map_err(error)?,
    )
    .map_err(error)?;
    Ok(plan)
}

pub fn apply(plan: &Value, staging: &Path) -> Result<Value, String> {
    if plan.is_null() {
        return Ok(Value::Null);
    }
    invoke(json!({"action":"apply","plan":plan}), staging)
}

pub fn verify_legacy(artifact: &Path, directory: &Path) -> Result<(), String> {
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

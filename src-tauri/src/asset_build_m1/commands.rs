//! Opt-in entry point. Existing mod_flow/workbench commands are unchanged.
use super::{M1BuildResult, build_from_schema};
use crate::activity::CommandError;

#[cfg_attr(tauri_host, tauri::command)]
pub fn asset_build_m1_check_behavior_bins(
    nodes: Vec<serde_json::Value>,
    added_id: String,
) -> Result<serde_json::Value, CommandError> {
    let report = super::behavior_conflicts::check_building(&nodes, &added_id)
        .map_err(|error| CommandError::new("asset_behavior_bin_check_failed", error))?;
    serde_json::to_value(report)
        .map_err(|error| CommandError::new("asset_behavior_bin_check_failed", error.to_string()))
}

/// Use the same staffing data as the authored building compiler during preflight.
pub fn check_workbench_behavior_bins(
    nodes: &[serde_json::Value],
    added_id: &str,
    logic: &serde_json::Value,
    annex: bool,
) -> Result<serde_json::Value, String> {
    let mut errors = Vec::new();
    let labor = super::workbench_logic::info_labor(logic, annex, &mut errors);
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    let report = super::behavior_conflicts::check_with_labor(nodes, added_id, labor.as_ref())?;
    serde_json::to_value(report).map_err(|error| error.to_string())
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn asset_build_m1_build(
    root: String,
    schema: String,
) -> Result<M1BuildResult, CommandError> {
    crate::host::spawn_blocking(move || {
        build_from_schema(std::path::Path::new(&root), &schema)
    })
    .await
    .map_err(|e| CommandError::new("asset_build_m1_failed", e.to_string()))?
    .map_err(|e| CommandError::new("asset_build_m1_failed", e))
}

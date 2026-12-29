//! Match ModAssetWorkbench's openNative → saveDocument using editor package
//! leases. Building a schema does not need the session's decoded image buffers.
use super::*;
use service::editor_packages::{
    acquire_editor_file, acquire_editor_packages, release_editor_packages,
};

pub(super) const SCENE: &str = "asset.lot.json";
pub(super) fn matches_scene(doc: &str, lot: &str) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(doc) else {
        return false;
    };
    let tgi = &value["meta"]["source"]["tgi"];
    let id = ["typeId", "group", "instance"]
        .map(|k| text(&tgi[k]))
        .join(":");
    value["$schema"] == "openscp.lot-asset/1"
        && canonical(&id).is_some_and(|v| v.eq_ignore_ascii_case(lot))
}
fn schema(a: &Services, source: &Value) -> Result<String, CommandError> {
    let Some(id) = canonical(text(&source["lot"])) else {
        return Err(support::invalid("variant.lot"));
    };
    let mut segments = id.split(':').map(|s| u32::from_str_radix(s, 16).unwrap());
    let tgi = package::TgiDto {
        type_id: segments.next().unwrap(),
        group: segments.next().unwrap(),
        instance: segments.next().unwrap(),
    };
    let req = serde_json::from_value(json!({"directory":source["gameData"],"kind":"assets"}))
        .map_err(support::invalid)?;
    let deps = a.block_on(acquire_editor_packages(&a.state, req))?;
    let data = serde_json::to_value(deps).map_err(support::invalid)?;
    let mut ids = array(&data["packages"])
        .iter()
        .filter_map(|v| v["packageId"].as_u64())
        .collect::<Vec<_>>();
    let session = (|| {
        let file = a.block_on(acquire_editor_file(
            &a.state,
            text(&source["packagePath"]).into(),
        ))?;
        let package_id = serde_json::to_value(file).map_err(support::invalid)?["packageId"]
            .as_u64()
            .ok_or_else(|| support::invalid("variant.package"))?;
        ids.push(package_id);
        a.block_on(package::read_lot_editor_session(
            &a.state,
            package::LotEditorSessionRequest { package_id, tgi },
        ))
    })();
    let released = a.block_on(release_editor_packages(&a.state, ids));
    let s = session?;
    released?;
    let req = serde_json::from_value(json!({"session":{
    "assetName":s.asset_name,"tgi":s.tgi,"modelLods":s.model_lods,"lotSize":s.lot_size,
    "lotTilePeriod":s.lot_tile_period,"lotPlacement":s.lot_placement,"lotColors":s.lot_colors,
    "lotColorsAuthored":s.lot_colors_authored,"lotBorderColors":s.lot_border_colors,
    "lotBorderWidths":s.lot_border_widths,"lotBorderPatternIndices":s.lot_border_pattern_indices,
    "lotBaseTile":s.lot_base_tile,"lotOverlayBoxOffset":s.lot_overlay_box_offset,
    "lotModelBBoxCenter":s.lot_model_bbox_center,"units":s.units
    }}))
    .map_err(support::invalid)?;
    let document = service::pe_schema::build_schema(&req);
    if !matches_scene(&document, &id) {
        return Err(support::invalid("variant.scene"));
    }
    Ok(document)
}
pub(super) fn initialize(
    a: &Services,
    project: String,
    source: &Value,
    revision: Option<String>,
) -> Result<Loaded, CommandError> {
    let result = (|| {
        let content = schema(a, source)?;
        let request = CodeWriteTextRequest {
            project: project.clone(),
            relative_path: SCENE.into(),
            content,
            expected_revision: revision,
        };
        let written = a.block_on(code_write_text(&a.state, request))?;
        a.block_on(service::asset_dependencies::sync_asset_dependencies(
            &a.state,
            project.clone(),
            written.content,
        ))?;
        Ok::<_, CommandError>(())
    })();
    // The registrar has already persisted the manifest. Keep this visible and
    // offer a retry if the source was unavailable or the scene changed.
    let mut saved = load(a, project, false)?;
    if let Err(error) = result {
        saved.warnings.push(error_text(error))
    }
    Ok(saved)
}
#[cfg(test)]
mod tests {
    use super::{json, matches_scene};
    #[test]
    fn scene_source_must_match_all_three_components() {
        let doc=json!({"$schema":"openscp.lot-asset/1","meta":{"source":{"tgi":{"typeId":"0x00B1B104","group":"0x40E1C000","instance":"0x94C243EB"}}}}).to_string();
        assert!(matches_scene(&doc, "00B1B104:40E1C000:94C243EB"));
        assert!(!matches_scene(&doc, "00B1B104:40E0C000:94C243EB"))
    }
}

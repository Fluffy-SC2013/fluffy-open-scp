//! Share one effective launcher/panel provider across independently named maps.
//! Transfer only the authored card; merge against the target at install time.
use super::*;
use dbpf::Package;
pub(super) const EXTENSION: &str = "org.openscp.map-ui";

pub(super) fn publication(
    input: &Path,
    package: &Package,
    root: &Path,
) -> Result<Option<Value>, CommandError> {
    let templates = sc_properties::region_3d::parse_region_templates(package);
    if templates.is_empty() {
        return Ok(None);
    }
    let record: Value = serde_json::from_slice(
        &fs::read(
            input
                .parent()
                .ok_or_else(|| error("mapEditor.runtimeUiInvalid"))?
                .join("build.json"),
        )
        .map_err(error)?,
    )
    .map_err(error)?;
    let rows = record["shared_ui"]
        .as_array()
        .ok_or_else(|| error("mapEditor.runtimeUiInvalid"))?;
    let mut cards = Vec::new();
    for template in templates {
        let mut body = None;
        for row in rows {
            let path = crate::mod_flow::safe_path(
                root,
                row["path"]
                    .as_str()
                    .ok_or_else(|| error("mapEditor.runtimeUiInvalid"))?,
            )
            .map_err(error)?;
            let bytes = fs::read(path).map_err(error)?;
            if row["sha256"] != crate::mod_flow::digest(&bytes) {
                return Err(error("mapEditor.runtimeUiInvalid"));
            }
            let text = std::str::from_utf8(&bytes).map_err(error)?;
            let card = sc_map::identity::template_card(text, &template.name).map_err(error)?;
            if body.as_ref().is_some_and(|v| v != &card) {
                return Err(error("mapEditor.runtimeUiInvalid"));
            }
            body = Some(card);
        }
        cards.push(json!({"template":template.name,"body":body.ok_or_else(||error("mapEditor.runtimeUiInvalid"))?}));
    }
    Ok(Some(json!({"version":1,"cards":cards})))
}

pub(super) fn prepare(files:&[Value],declared:Option<&Value>,directory:&Path,staging:&Path)->Result<Value,CommandError>{openscp_sdk::distribution::install::map_ui::prepare(files,declared,directory,staging).map_err(error)}
pub(super) fn apply(plan:&Value,staging:&Path)->Result<Value,CommandError>{openscp_sdk::distribution::install::map_ui::apply(plan,staging).map_err(error)}

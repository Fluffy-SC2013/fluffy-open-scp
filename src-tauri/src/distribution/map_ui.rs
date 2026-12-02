//! Share one effective launcher/panel provider across independently named maps.
//! Transfer only the authored card; merge against the target at install time.
use super::*;
use dbpf::{OverlayEntry, Package, ResourceId};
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

pub(super) fn prepare(
    files: &[Value],
    declared: Option<&Value>,
    directory: &Path,
    staging: &Path,
) -> Result<Value, CommandError> {
    let mut templates = Vec::new();
    for file in files {
        let package = Package::open(
            file["source"]
                .as_str()
                .ok_or_else(|| error("invalid_source"))?,
        )
        .map_err(error)?;
        templates.extend(
            sc_properties::region_3d::parse_region_templates(&package)
                .into_iter()
                .map(|t| t.name),
        );
    }
    if templates.is_empty() {
        return Ok(Value::Null);
    }
    let declared = declared.ok_or_else(|| error("mapEditor.runtimeUiRequired"))?;
    if declared["version"] != 1 {
        return Err(error("mapEditor.runtimeUiInvalid"));
    }
    let cards = declared["cards"]
        .as_array()
        .ok_or_else(|| error("mapEditor.runtimeUiInvalid"))?;
    let mut names: Vec<_> = cards
        .iter()
        .map(|c| c["template"].as_str().unwrap_or("").to_owned())
        .collect();
    names.sort();
    templates.sort();
    if names != templates {
        return Err(error("mapEditor.runtimeUiInvalid"));
    }
    let mut plan = Vec::new();
    for (name, fallback, instance) in [
        (
            "000_LauncherTweak.package",
            "SimCity_App.package",
            0x696447ea,
        ),
        (
            "openscp-panel-runtime-v1.package",
            "SimCity_Game.package",
            0x7ccc548c,
        ),
    ] {
        let target = directory.join(name);
        let existing = target.is_file();
        let source = Package::open(if existing {
            target.clone()
        } else {
            directory.join(fallback)
        })
        .map_err(error)?;
        let id = ResourceId {
            type_id: 0x67771f5c,
            group: 0x40464200,
            instance,
        };
        let original = source
            .read(
                source
                    .entry(id)
                    .ok_or_else(|| error("mapEditor.runtimeUiInvalid"))?,
            )
            .map_err(error)?;
        let mut script = String::from_utf8(original.clone()).map_err(error)?;
        for card in cards {
            let template = card["template"]
                .as_str()
                .ok_or_else(|| error("mapEditor.runtimeUiInvalid"))?;
            script = sc_map::identity::merge_template_card(
                &script,
                template,
                card["body"]
                    .as_str()
                    .ok_or_else(|| error("mapEditor.runtimeUiInvalid"))?,
            )
            .map_err(error)?;
            if instance == 0x7ccc548c {
                script =
                    sc_map::identity::template_trade_scope(&script, template).map_err(error)?;
            }
        }
        if existing && script.as_bytes() == original {
            continue;
        }
        let mut rows = Vec::new();
        if existing {
            for row in source.entries() {
                rows.push(OverlayEntry::new(
                    row.id,
                    if row.id == id {
                        script.as_bytes().to_vec()
                    } else {
                        source.read(row).map_err(error)?
                    },
                ));
            }
        } else {
            rows.push(OverlayEntry::new(id, script.into_bytes()));
        }
        let bytes = dbpf::write_uncompressed_overlay(&rows).map_err(error)?;
        let candidate = staging.join(name);
        fs::write(&candidate, &bytes).map_err(error)?;
        plan.push(json!({"name":name,"directory":directory,"candidate":candidate,"sha256":crate::mod_flow::digest(&bytes),
            "previousSha256":if existing{Some(crate::mod_flow::digest(&fs::read(&target).map_err(error)?))}else{None}}));
    }
    Ok(json!(plan))
}

pub(super) fn apply(plan: &Value, staging: &Path) -> Result<Value, CommandError> {
    if plan.is_null() || plan.as_array().is_some_and(Vec::is_empty) {
        return Ok(Value::Null);
    }
    super::map_runtime::invoke(
        json!({"action":"apply-ui","plan":plan,
        "archiveScript":include_str!("../../../scripts/archive_test_package.py")}),
        staging,
    )
}

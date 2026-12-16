//! Rebase verified, precompiled archive members onto the selected installation.
use crate::*;
pub const EXTENSION: &str = "org.openscp.bundled-runtime";
/// A bundled file is a candidate, not a dependency declaration.
pub fn ui_capability(name: &str) -> Option<&'static str> {
    match name {
        "000_LauncherTweak.package" => Some(crate::map_ui::EXTENSION),
        "openscp-panel-runtime-v1.package" => Some(crate::panel::EXTENSION),
        _ => None,
    }
}

pub fn panel_candidate(bundle: &Value) -> Option<&Value> {
    bundle["ui"].as_array()?.iter().find(|row| row["name"] == crate::panel::PROVIDER)
}

pub(crate) fn extract_panel(
    path: &Path,
    expected: &str,
    staging: &Path,
    limits: &scmod::Limits,
    context: &scmod::OperationContext,
    bindings: &std::collections::BTreeSet<u32>,
) -> Result<Value, String> {
    check_file(path)?;
    let mut archive = scmod::verify(fs::File::open(path).map_err(error)?, limits, context).map_err(error)?;
    if archive.report().archive_sha256.as_str() != expected { return Err("archive_changed".into()); }
    crate::security::inspect(archive.manifest(), archive.report().archive_sha256.as_str())?;
    let manifest = archive.manifest();
    let bundle = manifest.extensions.get(EXTENSION).ok_or("Missing provider")?;
    let mut row = panel_candidate(bundle).ok_or("Missing panel candidate")?.clone();
    let member = row["candidate"].as_str().ok_or("Missing panel member")?.to_owned();
    if bundle["version"] != 1 || !manifest.files.iter().any(|f| {
        f.path == member && f.role == "bundled-runtime" && f.target == scmod::manifest::Target::None
            && row["sha256"] == f.sha256.as_str()
    }) {
        return Err("Invalid provider declaration".into());
    }
    let relative = "payload/runtime/resolved-panel.package";
    let candidate = staging.join(relative);
    fs::create_dir_all(staging.join("payload/runtime")).map_err(error)?;
    check_file(&candidate)?;
    let mut file = fs::File::create(&candidate).map_err(error)?;
    archive.copy_file(&member, &mut file, context).map_err(error)?;
    drop(file);
    crate::panel::satisfies(&candidate, bindings)?;
    row["candidate"] = json!(relative);
    Ok(row)
}

/// Known installation-relative providers. The mutable native map selection
/// lives in the instance configuration and is not an owned binary.
pub const PROVIDERS: &[(&str, &str)] = &[
    (crate::map_ui::EXTENSION, "SimCityData/000_00000_000_000_OpenSCP_MapUI.package"),
    (crate::panel::EXTENSION, "SimCityData/openscp-panel-runtime-v1.package"),
    (crate::map_ui::EXTENSION, "SimCityData/000_LauncherTweak.package"),
    (crate::map_runtime::EXTENSION, "SimCity/SimCity-HalfCoast-8192-Frontage.exe"),
    (crate::native_8k::EXTENSION, "SimCity/d3d9.dll"),
];

/// Legacy exporters bundled a panel overlay even for maps with no panel bindings.
/// Select providers by declared capabilities, independently of content_kinds.
pub(crate) fn prepare_archive(
    bundle: &Value,
    files: &[Value],
    extensions: &std::collections::BTreeMap<String, Value>,
    panel: bool,
    directory: &Path,
    staging: &Path,
) -> Result<InstallPlan, String> {
    if let Some(cards) = extensions.get(crate::map_ui::EXTENSION)
        && bundle["ui"].as_array().is_some_and(|rows| rows.len() == 2)
    {
        return crate::map_ui::install(bundle, files, cards, directory, staging, panel);
    }
    let mut selected = bundle.clone();
    let cards = extensions.get(crate::map_ui::EXTENSION);
    let launcher = directory.join("000_LauncherTweak.package");
    let has_launcher = bundle["ui"].as_array().is_some_and(|rows| {
        rows.iter()
            .any(|row| row["name"] == "000_LauncherTweak.package")
    });
    let merge = cards.is_some() && (launcher.is_file() || !has_launcher);
    if let Some(rows) = selected["ui"].as_array_mut() {
        rows.retain(|row| match row["name"].as_str().and_then(ui_capability) {
            Some(crate::panel::EXTENSION) => panel,
            Some(crate::map_ui::EXTENSION) => cards.is_some() && !merge,
            _ => true, // Let prepare reject unknown targets.
        });
    }
    let mut plan = prepare(&selected, directory, staging)?;
    if panel && let Some(row) = panel_candidate(&selected) {
        let required = crate::panel::bindings(files)?;
        if !required.is_empty() {
            let path = staging.join(row["candidate"].as_str().ok_or("Missing panel member")?);
            crate::panel::satisfies(&path, &required)?;
        }
    }
    if merge {
        check_file(&launcher)?;
        let before = if launcher.is_file() {
            Some(digest(&fs::read(&launcher).map_err(error)?))
        } else {
            None
        };
        if plan.ui.is_null() {
            plan.ui = json!([]);
        }
        let ui = crate::map_ui::prepare(files, cards, directory, staging)?;
        let rows = ui.as_array().ok_or("mapEditor.runtimeUiInvalid")?;
        for row in rows {
            if row["name"] != "000_LauncherTweak.package"
                || row["previousSha256"].as_str() != before.as_deref()
            {
                return Err("mapEditor.runtimeChanged".into());
            }
            plan.backups.push(backup(
                launcher.clone(),
                before.as_deref(),
                row["sha256"].as_str().ok_or("Missing merged UI hash")?,
            )?);
            plan.ui
                .as_array_mut()
                .ok_or("Invalid UI plan")?
                .push(row.clone());
        }
    }
    Ok(plan)
}

pub fn prepare(bundle: &Value, directory: &Path, staging: &Path) -> Result<InstallPlan, String> {
    if bundle["version"] != 1 {
        return Err("unsupported_bundled_runtime".into());
    }
    let mut runtime = bundle["runtime"].clone();
    let member = |value: &Value| -> Result<PathBuf, String> {
        let name = value.as_str().ok_or("Missing bundled member")?;
        if !name.starts_with("payload/runtime/") || name.contains("..") || name.contains('\\') {
            return Err("Invalid bundled member".into());
        }
        let path = staging.join(name);
        check_file(&path)?;
        Ok(path)
    };
    let mut backups = vec![];
    if !runtime.is_null() {
        let candidate = member(&runtime["candidate"])?;
        let baseline = member(&runtime["baselineCandidate"])?;
        runtime = crate::runtime_native::bundled_plan(&runtime, &candidate, &baseline, directory)?;
        if runtime["changed"] == true || runtime["sourceSha256"].is_string() {
            backups.push(backup(
                PathBuf::from(runtime["executable"].as_str().ok_or("Missing executable")?),
                runtime["sourceSha256"].as_str(),
                runtime["sha256"].as_str().ok_or("Missing runtime hash")?,
            )?);
        }
    }
    let mut ui = bundle["ui"].clone();
    for row in ui.as_array_mut().into_iter().flatten() {
        let name = row["name"].as_str().ok_or("Missing UI name")?.to_owned();
        if ![
            "000_LauncherTweak.package",
            "openscp-panel-runtime-v1.package",
        ]
        .contains(&name.as_str())
        {
            return Err("Invalid shared UI target".into());
        }
        let candidate = member(&row["candidate"])?;
        let bytes = fs::read(&candidate).map_err(error)?;
        if row["sha256"] != digest(&bytes) {
            return Err("Bundled UI hash mismatch".into());
        }
        let target = directory.join(name);
        check_file(&target)?;
        let previous = if target.is_file() {
            Some(digest(&fs::read(&target).map_err(error)?))
        } else {
            None
        };
        if previous.as_deref().is_some_and(|p| {
            Some(p) != row["sha256"].as_str() && Some(p) != row["baseSha256"].as_str()
        }) {
            return Err("shared_runtime_conflict_rebuild_bundle".into());
        }
        backups.push(backup(
            target,
            previous.as_deref(),
            row["sha256"].as_str().unwrap(),
        )?);
        row["candidate"] = json!(candidate);
        row["directory"] = json!(directory);
        row["previousSha256"] = json!(previous);
    }
    let receipt = if !runtime.is_null() {
        let path = directory
            .parent()
            .ok_or("Missing game root")?
            .join(".openscp-map-runtime.json");
        check_file(&path)?;
        let bytes=serde_json::to_vec_pretty(&json!({"format":"openscp.map-runtime/1","executable":runtime["executable"],"sha256":runtime["sha256"],"environments":runtime["environments"]})).map_err(error)?;
        let previous = if path.is_file() {
            Some(digest(&fs::read(&path).map_err(error)?))
        } else {
            None
        };
        backups.push(backup(path.clone(), previous.as_deref(), &digest(&bytes))?);
        Some((path, bytes))
    } else {
        None
    };
    Ok(InstallPlan {
        runtime,
        ui,
        backups,
        receipt,
        game_root: directory.parent().ok_or("Missing game root")?.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_ui_reuses_one_name_and_rejects_unknown_existing_bytes() {
        let root = PathBuf::from(std::env::var_os("TMP").expect("tests require project TMP"))
            .join(format!("bundled-ui-{}", std::process::id()));
        let game = root.join("SimCityData");
        let staging = root.join("stage");
        fs::create_dir_all(&game).unwrap();
        fs::create_dir_all(staging.join("payload/runtime")).unwrap();
        let bytes = dbpf::write_uncompressed_overlay(&[]).unwrap();
        let name = "openscp-panel-runtime-v1.package";
        fs::write(staging.join("payload/runtime").join(name), &bytes).unwrap();
        let bundle = json!({"version":1,"runtime":null,"ui":[{"name":name,"candidate":format!("payload/runtime/{name}"),"sha256":digest(&bytes)}]});
        let plan = prepare(&bundle, &game, &staging).unwrap();
        transaction(&plan, &staging, || Ok(())).unwrap();
        let plan = prepare(&bundle, &game, &staging).unwrap();
        transaction(&plan, &staging, || Ok(())).unwrap();
        assert_eq!(fs::read_dir(&game).unwrap().count(), 1);
        fs::write(game.join(name), b"foreign runtime").unwrap();
        assert!(prepare(&bundle, &game, &staging).is_err());
        assert_eq!(fs::read(game.join(name)).unwrap(), b"foreign runtime");
    }
}

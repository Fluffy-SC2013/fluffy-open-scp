//! Share one effective launcher/panel provider across independently named maps.
//! Transfer only the authored card; merge against the target at install time.
use super::*;
pub use crate::region_totals::region_totals;
use dbpf::{OverlayEntry, Package, ResourceId};
pub const EXTENSION: &str = "org.openscp.map-ui";

pub fn prepare(
    files: &[Value],
    declared: Option<&Value>,
    directory: &Path,
    staging: &Path,
) -> Result<Value, String> {
    match validated_cards(files, declared)? {
        Some(cards) => build(cards, directory, staging),
        None => Ok(Value::Null),
    }
}

fn validated_cards<'a>(
    files: &[Value],
    declared: Option<&'a Value>,
) -> Result<Option<&'a [Value]>, String> {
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
        return Ok(None);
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
    if names != templates || names.windows(2).any(|n| n[0] == n[1]) {
        return Err(error("mapEditor.runtimeUiInvalid"));
    }
    Ok(Some(cards))
}

pub(crate) const PRIORITY: &str = "000_00000_000_000_OpenSCP_MapUI.package";
const LAUNCHER: &str = "000_LauncherTweak.package";
const PANEL: &str = "openscp-panel-runtime-v1.package";

fn script_id(instance: u32) -> ResourceId {
    ResourceId {
        type_id: 0x67771f5c,
        group: 0x40464200,
        instance,
    }
}

fn read_script(package: &Package, id: ResourceId) -> Result<Vec<u8>, String> {
    package
        .read(package.entry(id).ok_or("mapEditor.runtimeUiInvalid")?)
        .map_err(error)
}

fn merge(original: &[u8], cards: &[Value], game: bool) -> Result<Vec<u8>, String> {
    let original = crate::panel::runtime_bundle::normalize_native_prefix_edit(original)?;
    let bundled = crate::panel::runtime_bundle::inspect(&original).is_ok();
    let mut script = String::from_utf8(
        crate::panel::runtime_bundle::base(&original)
            .map_err(|e| format!("{e}: {}", crate::digest(&original)))?,
    )
    .map_err(error)?;
    for card in cards {
        let template = card["template"]
            .as_str()
            .ok_or_else(|| error("mapEditor.runtimeUiInvalid"))?;
        script = crate::identity::merge_template_card(
            &script,
            template,
            card["body"]
                .as_str()
                .ok_or_else(|| error("mapEditor.runtimeUiInvalid"))?,
        )
        .map_err(error)?;
        if game {
            script = crate::identity::template_trade_scope(&script, template).map_err(error)?;
            script = region_totals(&script, template)?;
        }
    }
    if bundled {
        script = String::from_utf8(crate::panel::runtime_bundle::replace_base(
            &original,
            script.as_bytes(),
        )?)
        .map_err(error)?;
    }
    for card in cards {
        let name = card["template"].as_str().ok_or("Invalid map identity")?;
        if crate::identity::template_card(&script, name)?
            != card["body"].as_str().ok_or("Missing card")?
        {
            return Err("mapEditor.runtimeUiInvalid".into());
        }
    }
    Ok(script.into_bytes())
}

fn build(cards: &[Value], directory: &Path, staging: &Path) -> Result<Value, String> {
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
        } else if directory.join(fallback).is_file() {
            directory.join(fallback)
        } else {
            staging.join("payload/runtime").join(name)
        })
        .map_err(error)?;
        let id = script_id(instance);
        let original = read_script(&source, id)?;
        let script =
            String::from_utf8(merge(&original, cards, instance == 0x7ccc548c)?).map_err(error)?;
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
        plan.push(json!({"name":name,"directory":directory,"candidate":candidate,"sha256":crate::digest(&bytes),
            "previousSha256":if existing{Some(crate::digest(&fs::read(&target).map_err(error)?))}else{None}}));
    }
    Ok(json!(plan))
}

pub fn apply(plan: &Value, staging: &Path) -> Result<Value, String> {
    if plan.is_null() || plan.as_array().is_some_and(Vec::is_empty) {
        return Ok(Value::Null);
    }
    super::map_runtime::invoke(json!({"action":"apply-ui","plan":plan}), staging)
}

// A map owns its card, never the other maps or building bindings in the author's UI.
pub(crate) fn install(
    bundle: &Value,
    files: &[Value],
    declared: &Value,
    directory: &Path,
    staging: &Path,
    panel_requested: bool,
) -> Result<InstallPlan, String> {
    let incoming = validated_cards(files, Some(declared))?.ok_or("Missing map template")?;
    let mut selected = bundle.clone();
    let rows = selected["ui"].take();
    let rows = rows.as_array().ok_or("Missing map UI")?;
    if rows.len() != 2 {
        return Err("Invalid bundled map UI".into());
    }
    for (name, instance) in [(LAUNCHER, 0x696447ea), (PANEL, 0x7ccc548c)] {
        let row = rows
            .iter()
            .find(|r| r["name"] == name)
            .ok_or("Missing map UI provider")?;
        let member = format!("payload/runtime/{name}");
        if row["candidate"] != member {
            return Err("Invalid bundled map UI member".into());
        }
        let path = staging.join(member);
        check_file(&path)?;
        if row["sha256"] != digest(&fs::read(&path).map_err(error)?) {
            return Err("Bundled UI hash mismatch".into());
        }
        let bytes = read_script(&Package::open(path).map_err(error)?, script_id(instance))?;
        let text = std::str::from_utf8(&bytes).map_err(error)?;
        for card in incoming {
            if crate::identity::template_card(
                text,
                card["template"].as_str().ok_or("Invalid map template")?,
            )? != card["body"].as_str().ok_or("Missing card")?
            {
                return Err("Bundled map card mismatch".into());
            }
        }
    }
    let mut plan = crate::bundled::prepare(&selected, directory, staging)?;

    // Older launchers registered maps on only one side. Recover their cards before
    // composing either script. The new archive wins for the same identity.
    let mut union = std::collections::BTreeMap::new();
    let mut filter = None;
    let mut shadow = false;
    let mut paths = vec![];
    for entry in fs::read_dir(directory).map_err(error)? {
        let path = entry.map_err(error)?.path();
        let Some(name) = path.file_name().and_then(|v| v.to_str()) else {
            continue;
        };
        if name.starts_with("000_00000_")
            && name.ends_with("_Launcher.package")
            && name.contains("_OpenSCP_")
        {
            shadow = true;
            paths.push((path, 0x696447ea));
        } else if let Some(hash) = name
            .strip_prefix("000_00000_OpenSCP_")
            .and_then(|v| v.strip_suffix(".package"))
        {
            if hash.len() != 64 {
                continue;
            }
            check_file(&path)?;
            if digest(&fs::read(&path).map_err(error)?) != hash {
                return Err("Modified picture filter".into());
            }
            let package = Package::open(&path).map_err(error)?;
            if [0x696447ea, 0x7ccc548c]
                .iter()
                .any(|&i| package.entry(script_id(i)).is_some())
            {
                if filter.is_some() {
                    return Err("Multiple picture filter UI providers".into());
                }
                filter = Some(package);
                shadow = true;
            }
        }
    }
    paths.sort();
    for (name, instance) in [(PANEL, 0x7ccc548c), (LAUNCHER, 0x696447ea)] {
        let path = directory.join(name);
        if path.is_file() {
            paths.push((path, instance));
        }
    }
    for (path, instance) in paths {
        check_file(&path)?;
        let bytes = read_script(&Package::open(path).map_err(error)?, script_id(instance))?;
        let text = std::str::from_utf8(&bytes).map_err(error)?;
        for (pos, _) in text.match_indices(":{Enabled:1,regionName:") {
            let name = text[..pos]
                .rsplit(|c: char| !c.is_ascii_alphanumeric())
                .next()
                .unwrap_or("");
            if name.starts_with("OpenSCP") {
                union.insert(
                    name.to_owned(),
                    json!({"template":name,"body":crate::identity::template_card(text,name)?}),
                );
            }
        }
    }
    for card in incoming {
        union.insert(
            card["template"]
                .as_str()
                .ok_or("Invalid map identity")?
                .to_owned(),
            card.clone(),
        );
    }
    let cards: Vec<_> = union.into_values().collect();
    let mut ui = build(&cards, directory, staging)?;
    if panel_requested {
        crate::panel::prepare(files, directory, staging, &mut ui)?;
    }
    let rows = ui.as_array_mut().ok_or("Invalid map UI plan")?;
    let target = directory.join(PRIORITY);
    if shadow || target.is_file() || (!panel_requested && rows.iter().any(|r| r["name"] == PANEL)) {
        check_file(&target)?;
        let mut output = vec![];
        for (name, instance) in [(LAUNCHER, 0x696447ea), (PANEL, 0x7ccc548c)] {
            let id = script_id(instance);
            let path = rows
                .iter()
                .find(|r| r["name"] == name)
                .and_then(|r| r["candidate"].as_str())
                .map(PathBuf::from)
                .unwrap_or_else(|| directory.join(name));
            let bytes = if let Some(pkg) = filter.as_ref().filter(|pkg| pkg.entry(id).is_some()) {
                merge(&read_script(pkg, id)?, &cards, name == PANEL)?
            } else {
                read_script(&Package::open(path).map_err(error)?, id)?
            };
            output.push(OverlayEntry::new(id, bytes));
        }
        let bytes = dbpf::write_uncompressed_overlay(&output).map_err(error)?;
        let previous = if target.is_file() {
            Some(digest(&fs::read(&target).map_err(error)?))
        } else {
            None
        };
        let hash = digest(&bytes);
        if previous.as_ref() != Some(&hash) {
            let candidate = staging.join(PRIORITY);
            fs::write(&candidate, bytes).map_err(error)?;
            rows.push(json!({"name":PRIORITY,"candidate":candidate,"directory":directory,"sha256":hash,"previousSha256":previous}));
        }
    }
    // Publish the merged Game.js in the map overlay. Maps without a panel
    // dependency must not replace or take ownership of the building provider.
    if !panel_requested {
        rows.retain(|row| row["name"] != PANEL);
    }
    for row in rows {
        plan.backups.push(backup(
            directory.join(row["name"].as_str().ok_or("Missing UI name")?),
            row["previousSha256"].as_str(),
            row["sha256"].as_str().ok_or("Missing UI hash")?,
        )?);
    }
    plan.ui = ui;
    Ok(plan)
}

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

pub(crate) fn validated_cards<'a>(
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
// UI Fast sorts ahead of all 000_ providers. Compose over it, never edit it.
pub(crate) const FAST_PRIORITY: &str = "!!OpenSCP_MapUI.package";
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

// IsBigMap infers scale from offsets. A centred 8 km box would send sites
// through a 2048 m square instead of the half-canvas artwork's 16384 m frame.
// Use the game's big-map transform, leaving world coordinates untouched.
fn project_city_box(script: &mut String) -> Result<(), String> {
    const METHOD: &str = "IsometricMapController.prototype.IsBigMap=function(";
    const FIX: &str = concat!(
        "/*OpenSCP.centeredBox.v1*/",
        "var osRegion=this.mRegionData||{},osTemplate=osRegion.template||osRegion,",
        "osMap=osRegion.map||{},osCities=osMap.cities||[],osCity=osCities[0];",
        "if(this.osFullBox)this.mIsBigMap=false;",
        "this.osFullBox=/^OpenSCPMap[0-9a-f]{16}$/i.test(osTemplate.name)",
        "&&osCities.length===1&&String(osCity.uid)==='1026'&&+osCity.x===0&&+osCity.y===0",
        "&&((+osTemplate.width===4&&+osTemplate.height===4)",
        "||(osTemplate.width==null&&osTemplate.height==null&&osMap.greatWorks&&osMap.greatWorks.length>0));",
        "if(this.osFullBox)return this.mIsBigMap=true;"
    );
    let Some(start) = script.find(METHOD) else {
        return if script.contains("IsometricMapController.prototype.DrawCityPlates") {
            Err("mapEditor.runtimeUiInvalid".into())
        } else {
            Ok(())
        };
    };
    let body = start + script[start..].find('{').ok_or("mapEditor.runtimeUiInvalid")? + 1;
    if !script[body..].starts_with(FIX) {
        script.insert_str(body, FIX);
    }
    Ok(())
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
    if !game {
        project_city_box(&mut script)?;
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

fn is_hex_64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_content_addressed_openscp(name: &str) -> bool {
    name.strip_prefix("OpenSCP_")
        .and_then(|v| v.strip_suffix(".package"))
        .is_some_and(is_hex_64)
}

fn collect_cards(text: &str, union: &mut std::collections::BTreeMap<String, Value>) -> Result<(), String> {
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
    Ok(())
}

fn compose_overlay_script(
    base_script: &[u8],
    cards: &[Value],
    game: bool,
    panel_bundled: bool,
) -> Result<Vec<u8>, String> {
    let merged = merge(base_script, cards, game)?;
    if game && panel_bundled && crate::panel::runtime_bundle::inspect(&merged).is_err() {
        crate::panel::runtime_bundle::compose(&merged)
    } else {
        Ok(merged)
    }
}

fn valid_locale_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 32
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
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

    let ui = effective_ui(files, incoming, directory, staging, panel_requested)?;
    let rows = ui.as_array().ok_or("Invalid map UI plan")?;
    for row in rows {
        let row_dir = row["directory"]
            .as_str()
            .map(PathBuf::from)
            .unwrap_or_else(|| directory.to_path_buf());
        plan.backups.push(backup(
            row_dir.join(row["name"].as_str().ok_or("Missing UI name")?),
            row["previousSha256"].as_str(),
            row["sha256"].as_str().ok_or("Missing UI hash")?,
        )?);
    }
    plan.ui = ui;
    Ok(plan)
}

// Bundled SCMOD and direct project installs resolve the same winning scripts.
// Archive creation still bundles only the two portable providers.
pub(crate) fn effective_ui(
    files: &[Value],
    incoming: &[Value],
    directory: &Path,
    staging: &Path,
    panel_requested: bool,
) -> Result<Value, String> {
    // Older launchers registered maps on only one side. Recover their cards before
    // composing either script. The new archive wins for the same identity.
    // Also detect third-party localization / UI packages in SimCityData (priority -1000)
    // and SimCityData/Locale/<lang> (priority 0 > -1000) that would otherwise shadow
    // 000_LauncherTweak.package or openscp-panel-runtime-v1.package at runtime.
    let mut union = std::collections::BTreeMap::new();
    let mut filter = None;
    let mut shadow = false;
    let mut paths = vec![];
    let mut external_launcher: Vec<(String, PathBuf)> = Vec::new();
    let mut external_panel: Vec<(String, PathBuf)> = Vec::new();
    let priority_lower = PRIORITY.to_ascii_lowercase();
    let fast_target = directory.join(FAST_PRIORITY);
    check_file(&fast_target)?;
    let mut fast = None;
    let launcher_lower = LAUNCHER.to_ascii_lowercase();
    let panel_lower = PANEL.to_ascii_lowercase();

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
            if !is_hex_64(hash) {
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
        } else {
            let lower = name.to_ascii_lowercase();
            if !lower.ends_with(".package")
                || lower == priority_lower
                || lower.eq_ignore_ascii_case(FAST_PRIORITY)
                || lower == launcher_lower
                || lower == panel_lower
                || lower == "simcity_app.package"
                || lower == "simcity_game.package"
                || is_content_addressed_openscp(name)
                || lower >= panel_lower
            {
                continue;
            }
            check_file(&path)?;
            if !path.is_file() {
                continue;
            }
            let Ok(package) = Package::open(&path) else {
                continue;
            };
            if lower.starts_with("!openscp_uifast_")
                && [0x696447ea, 0x7ccc548c].iter().any(|&i| package.entry(script_id(i)).is_some())
            {
                for instance in [0x696447ea, 0x7ccc548c] {
                    let bytes = read_script(&package, script_id(instance))?;
                    if !std::str::from_utf8(&bytes).map_err(error)?.contains("OpenSCP UI Fast") {
                        return Err(format!("shadowed_map_ui_provider: {name}"));
                    }
                    paths.push((path.clone(), instance));
                }
                if fast.replace(package).is_some() {
                    return Err("Multiple UI Fast providers".into());
                }
                shadow = true;
                continue;
            }
            if lower < launcher_lower && package.entry(script_id(0x696447ea)).is_some() {
                if lower < priority_lower {
                    return Err(format!("shadowed_map_ui_provider: {name}"));
                }
                shadow = true;
                external_launcher.push((lower.clone(), path.clone()));
                paths.push((path.clone(), 0x696447ea));
            }
            if lower < panel_lower && package.entry(script_id(0x7ccc548c)).is_some() {
                if lower < priority_lower {
                    return Err(format!("shadowed_map_ui_provider: {name}"));
                }
                shadow = true;
                external_panel.push((lower, path.clone()));
                paths.push((path, 0x7ccc548c));
            }
        }
    }
    external_launcher.sort_by(|a, b| a.0.cmp(&b.0));
    external_panel.sort_by(|a, b| a.0.cmp(&b.0));

    for existing_priority in [directory.join(PRIORITY), fast_target.clone()] {
        if !existing_priority.is_file() {
            continue;
        }
        check_file(&existing_priority)?;
        let pkg = Package::open(&existing_priority).map_err(error)?;
        for instance in [0x7ccc548c, 0x696447ea] {
            if pkg.entry(script_id(instance)).is_some() {
                paths.push((existing_priority.clone(), instance));
            }
        }
    }

    let mut locale_dirs = Vec::new();
    let locale_root = directory.join("Locale");
    check_file(&locale_root)?;
    if locale_root.is_dir() {
        for entry in fs::read_dir(&locale_root).map_err(error)? {
            let entry = entry.map_err(error)?;
            let path = entry.path();
            check_file(&path)?;
            let Some(tag) = path.file_name().and_then(|v| v.to_str()) else {
                continue;
            };
            if path.is_dir() && valid_locale_tag(tag) {
                let locale_priority = path.join(PRIORITY);
                if locale_priority.is_file() {
                    check_file(&locale_priority)?;
                    let pkg = Package::open(&locale_priority).map_err(error)?;
                    for instance in [0x7ccc548c, 0x696447ea] {
                        if pkg.entry(script_id(instance)).is_some() {
                            paths.push((locale_priority.clone(), instance));
                        }
                    }
                }
                locale_dirs.push((tag.to_owned(), path));
            }
        }
        locale_dirs.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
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
        if let Ok(text) = std::str::from_utf8(&bytes) {
            let _ = collect_cards(text, &mut union);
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

    let resolved_script = |rows: &[Value], name: &str, instance: u32| -> Result<Vec<u8>, String> {
        let path = rows
            .iter()
            .find(|r| r["name"] == name)
            .and_then(|r| r["candidate"].as_str())
            .map(PathBuf::from)
            .unwrap_or_else(|| directory.join(name));
        read_script(&Package::open(path).map_err(error)?, script_id(instance))
    };
    let panel_bundled = resolved_script(rows, PANEL, 0x7ccc548c)
        .is_ok_and(|bytes| crate::panel::runtime_bundle::inspect(&bytes).is_ok());

    // Refresh a previous high-priority overlay even after UI Fast is removed.
    let priority = if fast.is_some() || fast_target.is_file() {
        FAST_PRIORITY
    } else {
        PRIORITY
    };
    let target = directory.join(priority);
    if shadow || target.is_file() || (!panel_requested && rows.iter().any(|r| r["name"] == PANEL)) {
        check_file(&target)?;
        let mut output = vec![];
        for (name, instance, external) in [
            (LAUNCHER, 0x696447ea, external_launcher.first()),
            (PANEL, 0x7ccc548c, external_panel.first()),
        ] {
            let id = script_id(instance);
            let default_bytes = resolved_script(rows, name, instance)?;
            let bytes = if let Some(pkg) = &fast {
                // A fallback here would silently drop UI Fast's own patches.
                compose_overlay_script(&read_script(pkg, id)?, &cards, name == PANEL, panel_bundled)?
            } else if let Some(pkg) = filter.as_ref().filter(|pkg| pkg.entry(id).is_some()) {
                compose_overlay_script(&read_script(pkg, id)?, &cards, name == PANEL, panel_bundled)?
            } else if let Some((_, ext_path)) = external {
                let ext_pkg = Package::open(ext_path).map_err(error)?;
                let ext_raw = read_script(&ext_pkg, id)?;
                compose_overlay_script(&ext_raw, &cards, name == PANEL, panel_bundled)
                    .unwrap_or(default_bytes)
            } else {
                default_bytes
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
            let candidate = staging.join(priority);
            fs::write(&candidate, bytes).map_err(error)?;
            rows.push(json!({"name":priority,"candidate":candidate,"directory":directory,"sha256":hash,"previousSha256":previous}));
        }
    }

    // SimCityData/Locale/<lang>/*.package registers at priority 0 (> -1000 for SimCityData).
    // When a localization pack in Locale/<lang> overrides 0x696447ea or 0x7ccc548c, emit a
    // matching priority-0 overlay inside that locale directory preserving localized strings.
    for (tag, locale_dir) in locale_dirs {
        let mut locale_packages = Vec::new();
        for entry in fs::read_dir(&locale_dir).map_err(error)? {
            let path = entry.map_err(error)?.path();
            let Some(name) = path.file_name().and_then(|v| v.to_str()) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            if !lower.ends_with(".package")
                || lower == priority_lower
                || lower == "preload.package"
            {
                continue;
            }
            check_file(&path)?;
            if path.is_file() {
                locale_packages.push((lower, name.to_owned(), path));
            }
        }
        locale_packages.sort_by(|a, b| a.0.cmp(&b.0));
        let mut loc_launcher: Option<Vec<u8>> = None;
        let mut loc_panel: Option<Vec<u8>> = None;
        for (lower, orig_name, path) in &locale_packages {
            let Ok(pkg) = Package::open(path) else {
                continue;
            };
            if loc_launcher.is_none() && pkg.entry(script_id(0x696447ea)).is_some() {
                if *lower < priority_lower {
                    return Err(format!("shadowed_map_ui_provider: Locale/{tag}/{orig_name}"));
                }
                loc_launcher = Some(read_script(&pkg, script_id(0x696447ea))?);
            }
            if loc_panel.is_none() && pkg.entry(script_id(0x7ccc548c)).is_some() {
                if *lower < priority_lower {
                    return Err(format!("shadowed_map_ui_provider: Locale/{tag}/{orig_name}"));
                }
                loc_panel = Some(read_script(&pkg, script_id(0x7ccc548c))?);
            }
        }
        let locale_target = locale_dir.join(PRIORITY);
        check_file(&locale_target)?;
        let existing_locale_pkg = if locale_target.is_file() {
            Some(Package::open(&locale_target).map_err(error)?)
        } else {
            None
        };
        if loc_launcher.is_none() && loc_panel.is_none() && existing_locale_pkg.is_none() {
            continue;
        }
        let mut locale_output = Vec::new();
        for (name, instance, winner) in [
            (LAUNCHER, 0x696447ea, loc_launcher),
            (PANEL, 0x7ccc548c, loc_panel),
        ] {
            let id = script_id(instance);
            if let Some(raw) = winner {
                let fallback = resolved_script(rows, name, instance)?;
                let bytes = compose_overlay_script(&raw, &cards, name == PANEL, panel_bundled)
                    .unwrap_or(fallback);
                locale_output.push(OverlayEntry::new(id, bytes));
            } else if existing_locale_pkg
                .as_ref()
                .is_some_and(|pkg| pkg.entry(id).is_some())
            {
                locale_output.push(OverlayEntry::new(id, resolved_script(rows, name, instance)?));
            }
        }
        if locale_output.is_empty() {
            continue;
        }
        let bytes = dbpf::write_uncompressed_overlay(&locale_output).map_err(error)?;
        let previous = if locale_target.is_file() {
            Some(digest(&fs::read(&locale_target).map_err(error)?))
        } else {
            None
        };
        let hash = digest(&bytes);
        if previous.as_ref() != Some(&hash) {
            let candidate = staging.join(format!("locale-{tag}-{PRIORITY}"));
            fs::write(&candidate, bytes).map_err(error)?;
            rows.push(json!({"name":PRIORITY,"candidate":candidate,"directory":locale_dir,"sha256":hash,"previousSha256":previous}));
        }
    }

    // Publish the merged Game.js in the map overlay. Maps without a panel
    // dependency must not replace or take ownership of the building provider.
    if !panel_requested {
        rows.retain(|row| row["name"] != PANEL);
    }
    Ok(ui)
}

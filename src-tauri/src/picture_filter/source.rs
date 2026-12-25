use super::*;
use sc_properties::locale::parse_string_table;
pub fn menu_keys(text: &str) -> Result<(std::ops::Range<usize>, Vec<u32>), String> {
    if text.contains("OpenSCP picture-filter registry") {
        return Err("filter_registry_conflict".into());
    }
    let at = text
        .find("kOptionPictureFilter={")
        .ok_or("filter_menu_invalid")?;
    let begin = at
        + text[at..]
            .find("optionStrings:\"")
            .ok_or("filter_menu_invalid")?;
    let keys_begin = begin + "optionStrings:\"".len();
    let end = keys_begin + text[keys_begin..].find('"').ok_or("filter_menu_invalid")?;
    let keys = text[keys_begin..end]
        .split_whitespace()
        .map(|s| {
            u32::from_str_radix(s.trim_start_matches("0x"), 16)
                .map_err(|_| "filter_menu_invalid".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let suffix = "\".split(\" \"),";
    if !text[end..].starts_with(suffix) || keys.len() != ORIGINAL_COUNT {
        return Err("filter_menu_invalid".into());
    }
    Ok((begin..end + suffix.len(), keys))
}
pub fn master_range(package: &Package) -> Result<usize, String> {
    let f = bag(package, MASTER)?;
    let ids = uints(&f, IDS)?;
    let start = uints(&f, STARTS)?;
    let end = uints(&f, ENDS)?;
    if ids.len() != start.len() || ids.len() != end.len() {
        return Err("filter_source_invalid".into());
    }
    let index = ids
        .iter()
        .position(|n| *n == OPTION)
        .ok_or("filter_source_invalid")?;
    if start[index] != 0 || end[index] != 21 {
        return Err("filter_registry_conflict".into());
    }
    Ok(index)
}
fn locale(path: &Path) -> Result<std::collections::HashMap<u32, String>, String> {
    let p = Package::open(path).map_err(|_| "filter_locale_missing")?;
    let e = p
        .entries()
        .iter()
        .find(|e| e.id.type_id == 0x0A98EAF0 && e.id.instance == 0xAD7B2086)
        .ok_or("filter_locale_missing")?;
    parse_string_table(&p.read(e).map_err(|e| e.to_string())?)
}
pub fn capture(root: &Path, payload: &Json) -> Result<Source, String> {
    let app_path = Path::new(payload["appPath"].as_str().ok_or("filter_source_missing")?);
    let app = Package::open(app_path).map_err(|e| e.to_string())?;
    master_range(&app)?;
    let tweak = app_path
        .parent()
        .unwrap_or(Path::new(""))
        .join("000_LauncherTweak.package");
    let menu_path = payload["menuPath"]
        .as_str()
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            if tweak.is_file() {
                tweak
            } else {
                app_path.to_path_buf()
            }
        });
    let menu_package = Package::open(&menu_path).map_err(|e| e.to_string())?;
    let menu = resource(&menu_package, MENU)?;
    let text = std::str::from_utf8(&menu).map_err(|_| "filter_menu_invalid")?;
    let (_, keys) = menu_keys(text)?;
    let en_path = locale_source::resolve(app_path, payload, "enPath", false);
    let zh_path = locale_source::resolve(app_path, payload, "zhPath", true);
    // A missing optional language uses editor defaults. An explicitly supplied invalid
    // package still fails visibly instead of silently discarding the user's choice.
    let en = en_path
        .as_deref()
        .map(locale)
        .transpose()?
        .unwrap_or_default();
    let zh = zh_path
        .as_deref()
        .map(locale)
        .transpose()?
        .unwrap_or_default();
    let paths = SourcePaths {
        app_path: app_path.to_string_lossy().into(),
        menu_path: menu_path.to_string_lossy().into(),
        en_path: en_path
            .map(|p| p.to_string_lossy().into())
            .unwrap_or_default(),
        zh_path: zh_path
            .map(|p| p.to_string_lossy().into())
            .unwrap_or_default(),
    };
    let names = keys
        .iter()
        .enumerate()
        .map(|(slot, key)| {
            let defaults = locale_source::fallback(slot);
            Names {
                en: en
                    .get(key)
                    .filter(|v| !v.trim().is_empty())
                    .cloned()
                    .unwrap_or(defaults.en),
                zh: zh
                    .get(key)
                    .filter(|v| !v.trim().is_empty())
                    .cloned()
                    .unwrap_or(defaults.zh),
            }
        })
        .collect();
    let mut entries = vec![
        OverlayEntry::new(MASTER, resource(&app, MASTER)?),
        OverlayEntry::new(MENU, menu),
    ];
    // The city loads a separate bundle. Preserve the installed panel provider's
    // complete script rather than replacing its hooks with the retail version.
    let directory = app_path.parent().ok_or("filter_source_missing")?;
    let panel = directory.join("openscp-panel-runtime-v1.package");
    let game = directory.join("SimCity_Game.package");
    let game = Package::open(if panel.is_file() { &panel } else { &game })
        .map_err(|_| "filter_source_missing:SimCity_Game.package")?;
    let game_menu = resource(&game, GAME_MENU)?;
    menu_keys(std::str::from_utf8(&game_menu).map_err(|_| "filter_menu_invalid")?)?;
    entries.push(OverlayEntry::new(GAME_MENU, game_menu));
    let mut textures = Vec::new();
    for slot in 0..21 {
        let id = profile(slot);
        let props = bag(&app, id)?;
        let t = props
            .values
            .iter()
            .find_map(|p| {
                if p.hash == CLUT {
                    if let Kind::Scalar(Value::Key(k)) = &p.kind {
                        Some(k.instance)
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
            .ok_or("filter_source_invalid")?;
        let raw = resource(&app, texture(t))?;
        lut::decoded(&raw)?;
        textures.push(t);
        entries.push(OverlayEntry::new(id, resource(&app, id)?));
        if !entries.iter().any(|e| e.id == texture(t)) {
            entries.push(OverlayEntry::new(texture(t), raw));
        }
    }
    let bytes = write_uncompressed_overlay(&entries).map_err(|e| e.to_string())?;
    let hash = digest(&bytes);
    let relative = format!("assets/picture_filter/source-{hash}.package");
    let path = safe_path(root, &relative)?;
    fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    if path.exists() {
        if fs::read(&path).map_err(|e| e.to_string())? != bytes {
            return Err("filter_source_changed".into());
        }
    } else {
        crate::atomic_fs::write_atomic(&path, &bytes, false).map_err(|e| e.to_string())?;
    }
    Ok(Source {
        paths: Some(paths),
        bundle: relative,
        revision: hash,
        names,
        keys,
        textures,
        menu_source: menu_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into(),
    })
}
pub fn open(root: &Path, source: &Source) -> Result<Package, String> {
    let path = safe_path(root, &source.bundle)?;
    if digest(&fs::read(&path).map_err(|_| "filter_source_missing")?) != source.revision {
        return Err("filter_source_changed".into());
    }
    let p = Package::open(path).map_err(|e| e.to_string())?;
    master_range(&p)?;
    let (_, keys) =
        menu_keys(std::str::from_utf8(&resource(&p, MENU)?).map_err(|_| "filter_menu_invalid")?)?;
    if keys != source.keys || source.textures.len() != 21 {
        return Err("filter_source_changed".into());
    }
    for slot in 0..21 {
        let f = bag(&p, profile(slot))?;
        let instance = f
            .values
            .iter()
            .find_map(|v| match v.scalar() {
                Some(Value::Key(k)) if v.hash == CLUT => Some(k.instance),
                _ => None,
            })
            .ok_or("filter_source_invalid")?;
        if instance != source.textures[slot] {
            return Err("filter_source_changed".into());
        }
        lut::decoded(&resource(&p, texture(instance))?)?;
    }
    Ok(p)
}

/// Extend legacy snapshots without reimporting CLUTs or changing authored data.
pub fn upgrade(root: &Path, source: &Source) -> Result<Option<Source>, String> {
    let package = open(root, source)?;
    if package.entry(GAME_MENU).is_some() {
        return Ok(None);
    }
    let paths = source.paths.as_ref().ok_or("filter_source_missing")?;
    let directory = Path::new(&paths.app_path).parent().ok_or("filter_source_missing")?;
    let panel = directory.join("openscp-panel-runtime-v1.package");
    let game = directory.join("SimCity_Game.package");
    let game = Package::open(if panel.is_file() { &panel } else { &game })
        .map_err(|_| "filter_source_missing:SimCity_Game.package")?;
    let menu = resource(&game, GAME_MENU)?;
    menu_keys(std::str::from_utf8(&menu).map_err(|_| "filter_menu_invalid")?)?;
    let mut entries = package.entries().iter().map(|entry| {
        package.read(entry).map(|data| OverlayEntry::new(entry.id, data)).map_err(|e| e.to_string())
    }).collect::<Result<Vec<_>, _>>()?;
    entries.push(OverlayEntry::new(GAME_MENU, menu));
    let bytes = write_uncompressed_overlay(&entries).map_err(|e| e.to_string())?;
    let mut updated = source.clone();
    updated.revision = digest(&bytes);
    updated.bundle = format!("assets/picture_filter/source-{}.package", updated.revision);
    let path = safe_path(root, &updated.bundle)?;
    if path.exists() {
        if fs::read(&path).map_err(|e| e.to_string())? != bytes { return Err("filter_source_changed".into()); }
    } else {
        crate::atomic_fs::write_atomic(&path, &bytes, false).map_err(|e| e.to_string())?;
    }
    Ok(Some(updated))
}

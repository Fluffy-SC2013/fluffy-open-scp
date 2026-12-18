//! Each authored child passes the regular saved-project compiler and its
//! written contract before we link its private menu and placement fields.
use super::super::{connector, schema_discovery, workbench_logic};
use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
pub(in crate::asset_build_m1) fn project_identity(root: &Path) -> Option<&str> {
    let name = root.file_name()?.to_str()?;
    (valid_id(name) && root.parent()?.file_name()? == "annexes").then_some(name)
}

// Child inputs have their own cache. A parent cache hit must never skip
// validation of a changed child document, picture, mask, panel or lower LOD.
pub(in crate::asset_build_m1) fn has_projects(root: &Path, doc: &str) -> bool {
    root.join("annexes").is_dir()
        || fs::read(root.join(doc))
            .ok()
            .and_then(|b| serde_json::from_slice::<Json>(&b).ok())
            .is_some_and(|d| {
                d.pointer("/editor/workbench/nearbyDraft")
                    .and_then(Json::as_array)
                    .is_some_and(|rows| rows.iter().any(|r| r.get("project").is_some()))
            })
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Prepared {
    path: PathBuf,
    pub(super) sha: String,
    pub(super) model: String,
    pub(super) title: String,
    instance: u32,
    panel: bool,
    pub(super) has_program: bool,
}
pub(super) fn prepare(root: &Path, folder: &str, game: Option<&Path>) -> Result<Prepared, String> {
    let dir = crate::mod_flow::safe_path(root, &format!("annexes/{folder}"))?;
    if project_identity(&dir).is_none() {
        return Err("invalid child project".into());
    }
    let raw = fs::read(project_file(&dir, "asset.lot.json")?).map_err(|e| e.to_string())?;
    let doc: Json = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if !parse(&doc)?.is_empty() {
        return Err("nested extensions are not supported".into());
    }
    let wb = &doc["editor"]["workbench"];
    let model = wb["assetPath"].as_str().ok_or("missing model")?;
    let model = package::digest(&fs::read(project_file(&dir, model)?).map_err(|e| e.to_string())?);
    let title = wb["menu"]["label"]
        .as_str()
        .ok_or("missing title")?
        .trim()
        .to_string();
    let schema = schema_discovery::discover_or_adapt(&dir)?;
    if schema.document != "asset.lot.json" {
        return Err("invalid child document".into());
    }
    let mut input: Json = serde_json::from_str(&schema.raw).map_err(|e| e.to_string())?;
    let compiled = workbench_logic::overlay_document_on_schema(&dir, &mut input, &schema.document)
        .map_err(|e| e.join(", "))?
        .ok_or("missing child logic")?;
    let has_program =
        compiled.labor.is_some() || !compiled.behaviors.is_empty() || compiled.mega_tower.is_some();
    let result = package::build_from_schema_for_installation(&dir, &input.to_string(), None, game)?;
    Ok(Prepared {
        path: result.path,
        sha: result.sha256,
        model,
        title,
        instance: result.menu_instance.ok_or("missing child menu")?,
        panel: result.requires_panel_runtime,
        has_program,
    })
}
pub(super) fn link(
    ctx: &mut BuildContext,
    row: &Annex,
    category: u32,
    child: &Prepared,
) -> Result<Built, String> {
    if package::digest(&fs::read(&child.path).map_err(|e| e.to_string())?) != child.sha {
        return Err("child changed during build".into());
    }
    let mut pool = connector::read_source(&child.path)?;
    let i = child.instance;
    let unit_id = id(UNIT_GROUP, i);
    let menu_id = id(MENU_GROUP, i);
    let lot_id = id(lot_group(), i);
    let mut unit = read(&pool, unit_id)?;
    let mut menu = read(&pool, menu_id)?;
    let mut lot = read(&pool, lot_id)?;
    if ctx.resources.contains_key(&unit_id) {
        return Err("duplicate child identity".into());
    }
    let gfx = read(&pool, id(GRAPHICS_UNIT_GROUP, i))?;
    let mut models = vec![];
    for h in 0x00F9EFBB..=0x00F9EFBE {
        let Some(Value::Key(k)) = gfx.get(h).and_then(|p| p.scalar()) else {
            return Err("missing child LOD".into());
        };
        models.push(ResourceId {
            type_id: k.type_id,
            group: k.group,
            instance: k.instance,
        });
    }
    let locked = row.mode != Mode::Nearby;
    set_array(&mut menu, MENU_CATEGORY, PropType::Key, vec![key(category)]);
    set_scalar(
        &mut menu,
        HASH_PARENT,
        PropType::Key,
        Value::Key(Key {
            type_id: PROPERTY_TYPE,
            group: 0x48E1_EB00,
            instance: PLOP_MENU_PARENT,
        }),
    );
    set_scalar(&mut menu, 0x09E683AC, PropType::Bool, Value::Bool(true));
    set_scalar(&mut menu, 0x0D92BEC2, PropType::Bool, Value::Bool(false));
    if locked {
        menu.values.retain(|p| p.hash != 0x0D2E72D9)
    } else {
        set_scalar(&mut menu, 0x0D2E72D9, PropType::Key, key(0xE0CD3122))
    }
    // An unconfigured draft inherits module services. Never give it a
    // standalone park business or display a fabricated tourist statistic.
    if !child.has_program {
        unit.values.retain(|p| {
            matches!(
                p.hash,
                0x08E17ED7 | 0x09FB78CB | 0x0A0209A2 | 0x0A8A41DA | 0x09AE19D7
            )
        });
        set_scalar(&mut unit, HASH_PARENT, PropType::Key, module_parent());
        menu.values
            .retain(|p| !matches!(p.hash, 0x0EB1FC05 | 0x0EB1FC22));
        if !child.panel {
            for h in [0x0CABB2FC, 0x0CAFBDC3] {
                set_array(
                    &mut lot,
                    h,
                    PropType::UInt32,
                    vec![Value::UInt32(0x5EB0017E)],
                );
            }
        }
    }
    if child.has_program {
        utilities::link(&mut unit, true)?;
    }
    unit.values
        .retain(|p| !matches!(p.hash, CATEGORY | 0x0E51C90F | 0x0EC5D62E));
    set_scalar(&mut unit, QUOTA, PropType::Key, key(MODULE_BINS[row.slot]));
    for (h, v) in [
        (GROUP_BARS, false),
        (MODULE, true),
        (0x09B8AD1B, true),
        (0x0F169C46, true),
        (0x0C8EE89B, true),
        (0x0C899F26, !locked),
        (0x0C899F2F, locked),
        (0x0C89E3EA, false),
    ] {
        set_scalar(&mut lot, h, PropType::Bool, Value::Bool(v));
    }
    set_scalar(
        &mut lot,
        0x0C8EE92F,
        PropType::Float,
        Value::Float(row.radius),
    );
    let mut buttons = controls(true, false);
    if child.has_program
        && let Ok(existing) = arrays(&lot, POPUP)
    {
        for item in existing {
            if !is_edit(item) && !buttons.contains(item) {
                buttons.push(item.clone())
            }
        }
    }
    set_array(&mut lot, POPUP, PropType::UInt32, buttons);
    let mut points = vec![];
    if locked {
        let (face, gap) = side(row.mode);
        check_wall(&lot, (face, gap))?;
        points.push((-face, gap))
    }
    sockets(&mut lot, ACTIVE, &points);
    sockets(&mut lot, RECEIVE, &outgoing(row.mode));
    pool.insert(unit_id, encode(&unit)?);
    pool.insert(menu_id, encode(&menu)?);
    pool.insert(lot_id, encode(&lot)?);
    let mut roots = vec![];
    let mut rasters = HashSet::new();
    let mut checks = vec![];
    for (rid, bytes) in pool {
        checks.push((rid, package::digest(&bytes)));
        roots.push(rid);
        if let Some(old) = ctx.resources.get(&rid) {
            if old != &bytes {
                return Err(format!("child resource collision {rid}"));
            }
            continue;
        }
        if rid.type_id == materials::raster_type() {
            rasters.insert(rid);
        }
        ctx.resources.insert(rid, bytes);
    }
    Ok(Built {
        instance: i,
        category,
        roots,
        rasters,
        models: models.try_into().map_err(|_| "invalid LOD count")?,
        slots: vec![],
        checks,
        authored: None,
        panel: child.panel,
    })
}

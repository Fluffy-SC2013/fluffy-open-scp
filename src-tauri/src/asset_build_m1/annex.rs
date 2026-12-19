//! Player-built extensions. Native evidence: docs/re/extension-building-placement-20261217.md.
use super::{
    connector::Resources,
    filesystem::project_file,
    lotm, materials,
    menu::*,
    native_profile,
    package::{self, LodModelIds},
    property_edit::{encode, set_array, set_scalar},
    scene::SceneDocument,
    stages::{BuildContext, synthesized_ground_exemplar},
    written_contract,
};
use crate::game_assets::count_limits::MODULE_BINS;
use dbpf::ResourceId;
use sc_properties::{Key, Kind, PropType, PropertyFile, Value};
use serde_json::{Value as Json, json};
use std::collections::HashSet;

#[path = "annex_project.rs"]
mod project;
#[path = "annex_utilities.rs"]
mod utilities;
pub(super) use project::{has_projects, project_identity};
use super::behavior_container_bars::GROUP_BARS;
const CATEGORY: u32 = 0x0AFE27CA;
const QUOTA: u32 = 0x0DF1467C;
const LIMIT: u32 = 0x0CC8BE51;
const MODULE: u32 = 0x0AFE2FEB;
const ACTIVE: u32 = 0x0A14EDB3;
const RECEIVE: u32 = 0x0A14EDB6;
const MENU_CATEGORY: u32 = 0x0DB9FC63;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
enum Mode {
    #[default]
    Nearby,
    Adjacent,
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Annex {
    slot: usize,
    name: String,
    model: String,
    #[serde(default)]
    scene: Option<String>,
    #[serde(default)]
    project: Option<String>,
    #[serde(skip)]
    prepared: Option<project::Prepared>,
    #[serde(skip)]
    scene_digest: Option<String>,
    radius: f32,
    limit: u32,
    #[serde(default)]
    mode: Mode,
    #[serde(skip)]
    digest: String,
}
pub(super) struct Built {
    instance: u32,
    category: u32,
    pub(super) roots: Vec<ResourceId>,
    pub(super) rasters: HashSet<ResourceId>,
    authored: Option<(SceneDocument, Resources, ResourceId)>,
    models: LodModelIds,
    slots: Vec<ResourceId>,
    checks: Vec<(ResourceId, String)>,
}

pub(super) fn parse(doc: &Json) -> Result<Vec<Annex>, String> {
    let Some(raw) = doc.pointer("/editor/workbench/nearbyDraft") else {
        return Ok(vec![]);
    };
    let rows: Vec<Annex> =
        serde_json::from_value(raw.clone()).map_err(|e| format!("ANNEX: {e}"))?;
    let mut names = HashSet::new();
    let mut slots = HashSet::new();
    let mut projects = HashSet::new();
    let mut sides = HashSet::new();
    for r in &rows {
        if r.project
            .as_ref()
            .is_some_and(|p| !project::valid_id(p) || !projects.insert(p))
            || r.slot >= MODULE_BINS.len()
            || !slots.insert(r.slot)
            || r.name.trim().is_empty()
            || !names.insert(r.name.trim())
            || !r.model.to_ascii_lowercase().ends_with(".lotm")
            || r.scene.as_ref().is_some_and(|s| {
                !s.starts_with("assets/scenes/")
                    || !s.ends_with(".json")
                    || s.contains([':', '\\'])
                    || s.split('/').any(|p| matches!(p, "" | "." | ".."))
            })
            || r.model.contains(':')
            || r.model
                .split(['/', '\\'])
                .any(|p| matches!(p, "" | "." | ".."))
            || !r.radius.is_finite()
            || r.radius <= 0.
            || !(1..=16777216).contains(&r.limit)
            || (matches!(r.mode, Mode::Left | Mode::Right)
                && (r.limit != 1 || !sides.insert(r.mode as u8)))
        {
            return Err(format!(
                "ANNEX {}: invalid model, range, limit or duplicate name/slot/side",
                r.name
            ));
        }
    }
    Ok(rows)
}

pub(super) fn fingerprint(ctx: &mut BuildContext) -> Result<(), String> {
    if let Some(scene) = ctx.scene_document.as_mut() {
        for row in &mut scene.annexes {
            if let Some(folder) = &row.project {
                let child = project::prepare(&ctx.root, folder, ctx.game_data.as_deref())
                    .map_err(|e| format!("ANNEX {}: {e}", row.name))?;
                ctx.source_hash
                    .push_str(&format!(":annex-project-v6:{}:{}", row.slot, child.sha));
                row.digest = child.model.clone();
                row.prepared = Some(child);
                continue;
            }
            let data = std::fs::read(project_file(&ctx.root, &row.model)?)
                .map_err(|e| format!("ANNEX {}: {e}", row.name))?;
            row.digest = package::digest(&data);
            if let Some(path) = &row.scene {
                let bytes =
                    std::fs::read(project_file(&ctx.root, path)?).map_err(|e| e.to_string())?;
                let digest = package::digest(&bytes);
                ctx.source_hash.push_str(&format!(":scene:{digest}"));
                row.scene_digest = Some(digest);
            }
            ctx.source_hash
                .push_str(&format!(":annex-v6:{}:{}", row.slot, row.digest));
        }
    }
    Ok(())
}

fn id(group: u32, instance: u32) -> ResourceId {
    ResourceId {
        type_id: PROPERTY_TYPE,
        group,
        instance,
    }
}
fn key(instance: u32) -> Value {
    Value::Key(Key {
        type_id: 0,
        group: 0,
        instance,
    })
}
fn read(pool: &Resources, id: ResourceId) -> Result<PropertyFile, String> {
    PropertyFile::parse(pool.get(&id).ok_or_else(|| format!("ANNEX missing {id}"))?)
        .map_err(|e| format!("ANNEX {id}: {e}"))
}
fn sockets(file: &mut PropertyFile, base: u32, patterns: &[(i32, i32)]) {
    // Flat module Lots must omit unused columns. A zero-length wire array is invalid.
    if patterns.is_empty() {
        file.values.retain(|p| p.hash != base && p.hash != base + 1);
        return;
    }
    let mut points = vec![];
    let mut faces = vec![];
    for &(side, gap) in patterns {
        for x in [0, gap] {
            points.push(Value::Vector2([x as f32, 0.]));
            faces.push(Value::Int32(side));
        }
    }
    set_array(file, base, PropType::Vector2, points);
    set_array(file, base + 1, PropType::Int32, faces);
}
fn side(mode: Mode) -> (i32, i32) {
    match mode {
        // Two-point spacing survives reflection and translation. Each fixed wing
        // has exactly one receiver. Only the chain repeats its own pattern.
        Mode::Adjacent => (2, 2),
        Mode::Left => (-1, 3),
        Mode::Right => (1, 1),
        Mode::Nearby => unreachable!(),
    }
}
fn outgoing(mode: Mode) -> Vec<(i32, i32)> {
    if mode == Mode::Adjacent {
        vec![side(mode)]
    } else {
        vec![]
    }
}
fn check_wall(lot: &PropertyFile, (face, gap): (i32, i32)) -> Result<(), String> {
    let Some(Kind::Array(boxes)) = lot.get(0x00F9EFBA).map(|p| &p.kind) else {
        return Err("ANNEX missing bounds".into());
    };
    let Some(Value::BoundingBox { min, max }) = boxes.first() else {
        return Err("ANNEX invalid bounds".into());
    };
    let axis = if face.abs() == 1 { 1 } else { 0 };
    if max[axis] - min[axis] < 8. * (gap + 1) as f32 || max[2] - min[2] < 8. {
        return Err(format!(
            "ANNEX side needs {} m wall span and 8 m height",
            8 * (gap + 1)
        ));
    }
    Ok(())
}

pub(super) fn compile(ctx: &mut BuildContext) -> Result<(), String> {
    let rows = ctx
        .scene_document
        .as_ref()
        .map(|s| s.annexes.clone())
        .unwrap_or_default();
    if rows.is_empty() {
        return Ok(());
    }
    let host = ctx
        .menu_instance
        .ok_or("ANNEX requires a main menu entry")?;
    if !ctx.author_building40 {
        return Err("ANNEX requires Building40".into());
    }
    let mut unit = read(&ctx.resources, id(UNIT_GROUP, host))?;
    let mut lot = read(&ctx.resources, id(lot_group(), host))?;
    if unit.get(CATEGORY).is_some() || unit.get(QUOTA).is_some() {
        return Err("ANNEX host already owns a module category or quota".into());
    }
    utilities::link(&mut unit, false)?;
    // A private category, independent of display names and model content.
    let mut seed = ctx.plan.menu.clone().ok_or("ANNEX missing menu")?;
    seed.title = format!("openscp/annex/{host:08x}/category");
    let category = alloc_menu_instance(&seed, &ctx.resources, ctx.game_data.as_deref());
    if let Some(program) = &mut ctx.plan.behavior_program {
        program.annex_category = Some(category);
    }
    set_scalar(&mut unit, CATEGORY, PropType::Key, key(category));
    let mut patterns = vec![];
    for row in &rows {
        let limit = LIMIT + row.slot as u32;
        if unit.get(limit).is_some() {
            return Err(format!(
                "ANNEX {}: slot {} is occupied",
                row.name,
                row.slot + 1
            ));
        }
        set_scalar(
            &mut unit,
            limit,
            PropType::Float,
            Value::Float(row.limit as f32),
        );
        if row.mode != Mode::Nearby {
            let pattern = side(row.mode);
            check_wall(&lot, pattern)?;
            if !patterns.contains(&pattern) {
                patterns.push(pattern);
            }
        }
        let built =
            build_one(ctx, row, host, category).map_err(|e| format!("ANNEX {}: {e}", row.name))?;
        ctx.annexes.push(built);
    }
    if !patterns.is_empty() {
        if [RECEIVE, RECEIVE + 1].iter().any(|h| lot.get(*h).is_some()) {
            return Err("ANNEX host already has side sockets".into());
        }
        sockets(&mut lot, RECEIVE, &patterns);
    }
    set_scalar(&mut lot, GROUP_BARS, PropType::Bool, Value::Bool(false));
    let mut buttons = arrays(&lot, POPUP)?.to_vec();
    buttons.retain(|v| !is_edit(v));
    buttons.push(edit_button());
    set_array(&mut lot, POPUP, PropType::UInt32, buttons);
    ctx.resources.insert(id(lot_group(), host), encode(&lot)?);
    ctx.resources.insert(id(UNIT_GROUP, host), encode(&unit)?);
    Ok(())
}

fn build_one(
    ctx: &mut BuildContext,
    row: &Annex,
    host: u32,
    category: u32,
) -> Result<Built, String> {
    if let Some(child) = &row.prepared {
        return project::link(ctx, row, category, child);
    }
    let data = std::fs::read(project_file(&ctx.root, &row.model)?).map_err(|e| e.to_string())?;
    if package::digest(&data) != row.digest {
        return Err("model changed during build".into());
    }
    let existing: HashSet<_> = ctx.resources.keys().copied().collect();
    let doc = lotm::parse(&data)?;
    let (model, slots) = package::compile_building_lod(
        &doc,
        0,
        None,
        ctx.plan.intermediate.scene.night_emission_policy.as_deref(),
        &mut ctx.resources,
        true,
    )?;
    materials::validate_model_resource_closure(&model, &ctx.resources)?;
    let hashes = slots.map(|id| package::digest(&ctx.resources[&id]));
    super::material_gate::enforce(
        &ctx.root,
        &format!("annex/{}/{}", row.slot, row.model),
        &super::material_gate::MaterialFingerprint {
            model_sha256: row.digest.clone(),
            model_shape: Some("building40".into()),
            material_groups: doc.materials.len(),
            parameter_columns: doc.materials.iter().map(|m| m.param_cols).collect(),
            mesh_count: doc.meshes.len(),
            texture_slot_instances: slots.map(|id| id.instance),
            slot_payload_sha256: package::digest(hashes.concat().as_bytes()),
            material_resources: 6,
        },
        ctx.material_change_declared,
    )?;
    let models = package::insert_compiled_model(&mut ctx.resources, &model);
    let b = native_profile::model_bounds(&ctx.resources, &models)?;
    let size = [(b[3] - b[0]).ceil().max(8.), (b[4] - b[1]).ceil().max(8.)];
    if size.iter().any(|v| !v.is_finite() || *v > 4096.) {
        return Err("invalid module footprint".into());
    }
    let mut scene = SceneDocument {
        lot_size: Some(size),
        lot_offset: Some([0., 0.]),
        ..Default::default()
    };
    let mut spec = MenuRegistrationSpec::from_values(
        &serde_json::from_value(json!({"title":format!("openscp/annex/{host:08x}/{}",row.slot)}))
            .map_err(|e| e.to_string())?,
    )?;
    let instance = alloc_menu_instance(&spec, &ctx.resources, ctx.game_data.as_deref());
    spec.title = row.name.clone();
    spec.description = Some(row.name.clone());
    spec.category_instance = Some(category);
    spec.category_instances = vec![category];
    spec.building_category_instance = Some(0xC710B6E9);
    spec.menu_parent_instance = Some(PLOP_MENU_PARENT);
    spec.ui_position = Some((row.slot as i32 + 1) * 100);
    spec.unit_donor = Some("generic-park".into());
    spec.menu_skeleton = Some("generic".into());
    spec.tree_decoration = false;
    let (mask, bytes) = if row.scene.is_some() {
        let (parsed, raster) = import_scene(ctx, row)?;
        scene = parsed;
        (
            ResourceId {
                type_id: materials::raster_type(),
                group: 0,
                instance,
            },
            raster,
        )
    } else {
        synthetic_lot_mask(
            &ctx.resources,
            instance,
            size.map(|v| (v as u32).clamp(16, 2048).next_power_of_two() as f32),
        )?
    };
    let ground = id(0, instance);
    let snapshot = Resources::from([
        (ground, synthesized_ground_exemplar(&scene, mask)?),
        (mask, bytes),
    ]);
    let generated = generate_parent_free(
        &spec,
        &ctx.resources,
        ground,
        instance,
        Some(&scene),
        Some(models),
        Some((&snapshot, ground)),
        &ctx.root,
        true,
    )?;
    let locked = row.mode != Mode::Nearby;
    let roots: Vec<_> = generated
        .entries
        .iter()
        .map(|(rid, _)| *rid)
        .filter(|rid| rid.instance == instance)
        .collect();
    for (rid, mut bytes) in generated.entries {
        if ctx.resources.contains_key(&rid) {
            return Err(format!("resource collision {rid}"));
        }
        if rid.type_id == PROPERTY_TYPE && rid.group != GRAPHICS_UNIT_GROUP {
            let mut file = PropertyFile::parse(&bytes).map_err(|e| e.to_string())?;
            match rid.group {
                MENU_GROUP => {
                    file.values
                        .retain(|p| !matches!(p.hash, 0x0EB1FC05 | 0x0EB1FC22));
                    set_scalar(&mut file, 0x09E683AC, PropType::Bool, Value::Bool(true));
                    set_scalar(&mut file, 0x0D92BEC2, PropType::Bool, Value::Bool(false));
                    if !locked {
                        set_scalar(&mut file, 0x0D2E72D9, PropType::Key, key(0xE0CD3122));
                    } else {
                        file.values.retain(|p| p.hash != 0x0D2E72D9);
                    }
                }
                UNIT_GROUP => {
                    file.values
                        .retain(|p| matches!(p.hash, 0x08E17ED7 | 0x09FB78CB | 0x0A0209A2));
                    set_scalar(&mut file, HASH_PARENT, PropType::Key, module_parent());
                    set_scalar(&mut file, QUOTA, PropType::Key, key(MODULE_BINS[row.slot]));
                }
                g if g == lot_group() => {
                    apply_module_panel(&mut file);
                    for (h, v) in [
                        (0x09B8AD1B, true),
                        (0x0F169C46, true),
                        (GROUP_BARS, false),
                        (MODULE, true),
                        (0x0C8EE89B, true),
                        (0x0C899F26, !locked),
                        (0x0C899F2F, locked),
                        (0x0C89E3EA, false),
                    ] {
                        set_scalar(&mut file, h, PropType::Bool, Value::Bool(v));
                    }
                    set_scalar(
                        &mut file,
                        0x0C8EE92F,
                        PropType::Float,
                        Value::Float(row.radius),
                    );
                    let mut points = vec![];
                    if locked {
                        let (face, gap) = side(row.mode);
                        check_wall(&file, (face, gap))?;
                        points.push((-face, gap));
                    }
                    sockets(&mut file, ACTIVE, &points);
                    sockets(&mut file, RECEIVE, &outgoing(row.mode));
                }
                _ => return Err(format!("unexpected property {rid}")),
            }
            bytes = encode(&file)?;
        }
        ctx.resources.insert(rid, bytes);
    }
    let rasters: HashSet<_> = ctx
        .resources
        .keys()
        .filter(|id| id.type_id == 0x2F4E681C && !existing.contains(id))
        .copied()
        .collect();
    if rasters.len() > 6 {
        return Err("ANNEX exceeds the six-raster building contract".into());
    }
    Ok(Built {
        instance,
        category,
        roots,
        authored: row.scene.as_ref().map(|_| (scene, snapshot, ground)),
        rasters,
        models,
        slots: slots.to_vec(),
        checks: vec![],
    })
}

fn expect(file: &PropertyFile, h: u32, v: Value) -> Result<(), String> {
    if file.get(h).and_then(|p| p.scalar()) != Some(&v) {
        return Err(format!("ANNEX readback {h:08X} expected {v:?}"));
    }
    Ok(())
}
fn arrays(file: &PropertyFile, h: u32) -> Result<&[Value], String> {
    match file.get(h).map(|p| &p.kind) {
        Some(Kind::Array(v)) => Ok(v),
        _ => Err(format!("ANNEX array {h:08X}")),
    }
}
fn verify_sockets(file: &PropertyFile, h: u32, patterns: &[(i32, i32)]) -> Result<(), String> {
    let mut expected = PropertyFile::default();
    sockets(&mut expected, h, patterns);
    for key in [h, h + 1] {
        if file.get(key).map(|p| &p.kind) != expected.get(key).map(|p| &p.kind) {
            return Err(format!("ANNEX mismatched socket {key:08X}"));
        }
    }
    Ok(())
}
pub(super) fn verify(ctx: &BuildContext, pool: &Resources) -> Result<Json, String> {
    let host = ctx.menu_instance.ok_or("ANNEX missing host")?;
    let parent = read(pool, id(UNIT_GROUP, host))?;
    let lot = read(pool, id(lot_group(), host))?;
    let Some(Value::Key(category)) = parent.get(CATEGORY).and_then(|p| p.scalar()) else {
        return Err("ANNEX missing submenu".into());
    };
    utilities::verify(&parent, false)?;
    super::behavior_container::verify_toggle(&parent)?;
    expect(&lot, GROUP_BARS, Value::Bool(false))?;
    expect(&lot, MODULE, Value::Bool(false))?;
    expect(&lot, 0x0CA52005, Value::Bool(true))?;
    let buttons = arrays(&lot, POPUP)?;
    if !buttons.contains(&edit_button()) || buttons.iter().filter(|v| is_edit(v)).count() != 1
        || ctx
            .plan
            .panel
            .as_ref()
            .is_some_and(|p| buttons != controls(p.config.power, true))
    {
        return Err("ANNEX missing or duplicate native host controls".into());
    }
    let rows = &ctx.scene_document.as_ref().ok_or("ANNEX no scene")?.annexes;
    if rows.len() != ctx.annexes.len() {
        return Err("ANNEX incomplete".into());
    }
    let mut patterns: Vec<_> = rows
        .iter()
        .filter(|r| r.mode != Mode::Nearby)
        .map(|r| side(r.mode))
        .collect();
    let mut seen = HashSet::new();
    patterns.retain(|p| seen.insert(*p));
    if !patterns.is_empty() {
        verify_sockets(&lot, RECEIVE, &patterns)?;
    }
    let mut report = vec![];
    for (r, b) in rows.iter().zip(&ctx.annexes) {
        let i = b.instance;
        expect(&parent, CATEGORY, key(b.category))?;
        if !matches!(super::menu_contract::locale_row(pool,i,1)?,Some(name) if name==r.prepared.as_ref().map(|p|p.title.as_str()).unwrap_or(r.name.trim()))
        {
            return Err(format!("ANNEX {i:08X} title mismatch"));
        }
        let menu = read(pool, id(MENU_GROUP, i))?;
        let unit = read(pool, id(UNIT_GROUP, i))?;
        let asset = read(pool, id(lot_group(), i))?;
        for (rid, sha) in &b.checks {
            if !pool
                .get(rid)
                .is_some_and(|bytes| package::digest(bytes) == *sha)
            {
                return Err(format!("ANNEX changed child resource {rid}"));
            }
        }
        if r.prepared.as_ref().is_none_or(|c| !c.has_program) {
            expect(&unit, HASH_PARENT, module_parent())?;
        } else {
            utilities::verify(&unit, true)?;
        }
        super::behavior_container::verify_toggle(&unit)?;
        for flag in [0x0CA52005, 0x0AD90138, 0x09B8AD1B, 0x0F169C46] {
            expect(&asset, flag, Value::Bool(true))?;
        }
        verify_module_panel(&asset)?;
        if let Some((scene, snapshot, ground)) = &b.authored {
            written_contract::validate_ground(pool, &asset, scene, Some((snapshot, *ground)), 0)?;
            for p in native_profile::compile_light_fields(Some(scene), 0)? {
                if asset.get(p.hash).map(|v| &v.kind) != Some(&p.kind) {
                    return Err(format!("ANNEX light mismatch {:08X}", p.hash));
                }
            }
        }
        let graphics = pool
            .get(&id(GRAPHICS_UNIT_GROUP, i))
            .ok_or("ANNEX missing Graphics Unit")?;
        verify_interior_controller_contract(graphics)?;
        verify_graphics_bounds(graphics, &asset)?;
        let gfx = read(pool, id(GRAPHICS_UNIT_GROUP, i))?;
        for (n, m) in b.models.iter().enumerate() {
            expect(
                &gfx,
                0x00F9EFBB + n as u32,
                Value::Key(Key {
                    type_id: m.type_id,
                    instance: m.instance,
                    group: m.group,
                }),
            )?;
        }
        if arrays(&menu, MENU_CATEGORY)? != [key(category.instance)] {
            return Err("ANNEX wrong menu category".into());
        }
        expect(&menu, HASH_MENU_UNIT, key(i))?;
        expect(&menu, 0x09E683AC, Value::Bool(true))?;
        expect(&menu, 0x0D92BEC2, Value::Bool(false))?;
        expect(
            &unit,
            0x08E17ED7,
            Value::Key(Key {
                type_id: 0,
                group: lot_group(),
                instance: i,
            }),
        )?;
        expect(&parent, LIMIT + r.slot as u32, Value::Float(r.limit as f32))?;
        expect(&unit, QUOTA, key(MODULE_BINS[r.slot]))?;
        let locked = r.mode != Mode::Nearby;
        if !locked {
            expect(&menu, 0x0D2E72D9, key(0xE0CD3122))?;
        }
        if unit.get(0x0E51C90F).is_some() || unit.get(CATEGORY).is_some() {
            return Err(format!(
                "ANNEX {i:08X} unexpected shared quota or nested menu"
            ));
        }
        for (h, v) in [
            (GROUP_BARS, false),
            (MODULE, true),
            (0x0C8EE89B, true),
            (0x0C899F26, !locked),
            (0x0C899F2F, locked),
            (0x0C89E3EA, false),
            (super::interior_lighting::ACTIVE_CONTROLLER, true),
        ] {
            expect(&asset, h, Value::Bool(v))?;
        }
        expect(&asset, 0x0C8EE92F, Value::Float(r.radius))?;
        let mut points = vec![];
        if locked {
            let (face, gap) = side(r.mode);
            points.push((-face, gap));
        }
        verify_sockets(&asset, ACTIVE, &points)?;
        verify_sockets(&asset, RECEIVE, &outgoing(r.mode))?;
        super::menu_contract::validate(pool, i, lot_group(), None, true)?;
        for rid in &b.roots {
            if !pool.contains_key(rid) {
                return Err(format!("ANNEX missing root {rid}"));
            }
        }
        written_contract::validate_presentation(pool, i)?;
        expect(
            &gfx,
            HASH_PARENT,
            Value::Key(Key {
                type_id: PROPERTY_TYPE,
                group: lot_group(),
                instance: i,
            }),
        )?;
        let models = written_contract::validate_models(pool, &asset, &b.models, true)?;
        for &slot in &b.slots {
            if !pool.contains_key(&slot) {
                return Err(format!("ANNEX missing {slot}"));
            }
        }
        report.push(json!({"project":r.project,"childResources":b.checks.len(),"lights":b.authored.as_ref().map(|(s,_,_)|s.units.len()),"sceneSha256":r.scene_digest,"instance":format!("{i:08X}"),"name":r.name,"slot":r.slot,"limit":r.limit,"radius":r.radius,"mode":r.mode,"modelSha256":r.digest,"models":models}));
    }
    Ok(
        json!({"panel":"university-module","utilities":"university-shared","host":format!("{host:08X}"),"category":format!("{:08X}",category.instance),"modules":report}),
    )
}

// Check the two callbacks in the source UI used by this build, without
// embedding a second implementation in the shared panel runtime.
pub(super) fn validate_bindings(js: &[u8]) -> Result<(), String> {
    let js = std::str::from_utf8(js).map_err(|e| e.to_string())?;
    for (item, tokens) in [
        (
            "kEditBuilding",
            [
                "kDataCanEditUnit",
                "mIsEditorEnabled",
                "editselectedbuilding",
            ],
        ),
        (
            "kOnOffToggle",
            [
                "kPropertySCUnitIsModule",
                "runSelectedUnitAndAttachedPlayerRule",
                "kRuleIDSCPlayerRuleToggleOnOff",
            ],
        ),
    ] {
        let body = js
            .split_once(&format!("simcity.PopupItems.{item}="))
            .and_then(|(_, rest)| rest.split("simcity.PopupItems.").next())
            .unwrap_or_default();
        for token in tokens {
            if !body.contains(token) {
                return Err(format!("ANNEX native popup {item} missing {token}"));
            }
        }
    }
    Ok(())
}

const POPUP: u32 = 0x0CD4E49C;
// University 426F38E2 inherits both query rows and the power button
// from 40E1C000:C34674D9. Only the campus host owns an editable panel.
const MODULE_QUERIES: [u32; 2] = [0x0CABB2FC, 0x0CAFBDC3];
const MODULE_ROW: u32 = 0x5EB0017E;

fn apply_module_panel(lot: &mut PropertyFile) {
    for field in MODULE_QUERIES {
        set_array(lot, field, PropType::UInt32, vec![Value::UInt32(MODULE_ROW)]);
    }
    set_array(lot, POPUP, PropType::UInt32, controls(true, false));
}

fn verify_module_panel(lot: &PropertyFile) -> Result<(), String> {
    for field in MODULE_QUERIES {
        if arrays(lot, field)? != [Value::UInt32(MODULE_ROW)] {
            return Err("ANNEX invalid module query".into());
        }
    }
    if arrays(lot, POPUP)? != controls(true, false) {
        return Err("ANNEX invalid module controls".into());
    }
    Ok(())
}

fn edit_button() -> Value {
    Value::UInt32(super::panel::hash("kEditBuilding"))
}
fn is_edit(item: &Value) -> bool {
    *item == edit_button()
        || *item == Value::UInt32(super::panel::hash("kSkyTowerAddLevel"))
        || *item == Value::UInt32(super::panel::hash("OpenSCPPanel_editAnnex"))
}
pub(super) fn controls(power: bool, editable: bool) -> Vec<Value> {
    let mut buttons = vec![];
    if power {
        buttons.push(Value::UInt32(super::panel::hash("kOnOffToggle")))
    }
    if editable {
        buttons.push(edit_button())
    }
    buttons
}
// Native generic module -> toy -> common building. Keep the inherited
// module service bundles instead of the standalone park simulation.
fn module_parent() -> Value {
    Value::Key(Key {
        type_id: PROPERTY_TYPE,
        group: UNIT_TEMPLATE_GROUP,
        instance: 0xC34674D9,
    })
}

fn import_scene(ctx: &BuildContext, row: &Annex) -> Result<(SceneDocument, Vec<u8>), String> {
    use base64::Engine;
    let bytes = std::fs::read(project_file(
        &ctx.root,
        row.scene.as_deref().ok_or("missing scene")?,
    )?)
    .map_err(|e| e.to_string())?;
    if Some(package::digest(&bytes)) != row.scene_digest {
        return Err("scene changed during build".into());
    }
    let raw: Json = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if raw["errors"].as_array().is_some_and(|v| !v.is_empty()) {
        return Err(format!("scene import: {}", raw["errors"]));
    }
    let source = &raw["lot"];
    let mut lot = source["meta"].clone();
    let dimension = |k: &str| {
        lot[k]
            .as_u64()
            .filter(|v| (1..=4096).contains(v))
            .map(|v| v as u32)
            .ok_or("invalid ground dimensions")
    };
    let (w, h) = (dimension("width")?, dimension("height")?);
    let rgba = base64::engine::general_purpose::STANDARD
        .decode(source["mask"].as_str().ok_or("missing mask")?)
        .map_err(|e| e.to_string())?;
    if rgba.len() != (w * h * 4) as usize {
        return Err("wrong mask length".into());
    }
    let mask = super::stages::normalize_authored_ground_mask(w, h, &rgba);
    let raster = materials::encode_rgba_raster(
        mask.width(),
        mask.height(),
        mask.as_raw().as_chunks::<4>().0,
    )?;
    let integer = |n: &Json| {
        n.as_f64()
            .filter(|v| v.fract() == 0. && (0.0..=255.0).contains(v))
            .map(|v| v as u8)
            .ok_or("invalid ground value")
    };
    let slots = lot["slots"].clone();
    for (i, c) in lot["colors"]
        .as_array_mut()
        .ok_or("missing colors")?
        .iter_mut()
        .enumerate()
    {
        let rgba = c
            .as_array()
            .ok_or("invalid color")?
            .iter()
            .map(integer)
            .collect::<Result<Vec<_>, _>>()?;
        *c = json!({"rgba":rgba,"authored":slots[i].as_bool().unwrap_or(true)});
    }
    lot["borderPatterns"] = json!(
        lot["borderPatternIndices"]
            .as_array()
            .ok_or("missing borders")?
            .iter()
            .map(integer)
            .collect::<Result<Vec<_>, _>>()?
    );
    lot["overlayBoxOffset"] = source["offset"].clone();
    let mut units = raw["units"].clone();
    for u in units.as_array_mut().ok_or("missing scene units")? {
        if u["kind"] != "light" || !u["transform"].is_object() {
            return Err("unsupported annex scene unit".into());
        }
        u["transform"]["flags"] = json!(15);
    }
    let scene = super::scene::parse_document(
        &json!({"lot":lot,"units":units,"editor":{"workbench":{"lotStyle":{"authored":true}}}}),
    )?;
    if !scene
        .lot_size
        .is_some_and(|s| s.iter().all(|v| *v > 0. && *v <= 4096.))
        || scene.units.len() != units.as_array().unwrap().len()
    {
        return Err("invalid annex footprint or incomplete lights".into());
    }
    Ok((scene, raster))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn annex_replaces_standalone_panel_and_rejects_leaked_controls() {
        let mut lot = PropertyFile::default();
        for field in MODULE_QUERIES {
            set_array(&mut lot, field, PropType::UInt32, vec![Value::UInt32(0x31BDE4ED)]);
        }
        set_array(&mut lot, POPUP, PropType::UInt32, controls(true, true));
        apply_module_panel(&mut lot);
        verify_module_panel(&lot).unwrap();
        for field in MODULE_QUERIES {
            let mut bad = lot.clone();
            set_array(&mut bad, field, PropType::UInt32, vec![Value::UInt32(0x31BDE4ED)]);
            assert!(verify_module_panel(&bad).is_err());
        }
        set_array(&mut lot, POPUP, PropType::UInt32, controls(true, true));
        assert!(verify_module_panel(&lot).is_err());
    }

    #[test]
    fn annex_native_popup_and_toggle_contract() {
        let power = Value::UInt32(0x5128F316);
        let edit = Value::UInt32(0x72F32F90);
        assert!(is_edit(&Value::UInt32(0xAD697092)));
        assert!(is_edit(&Value::UInt32(super::super::panel::hash("kSkyTowerAddLevel"))));
        assert!(!is_edit(&power));
        assert_eq!(controls(true, true), [power.clone(), edit.clone()]);
        assert_eq!(controls(true, false), [power]);
        assert_eq!(controls(false, true), [edit]);
        assert!(controls(false, false).is_empty());
        assert!(validate_bindings(b"simcity.PopupItems.kEditBuilding={}").is_err());
        let mut unit = PropertyFile::default();
        set_array(&mut unit, 0x0A0209A2, PropType::Key, vec![key(0x44F5CF6C)]);
        super::super::behavior_container::verify_toggle(&unit).unwrap();
        set_array(&mut unit, 0x0A0209B2, PropType::Key, vec![key(0x44F5CF6C)]);
        assert!(super::super::behavior_container::verify_toggle(&unit).is_err());
    }
    #[test]
    fn annex_rejects_bad_inputs_and_duplicate_reservations() {
        let row = json!({"model":"b.lotm","name":"B","radius":500,"limit":1,"slot":0});
        for patch in [
            json!({"slot":16}),
            json!({"project":"../escape"}),
            json!({"radius":0}),
            json!({"limit":0}),
            json!({"model":"../b.lotm"}),
            json!({"scene":"assets/scenes/../x.json"}),
            json!({"mode":"left","limit":2}),
            json!({"mode":"unknown"}),
        ] {
            let mut bad = row.clone();
            bad.as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            assert!(parse(&json!({"editor":{"workbench":{"nearbyDraft":[bad]}}})).is_err());
        }
        let mut left = row.clone();
        left["mode"] = json!("left");
        let mut other = left.clone();
        other["slot"] = json!(1);
        other["name"] = json!("C");
        assert!(parse(&json!({"editor":{"workbench":{"nearbyDraft":[left,other]}}})).is_err());
        assert!(parse(&json!({"editor":{"workbench":{"nearbyDraft":[row,row]}}})).is_err());
    }
    #[test]
    fn annex_socket_roundtrip_and_exclusivity() {
        let modes = [Mode::Left, Mode::Right, Mode::Adjacent];
        let patterns = modes.map(side);
        let mut lot = PropertyFile::default();
        sockets(&mut lot, RECEIVE, &patterns);
        let mut file = PropertyFile::parse(&encode(&lot).unwrap()).unwrap();
        verify_sockets(&file, RECEIVE, &patterns).unwrap();
        for (f, g) in patterns {
            for (other, spacing) in patterns {
                for direction in [-1, 1] {
                    let matches = (-4..=4)
                        .filter(|offset| {
                            [0, g]
                                .iter()
                                .all(|x| [0, spacing].contains(&(offset + direction * x)))
                        })
                        .count();
                    assert_eq!(matches, usize::from(f == other));
                }
            }
        }
        file.values.retain(|p| p.hash != RECEIVE + 1);
        assert!(verify_sockets(&file, RECEIVE, &patterns).is_err());
        sockets(&mut file, RECEIVE, &[]);
        assert!(file.get(RECEIVE).is_none());
    }
}

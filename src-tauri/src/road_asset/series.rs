use super::{GRAPHICS, RoadSchema, SIM, manifest, parse, property, property_id};
use dbpf::{OverlayEntry, Package};
use sc_properties::{Key, Kind, PropType, Property, PropertyFile, Value};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, HashSet};

pub(super) const FORMAT: &str = "openscp.road-series/2";
const DENSITIES: [&str; 3] = ["low", "medium", "high"];
const UP: u32 = 0x0DA7_C920;
const DOWN: u32 = 0x0EC1_E846;
const BRIDGE: u32 = 0x0E09_30E9;
const TUNNEL: u32 = 0x0E09_30F1;
const BEAUTIFY: u32 = 0x0E66_F70A;

pub(super) fn read(document: &Json) -> Result<(RoadSchema, Vec<(usize, RoadSchema)>), String> {
    if document["format"] != FORMAT {
        let raw = document.to_string();
        return Ok((parse(&raw)?, vec![(0, parse(&raw)?)]));
    }
    let template = parse(&document["template"].to_string())?;
    let rows = document["assets"].as_array().ok_or("road_series_invalid")?;
    let mut members = BTreeMap::new();
    let mut ids = HashSet::new();
    for row in rows {
        let density = DENSITIES
            .iter()
            .position(|d| row["density"] == *d)
            .ok_or("road_density_invalid")?;
        let member = parse(&row["schema"].to_string())?;
        if member.game_package != template.game_package
            || member.scripts_package != template.scripts_package
        {
            return Err("road_series_sources_mismatch".into());
        }
        if !ids.insert(member.identity) || members.insert(density, member).is_some() {
            return Err("road_series_duplicate".into());
        }
    }
    Ok((template, members.into_iter().collect()))
}

pub(super) fn sync(
    man: &mut Json,
    previous: &str,
    path: &str,
    document: &Json,
) -> Result<(), String> {
    let (template, members) = read(document)?;
    let primary = members.first().map_or(&template, |(_, schema)| schema);
    manifest::sync(man, previous, path, primary)?;
    if document["format"] != FORMAT {
        return Ok(());
    }
    let mut inputs = man["dependencies"]["road"]["inputs"]
        .as_array()
        .unwrap()
        .clone();
    let mut files = man["internal_dependencies"][path]
        .as_array()
        .unwrap()
        .clone();
    inputs.retain(|input| !matches!(input["role"].as_str(), Some("menuIcon" | "menuMarquee")));
    let mut assets = Vec::new();
    for (density, s) in members {
        assets.push(json!({
            "density":DENSITIES[density],"identity":s.identity,"title":s.title,
            "baseRecipe":s.base_recipe.unwrap_or(s.recipe),"unitCost":s.unit_cost,
            "frontageEnabled":s.frontage_enabled.unwrap_or(true),
            "menu":{"position":s.menu.position,"description":s.description,
                    "iconPng":s.menu.icon_png,"marqueePng":s.menu.marquee_png}
        }));
        for (role, file) in [
            ("menuIcon", &s.menu.icon_png),
            ("menuMarquee", &s.menu.marquee_png),
        ] {
            if !file.is_empty() {
                inputs.push(
                    json!({"role":role,"density":DENSITIES[density],"path":file,"external":false}),
                );
                if !files.contains(&json!(file)) {
                    files.push(json!(file));
                }
            }
        }
    }
    man["dependencies"]["road"]["inputs"] = json!(inputs);
    man["internal_dependencies"][path] = json!(files);
    man["build"]["assets"] = json!(assets);
    man["build"]["format"] = json!(FORMAT);
    Ok(())
}

fn ref_id(file: &PropertyFile, field: u32) -> Option<u32> {
    let p = file.get(field)?;
    let Value::Key(k) = p.scalar().or_else(|| p.array()?.first())? else {
        return None;
    };
    (k.instance != 0).then_some(k.instance)
}
fn link(file: &mut PropertyFile, field: u32, target: Option<u32>, array: bool) {
    file.values.retain(|p| p.hash != field);
    if let Some(instance) = target {
        let v = Value::Key(Key {
            instance,
            group: 0,
            type_id: 0,
        });
        file.values.push(Property {
            hash: field,
            prop_type: PropType::Key,
            kind: if array {
                Kind::Array(vec![v])
            } else {
                Kind::Scalar(v)
            },
            encoding: sc_properties::PropertyEncoding {
                array_item_size: array.then_some(12),
                ..Default::default()
            },
        });
    }
}
pub(super) fn one_way(file: &mut PropertyFile) {
    file.values.retain(|p| p.hash != 0x0F9B_2E0F);
    file.values.push(Property {
        hash: 0x0F9B_2E0F,
        prop_type: PropType::Bool,
        kind: Kind::Scalar(Value::Bool(true)),
        encoding: Default::default(),
    });
}

fn variant(id: u32, mode: usize) -> u32 {
    if mode == 0 {
        return id;
    }
    let hash = crate::mod_flow::digest(format!("openscp/road/{id}/piece/{mode}").as_bytes());
    u32::from_str_radix(&hash[..8], 16).unwrap() | 0x8000_0000
}
pub(super) fn wire(
    members: &[(usize, RoadSchema)],
    entries: &mut Vec<OverlayEntry>,
    game: &Package,
    scripts: &Package,
) -> Result<(), String> {
    let mut nodes = BTreeMap::new();
    for (density, s) in members {
        let donor = s.recipe.donor().1;
        let ground = property(scripts, property_id(SIM, donor))?;
        let bridge = ref_id(&ground, BRIDGE);
        let beauty = bridge
            .map(|id| property(scripts, property_id(SIM, id)))
            .transpose()?
            .and_then(|p| ref_id(&p, BEAUTIFY));
        let (bridge, beauty) = if s.ornate_bridge {
            (Some(beauty.ok_or("road_bridge_style_missing")?), None)
        } else {
            (bridge, beauty)
        };
        for (mode, id) in [Some(donor), bridge, ref_id(&ground, TUNNEL), beauty]
            .into_iter()
            .enumerate()
        {
            if let Some(id) = id {
                nodes.insert((*density, mode), (variant(s.identity, mode), id));
            }
        }
    }
    for (&(density, mode), &(id, donor)) in &nodes {
        let target = |d, m| nodes.get(&(d, m)).map(|&(i, _)| i);
        let key = property_id(SIM, id);
        let mut sim = if mode == 0 {
            let e = entries
                .iter()
                .find(|e| e.id == key)
                .ok_or("road_series_ground_missing")?;
            PropertyFile::parse(&e.data).map_err(|e| e.to_string())?
        } else {
            property(scripts, property_id(SIM, donor))?
        };
        link(
            &mut sim,
            UP,
            ((density + 1)..DENSITIES.len()).find_map(|d| target(d, mode)),
            false,
        );
        link(
            &mut sim,
            DOWN,
            (0..density).rev().find_map(|d| target(d, mode)),
            false,
        );
        if mode == 0 {
            link(&mut sim, BRIDGE, target(density, 1), true);
            link(&mut sim, TUNNEL, target(density, 2), true);
        } else if mode == 1 {
            link(&mut sim, BEAUTIFY, target(density, 3), false);
        }
        let ground_id = target(density, 0).ok_or("road_series_ground_missing")?;
        if mode != 0 {
            if let Some(layout) = entries
                .iter()
                .find(|e| e.id == property_id(0x48E0_C400, ground_id))
            {
                let layout = PropertyFile::parse(&layout.data).map_err(|e| e.to_string())?;
                for p in layout.values.into_iter().filter(|p| {
                    (0x0BD8_1A2D..=0x0BD8_1A33).contains(&p.hash) || p.hash == 0x09E6_794C
                }) {
                    sim.values.retain(|old| old.hash != p.hash);
                    sim.values.push(p);
                }
            }
        }
        let bytes = sim.encode_canonical().map_err(|e| e.to_string())?;
        if mode == 0 {
            entries.iter_mut().find(|e| e.id == key).unwrap().data = bytes;
        } else {
            let gfx = property_id(GRAPHICS, id);
            if [game, scripts]
                .iter()
                .any(|p| p.entry(key).is_some() || p.entry(gfx).is_some())
            {
                return Err("road_identity_collision".into());
            }
            entries.push(OverlayEntry::new(key, bytes));
            let mut graphics = property(game, property_id(GRAPHICS, donor))?;
            let ground = entries
                .iter()
                .find(|e| e.id == property_id(GRAPHICS, ground_id))
                .ok_or("road_series_ground_missing")?;
            let ground = PropertyFile::parse(&ground.data).map_err(|e| e.to_string())?;
            if ground
                .get(0x0F9B_2E0F)
                .is_some_and(|v| matches!(v.scalar(), Some(Value::Bool(true))))
            {
                one_way(&mut graphics);
            }
            entries.push(OverlayEntry::new(
                gfx,
                graphics.encode_canonical().map_err(|e| e.to_string())?,
            ));
        }
    }
    let mut seen = HashSet::new();
    if entries.iter().any(|e| !seen.insert(e.id)) {
        return Err("road_identity_collision".into());
    }
    Ok(())
}

pub(crate) fn preview_piece(scripts: &Package, donor: u32, view: &str) -> Result<u32, String> {
    let path = property(scripts, property_id(SIM, donor))?;
    let field = match view {
        "bridge" | "ornate" => BRIDGE,
        "tunnel" => TUNNEL,
        _ => return Err("road_piece_variant_missing".into()),
    };
    let piece = ref_id(&path, field).ok_or("road_piece_variant_missing")?;
    if view == "ornate" {
        ref_id(&property(scripts, property_id(SIM, piece))?, BEAUTIFY)
            .ok_or_else(|| "road_bridge_style_missing".into())
    } else {
        Ok(piece)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_series_builds_one_way_lanes_and_links_at_all_densities() {
        let Some(source) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
            return;
        };
        let root =
            std::env::temp_dir().join(format!("road-series-{}", super::super::events::now_ms()));
        std::fs::create_dir_all(&root).unwrap();
        let mut man = json!({"format":"openscp.mod","origin":"openscp","mod_type":"road","name":"Road series","version":"1.0.0","distribution":{"scmod":"enabled"}});
        super::super::initialize_project(
            &root,
            "Series",
            Some(std::path::Path::new(&source)),
            &mut man,
        )
        .unwrap();
        std::fs::write(root.join("package.json"), man.to_string()).unwrap();
        let state = manifest::read(&root).unwrap();
        let mut doc = state["schema"].clone();
        assert!(read(&doc).unwrap().1.is_empty());
        assert_eq!(
            super::super::build(&root, &doc.to_string(), None)
                .err()
                .unwrap(),
            "road_assets_empty"
        );
        for (d, r) in ["lowStreet", "mediumStreet", "highStreet"]
            .iter()
            .enumerate()
        {
            let mut s = doc["template"].clone();
            s["identity"] = json!(0xAFDE_0010u32 + d as u32);
            s["recipe"] = json!(r);
            s["baseRecipe"] = json!(r);
            s["title"] = json!(DENSITIES[d]);
            s["section"]=json!(["walk","forward","forward","forward","forward","walk"].iter().enumerate().map(|(i,k)|json!({"kind":k,"id":i.to_string(),"width":if *k=="walk"{3.0}else{3.2}})).collect::<Vec<_>>());
            doc["assets"]
                .as_array_mut()
                .unwrap()
                .push(json!({"density":DENSITIES[d],"schema":s}));
        }
        let mut bad = doc.clone();
        bad["assets"][1]["density"] = json!("low");
        assert!(read(&bad).is_err());
        manifest::save(&root,&json!({"schema":doc,"manifestRevision":state["manifestRevision"],"schemaRevision":state["schemaRevision"]})).unwrap();
        let (_, raw) = super::super::project_schema(&root).unwrap().unwrap();
        let result = super::super::build(&root, &raw, None).unwrap();
        let pkg = Package::open(&result.path).unwrap();
        for mode in 0..4 {
            for d in 0..3 {
                let id = variant(0xAFDE_0010 + d, mode);
                let sim = property(&pkg, property_id(SIM, id)).unwrap();
                let gfx = property(&pkg, property_id(GRAPHICS, id)).unwrap();
                assert!(matches!(
                    gfx.get(0x0F9B_2E0F).and_then(|p| p.scalar()),
                    Some(Value::Bool(true))
                ));
                if mode == 0 {
                    let mut path = gfx.clone();
                    for field in [0x0953_2375, 0x1024_8904, 0x107E_2B61, 0x1048_5F9D] {
                        let key = super::super::composition::key_mut(&mut path, field).unwrap();
                        let appearance =
                            property(&pkg, property_id(key.group, key.instance)).unwrap();
                        let tags = appearance.get(0x0A49_AEA4).unwrap().array().unwrap();
                        let count = |id| {
                            tags.iter()
                                .filter(|v| matches!(v,Value::Key(k) if k.instance==id))
                                .count()
                        };
                        let transition = field == 0x1048_5F9D;
                        assert_eq!(count(0x4A00_A8C3), if transition { 1 } else { 2 });
                        assert_eq!(count(0x9FDD_012C), usize::from(transition));
                    }
                }
                assert_eq!(
                    ref_id(&sim, UP),
                    (d < 2).then(|| variant(0xAFDE_0011 + d, mode))
                );
                assert_eq!(
                    ref_id(&sim, DOWN),
                    (d > 0).then(|| variant(0xAFDE_000F + d, mode))
                );
                let layout = if mode == 0 {
                    property(&pkg, property_id(0x48E0_C400, id)).unwrap()
                } else {
                    sim
                };
                assert!(
                    layout
                        .get(0x0BD8_1A31)
                        .unwrap()
                        .array()
                        .unwrap()
                        .contains(&Value::Float(-6.4))
                );
            }
        }
        let release = crate::distribution::finalize_for_installation(
            &root,
            &result,
            Some(std::path::Path::new(&source)),
        )
        .unwrap();
        assert!(release.is_some());
    }
}

//! Isolated native script configuration for an expanded city's bootstrap.
//!
//! Candidate route: InitGameVersions enumerates ecosystem properties; Scripts::Init
//! consumes CellBounds and the referenced NonSimProperties. No shared stock rows
//! are replaced. Runtime acceptance is required before enabling this in authoring.
use dbpf::{OverlayEntry, Package, ResourceId};
use sc_properties::{Kind, PropertyFile, Value, region_3d::fnv1_lower};
use std::io::{Read, Write};

const PROP: u32 = 0x00b1b104;
const SCRIPTS: u32 = 0x40800200;
const RULES: u32 = 0x08068aeb;

fn compiled_rules(data: Vec<u8>, instance: u32) -> Result<OverlayEntry, String> {
    // cEcoGameScripts::Init looks up EcoRules using the script identity and
    // silently creates NullRules when absent. Properties alone cannot simulate.
    if data.len() < 17 || !matches!((word(&data,0),word(&data,4),word(&data,8)),
        (4,2,13)|(5,2,14)) || data[12] != 0 || word(&data,13)==0 {
        return Err("Missing or unsupported native simulation rule library".into());
    }
    Ok(OverlayEntry::new(ResourceId {type_id:RULES,group:SCRIPTS,instance},data))
}

fn read(package: &Package, id: ResourceId) -> Result<Vec<u8>, String> {
    package
        .read(
            package
                .entry(id)
                .ok_or(format!("Missing script resource {id:?}"))?,
        )
        .map_err(|e| e.to_string())
}
/// Inspect the city simulation resources, independent of the package filename.
pub fn city_revision(package: &Package, instance: u32) -> Result<u32, String> {
    let id = ResourceId { type_id: PROP, group: SCRIPTS, instance };
    let sim = PropertyFile::parse(&read(package, id)?).map_err(|e| e.to_string())?;
    let revision = match sim.get(0x09eeb11c).map(|p| &p.kind) {
        Some(Kind::Scalar(Value::UInt32(n))) if *n > 0 => *n,
        _ => return Err("Missing city script revision".into()),
    };
    key(&sim, 0x0c947abc)?;
    if sim.get(0x0d4ae7fe).is_none() || sim.get(0x07e0ac05).is_none() {
        return Err("Missing city grid or play area".into());
    }
    compiled_rules(read(package, ResourceId { type_id: RULES, ..id })?, instance)?;
    Ok(revision)
}

fn set(props: &mut PropertyFile, hash: u32, value: Kind) -> Result<(), String> {
    let p = props
        .values
        .iter_mut()
        .find(|p| p.hash == hash)
        .ok_or(format!("Missing script field {hash:08x}"))?;
    p.kind = value;
    Ok(())
}
fn key(props: &PropertyFile, hash: u32) -> Result<sc_properties::Key, String> {
    match props.get(hash).map(|p| &p.kind) {
        Some(Kind::Scalar(Value::Key(k))) => Ok(*k),
        _ => Err(format!("Missing script key {hash:08x}")),
    }
}
fn unpack(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = vec![];
    flate2::read::GzDecoder::new(data)
        .take(128 * 1024 * 1024 + 1)
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    if out.len() > 128 * 1024 * 1024 || out.len() < 20 {
        return Err("Invalid bootstrap size".into());
    }
    Ok(out)
}
fn word(data: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(data[at..at + 4].try_into().unwrap())
}

/// Create a candidate without changing the region snapshot, city identity, terrain
/// samples, units, roads, or any stock property identity. Sources are explicit.
pub fn isolate(
    map: &Package,
    script_source: &Package,
    game_source: &Package,
    namespace: &str,
) -> Result<Vec<u8>, String> {
    isolate_with_city_paths(map, script_source, game_source, namespace, |_, _| Ok(()))
}

/// The 8K processor binds city-only road entries before gzip. The standalone
/// script isolator above still preserves all path IDs.
pub(crate) fn isolate_with_city_paths(
    map: &Package,
    script_source: &Package,
    game_source: &Package,
    namespace: &str,
    mut bind: impl FnMut(ResourceId, &mut [u8]) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    if namespace.is_empty() || !namespace.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Invalid script namespace".into());
    }
    let cities = crate::runtime_contract::inspect(map)?;
    if cities.is_empty() || cities.iter().any(|c| c.width != 8192 || c.height != 8192) {
        return Err("Native script candidate requires 8192-metre city resources".into());
    }
    let mut rows = map
        .entries()
        .iter()
        .map(|e| map.read(e).map(|data| OverlayEntry::new(e.id, data)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let mut additions = vec![];
    for binding in sc_properties::region_bootstrap::catalog(map)? {
        for (site, bootstrap) in binding.sites.into_iter().filter(|(s, _)| s != "0") {
            let id = ResourceId {
                type_id: bootstrap.type_id,
                group: bootstrap.group,
                instance: bootstrap.instance,
            };
            let row = rows
                .iter_mut()
                .find(|r| r.id == id)
                .ok_or("Missing city bootstrap")?;
            let mut data = unpack(&row.data)?;
            let state = sc_properties::region_state::read_state(&data)?;
            let side = state.maps.first().ok_or("Missing simulation maps")?.size;
            if side != 512 || state.maps.iter().any(|m| m.size != side) {
                return Err("Native script candidate requires consistent 512-cell maps".into());
            }
            let old_script = word(&data, 4);
            let version = word(&data, 8);
            let new_script = fnv1_lower(&format!("{namespace}_city_{site}_scripts"));
            let old_id = ResourceId {
                type_id: PROP,
                group: SCRIPTS,
                instance: old_script,
            };
            let new_id = ResourceId {
                instance: new_script,
                ..old_id
            };
            additions.push(compiled_rules(read(script_source,ResourceId {
                type_id:RULES,group:SCRIPTS,instance:old_script,
            })?,new_script)?);
            let mut sim =
                PropertyFile::parse(&read(script_source, old_id)?).map_err(|e| e.to_string())?;
            if sim.get(0x09eeb11c).map(|p| &p.kind) != Some(&Kind::Scalar(Value::UInt32(version))) {
                return Err("Bootstrap script version differs from supplied script package".into());
            }
            let old_graphics = key(&sim, 0x0c947abc)?;
            let graphics_id = ResourceId {
                type_id: PROP,
                group: old_graphics.group,
                instance: old_graphics.instance,
            };
            let new_graphics_id = ResourceId {
                instance: new_script,
                ..graphics_id
            };
            let mut graphics =
                PropertyFile::parse(&read(game_source, graphics_id)?).map_err(|e| e.to_string())?;
            set(
                &mut sim,
                0x0d4ae7fe,
                Kind::Array(vec![Value::Int32(side as i32); 2]),
            )?;
            let mut area = sim.get(0x07e0ac05).ok_or("Missing PlayArea")?.kind.clone();
            match &mut area {
                Kind::Array(v) if v.len() == 1 => match &mut v[0] {
                    Value::BoundingBox { min, max } => {
                        min[0] = -4096.;
                        min[1] = -4096.;
                        max[0] = 4096.;
                        max[1] = 4096.;
                    }
                    _ => return Err("Invalid PlayArea".into()),
                },
                _ => return Err("Invalid PlayArea".into()),
            }
            set(&mut sim, 0x07e0ac05, area)?;
            set(
                &mut sim,
                0x0c947abc,
                Kind::Scalar(Value::Key(sc_properties::Key {
                    instance: new_script,
                    ..old_graphics
                })),
            )?;
            // The native collision scale comes from NonSimProperties, not the environment.
            let mut scale = graphics
                .get(0x094c1884)
                .ok_or("Missing collision scale")?
                .kind
                .clone();
            match &mut scale {
                Kind::Scalar(Value::Vector3(v)) => {
                    v[0] = 4096.;
                    v[1] = 4096.;
                }
                _ => return Err("Invalid collision scale".into()),
            }
            set(&mut graphics, 0x094c1884, scale)?;
            // cTerrainGame selects terrainConfig through the NonSim terrain key's group.
            // Clone that group so the expanded half extent cannot affect stock cities.
            let terrain = key(&graphics, 0x0b105d2c)?;
            let terrain_group = fnv1_lower(&format!("{namespace}_city_{site}_terrain"));
            let mut configured = false;
            for e in game_source
                .entries()
                .iter()
                .filter(|e| e.id.group == terrain.group)
            {
                let mut bytes = game_source.read(e).map_err(|e| e.to_string())?;
                if e.id.type_id == PROP {
                    let mut props = PropertyFile::parse(&bytes).map_err(|e| e.to_string())?;
                    for p in &mut props.values {
                        let values: &mut [Value] = match &mut p.kind {
                            Kind::Scalar(v) => std::slice::from_mut(v),
                            Kind::Array(v) => v,
                            Kind::Empty => &mut [],
                        };
                        for v in values {
                            if let Value::Key(k) = v {
                                if k.group == terrain.group {
                                    k.group = terrain_group;
                                }
                            }
                        }
                    }
                    if props.get(0xb8f6b4cf).is_some() {
                        set(&mut props, 0xb8f6b4cf, Kind::Scalar(Value::Float(4096.)))?;
                        configured = true;
                    }
                    bytes = props.encode_canonical().map_err(|e| e.to_string())?;
                }
                additions.push(OverlayEntry::new(
                    ResourceId {
                        group: terrain_group,
                        ..e.id
                    },
                    bytes,
                ));
            }
            if !configured {
                return Err("Missing native terrain half extent".into());
            }
            set(
                &mut graphics,
                0x0b105d2c,
                Kind::Scalar(Value::Key(sc_properties::Key {
                    group: terrain_group,
                    ..terrain
                })),
            )?;
            additions.push(OverlayEntry::new(
                new_id,
                sim.encode_canonical().map_err(|e| e.to_string())?,
            ));
            additions.push(OverlayEntry::new(
                new_graphics_id,
                graphics.encode_canonical().map_err(|e| e.to_string())?,
            ));
            data[4..8].copy_from_slice(&new_script.to_be_bytes());
            bind(id, &mut data)?;
            let mut compressed = flate2::write::GzEncoder::new(vec![], flate2::Compression::best());
            compressed.write_all(&data).map_err(|e| e.to_string())?;
            row.data = compressed.finish().map_err(|e| e.to_string())?;
        }
    }
    if additions.is_empty() {
        return Err("No city bootstrap".into());
    }
    for entry in &additions {
        if rows.iter().any(|r| r.id == entry.id)
            || game_source.entry(entry.id).is_some()
            || script_source.entry(entry.id).is_some()
        {
            return Err("Native script identity collision".into());
        }
    }
    let mut entries: Vec<_> = rows
        .into_iter()
        .map(|r| OverlayEntry::new(r.id, r.data))
        .collect();
    entries.extend(additions);
    let output=dbpf::write_uncompressed_overlay(&entries).map_err(|e| e.to_string())?;
    let check=dbpf::memory::entries(&output).map_err(|e|e.to_string())?;
    for expected in entries.iter().filter(|e|e.id.type_id==RULES) {
        if !check.iter().any(|actual|actual.id==expected.id && actual.data==expected.data) {
            return Err("Native simulation rule library failed writeback".into());
        }
    }
    Ok(output)
}

#[cfg(test)]
mod rule_tests {
    use super::*;
    #[test]
    fn private_rules_preserve_both_native_layouts_and_reject_empty_libraries() {
        for (major,layout) in [(4u32,13u32),(5,14)] {
            let mut bytes=vec![];
            for n in [major,2,layout] {bytes.extend(n.to_be_bytes());}
            bytes.push(0);bytes.extend(1u32.to_be_bytes());bytes.extend([11,22,33]);
            let entry=compiled_rules(bytes.clone(),0x12345678).unwrap();
            assert_eq!(entry.data,bytes);
            assert_eq!(entry.id,ResourceId{type_id:RULES,group:SCRIPTS,instance:0x12345678});
            bytes[13..17].fill(0);assert!(compiled_rules(bytes,1).is_err());
        }
        assert!(compiled_rules(vec![],1).is_err());
    }
}

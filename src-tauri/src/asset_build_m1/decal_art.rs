//! SC/cGraphicsGameDecals/{FillFromProps,Init}: the negative index in
//! Game 1D882C02 selects C67FB185. Init enumerates every property in this group.
//! CreateDecalTexture uses the implicit atlas table (no 0CE5EF4D).
use super::{
    connector::Resources,
    scene::{SceneDocument, SceneUnit},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use dbpf::ResourceId;
use rw4::RasterImage;
use sc_properties::{
    Key, Kind, PropType, Property, PropertyEncoding, PropertyFile, Value, decal::*,
};
use serde_json::Value as Json;

const GROUP: u32 = 0xc67fb185;
const PROP: u32 = 0xb1b104;
const RASTER: u32 = 0x2f4e681c;
fn key(instance: u32) -> Key {
    Key {
        instance,
        type_id: 0,
        group: 0,
    }
}
fn scalar(hash: u32, prop_type: PropType, value: Value) -> Property {
    Property {
        hash,
        prop_type,
        kind: Kind::Scalar(value),
        encoding: PropertyEncoding {
            flags: 0x8000,
            array_item_size: None,
        },
    }
}
// Native implicit-atlas color W carries axis, segment count and per-layer phase.
// The time multiplier lives separately on each Lot placement (materialData.y).
fn animation(s: &Json) -> Result<Option<(f32, f32)>, String> {
    let sign = &s["decal"]["sign"];
    if sign.is_null() || sign["effect"] == "steady" {
        return Ok(None);
    }
    if s["profile"] != "decal-sign" || sign["effect"] != "marquee" {
        return Err("DECAL_ART: unsupported animation".into());
    }
    let axis = match sign["axis"].as_str() {
        Some("horizontal") => 1.0,
        Some("vertical") => -1.0,
        _ => return Err("DECAL_ART: invalid sweep axis".into()),
    };
    let speed = sign["speed"]
        .as_f64()
        .filter(|v| (0.1..=2.0).contains(v))
        .ok_or("DECAL_ART: invalid sweep speed")?;
    Ok(Some((axis, speed as f32)))
}

fn encode(id: Key, s: &Json) -> Result<(Vec<u8>, Vec<u8>), String> {
    let invalid = "DECAL_ART: invalid raster, palette or profile";
    let material = match s["profile"].as_str() {
        Some("decal-sign") => 0x73684efc,
        Some("decal-graffiti") => 0xe5390a98,
        _ => return Err(invalid.into()),
    };
    let image = &s["image"];
    let dim = |k: &str| {
        image[k]
            .as_u64()
            .filter(|n| (1..=1024).contains(n))
            .map(|n| n as u32)
            .ok_or(invalid)
    };
    let (w, h) = (dim("width")?, dim("height")?);
    let data = image["data"]
        .as_str()
        .filter(|v| v.len() <= 5592408)
        .ok_or(invalid)?;
    let mut rgba = STANDARD.decode(data).map_err(|_| invalid)?;
    if rgba.len() != (w * h * 4) as usize {
        return Err(invalid.into());
    }
    let sweep = animation(s)?;
    let mut colors = [[0.; 4]; 4];
    for (i, color) in colors.iter_mut().enumerate() {
        let hex = s["decal"]["colors"][i]
            .as_str()
            .filter(|v| v.starts_with('#') && v.len() == 7 && v.is_ascii())
            .ok_or(invalid)?;
        for (j, c) in color[..3].iter_mut().enumerate() {
            let v = u8::from_str_radix(&hex[1 + 2 * j..3 + 2 * j], 16).map_err(|_| invalid)? as f32
                / 255.;
            *c = if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            } / 2.;
        }
        if let Some((axis, _)) = sweep {
            color[3] = axis * (60.0 + i as f32 * 0.3);
        }
        if s["decal"]["layers"][i]["visible"] == false {
            for pixel in rgba.chunks_exact_mut(4) {
                pixel[i] = 0;
            }
        }
    }
    if rgba.iter().all(|v| *v == 0) {
        return Err("DECAL_ART: empty artwork".into());
    }
    let raster = RasterImage::build_raw_bgra(w, h, &rgba, true)
        .map_err(|e| e.to_string())?
        .to_bytes();
    let aspect = w as f32 / h as f32;
    let mut file = PropertyFile {
        claimed_count: 10,
        values: vec![
            scalar(
                DECAL_MATERIAL_HASH,
                PropType::Key,
                Value::Key(key(material)),
            ),
            scalar(
                DECAL_TEXTURE_SIZE_HASH,
                PropType::Vector2,
                Value::Vector2([w as f32, h as f32]),
            ),
            scalar(
                DECAL_ATLAS_SIZE_HASH,
                PropType::Vector2,
                Value::Vector2([512f32.max(w as f32), 512f32.max(h as f32)]),
            ),
        ],
    };
    upsert_entry(
        &mut file,
        &DecalEntryUpsert {
            id,
            raster: id,
            aspect_ratio: aspect,
            colors,
        },
        None,
    )
    .map_err(|e| e.to_string())?;
    for p in &mut file.values {
        if DECAL_ENTRY_ARRAY_HASHES.contains(&p.hash) {
            p.encoding.flags = 0x809c
        }
    }
    file.values.sort_by_key(|p| p.hash);
    let bytes = file.encode_canonical().map_err(|e| e.to_string())?;
    let parsed = DecalDictionary::parse(&bytes).map_err(|e| e.to_string())?;
    if !parsed.uniform_arrays
        || parsed.material != Some(key(material))
        || parsed.entries.len() != 1
        || parsed.entries[0].id != Some(id)
        || parsed.entries[0].raster != Some(id)
        || parsed.entries[0].colors != colors.map(Some)
        || parsed.entries[0].aspect_ratio != Some(aspect)
        || RasterImage::parse(&raster)
            .and_then(|r| r.decode_top_mip_rgba())
            .map_err(|e| e.to_string())?
            != rgba
    {
        return Err("DECAL_ART: native roundtrip failed".into());
    }
    Ok((bytes, raster))
}

pub(super) fn resources(doc: &SceneDocument) -> Result<Resources, String> {
    let mut out = Resources::new();
    for u in &doc.units {
        let SceneUnit::Decal {
            source: Some(src),
            material_data,
            id,
            ..
        } = u
        else {
            continue;
        };
        let Some(s) = &src.artwork else { continue };
        let id = id.ok_or("DECAL_ART: missing ID")?;
        let atlas: ResourceId = src.atlas.clone().into();
        if src.package_path != "project:decal"
            || atlas.group != GROUP
            || atlas.type_id != PROP
            || atlas.instance != id.instance
            || id.instance == 0
            || id != key(id.instance)
        {
            return Err("DECAL_ART: invalid private identity".into());
        }
        if let Some((_, speed)) = animation(s)? {
            if material_data.is_none_or(|v| !v[1].is_finite() || (v[1] - speed).abs() > 1e-5) {
                return Err("DECAL_ART: missing or inconsistent sweep speed".into());
            }
        }
        let (a, r) = encode(id, s)?;
        for (tgi, bytes) in [
            (atlas, a),
            (
                ResourceId {
                    type_id: RASTER,
                    group: 0,
                    instance: id.instance,
                },
                r,
            ),
        ] {
            if out.get(&tgi).is_some_and(|old| old != &bytes) {
                return Err("DECAL_ART: conflicting artwork".into());
            }
            out.insert(tgi, bytes);
        }
    }
    Ok(out)
}

pub(super) fn check_game(pool: &Resources, dir: Option<&std::path::Path>) -> Result<(), String> {
    if pool.is_empty() {
        return Ok(());
    }
    let configured = std::env::var_os("OPENSCP_GAME_DATA").map(std::path::PathBuf::from);
    let Some(dir) = dir.or(configured.as_deref()) else {
        return Err("DECAL_ART: missing game data".into());
    };
    let paths = crate::game_assets::package_paths(dir);
    let mut resident = false;
    for path in paths {
        if path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("000_"))
        {
            continue;
        }
        let package = dbpf::Package::open(&path).map_err(|e| e.to_string())?;
        for e in package.entries() {
            if pool.contains_key(&e.id) {
                return Err(format!("DECAL_ART: resource collision {:?}", e.id));
            }
            if e.id.type_id != PROP || !is_decal_dictionary_group(e.id.group) {
                continue;
            }
            let bytes = package.read(e).map_err(|e| e.to_string())?;
            let dict = DecalDictionary::parse(&bytes).map_err(|e| e.to_string())?;
            resident |= e.id.group == GROUP && !dict.entries.is_empty();
            if dict.entries.iter().filter_map(|row| row.id).any(|k| {
                pool.contains_key(&ResourceId {
                    type_id: PROP,
                    group: GROUP,
                    instance: k.instance,
                })
            }) {
                return Err("DECAL_ART: native entry collision".into());
            }
        }
    }
    if !resident {
        return Err("DECAL_ART: resident group unavailable".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sweep_phases_survive_native_dictionary_and_require_speed() {
        let mut artwork = json!({"profile":"decal-sign",
            "image":{"width":2,"height":2,"data":STANDARD.encode([255u8;16])},
            "decal":{"colors":["#aaaaaa","#112233","#ffffff","#ff9933"],
                "sign":{"effect":"marquee","axis":"vertical","speed":0.5}}});
        for (axis, direction) in [("horizontal", 1.0), ("vertical", -1.0)] {
            artwork["decal"]["sign"]["axis"] = json!(axis);
            let (bytes, _) = encode(key(42), &artwork).unwrap();
            let dict = DecalDictionary::parse(&bytes).unwrap();
            for (i, c) in dict.entries[0].colors.iter().enumerate() {
                assert!((c.unwrap()[3] - direction * (60.0 + i as f32 * 0.3)).abs() < 1e-5);
            }
        }
        artwork["decal"]["sign"]["speed"] = json!(0);
        assert!(encode(key(42), &artwork).is_err());
        artwork["decal"]["sign"]["effect"] = json!("steady");
        let (bytes, _) = encode(key(42), &artwork).unwrap();
        assert_eq!(
            DecalDictionary::parse(&bytes).unwrap().entries[0].colors[1].unwrap()[3],
            0.
        );
    }
}

//! Resolve the traffic sampled in one retail capture. Supply packages in winner-first order.
use dbpf::{Package, ResourceId};
use sc_exporter::actor_assets::read_part;
use sc_properties::{
    PropertyFile, actor_graphics,
    actor_model_chain::{ModelKey, trace},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader},
    path::PathBuf,
    sync::Arc,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let input = PathBuf::from(args.next().ok_or("expected capture.entries.json")?);
    let out = PathBuf::from(args.next().ok_or("expected output folder")?);
    let mut args = args.peekable();
    let full = args.next_if(|a| a == "--catalog").is_some();
    let stream = input.with_extension("").with_extension("graphics.jsonl");
    let catalog: Value = serde_json::from_slice(&fs::read(input)?)?;
    if catalog["index_verified"] != true {
        return Err("unverified transport catalog".into());
    }
    let mut used = BTreeSet::new();
    let mut frames = vec![];
    if full {
        for (i, entry) in catalog["entries"]
            .as_array()
            .ok_or("missing entries")?
            .iter()
            .enumerate()
        {
            if entry["graphics"].is_array() {
                used.insert(i);
            }
        }
    } else {
        for line in BufReader::new(fs::File::open(stream)?).lines() {
            let f: Value = serde_json::from_str(&line?)?;
            let transport = &f["transport"];
            if !transport.is_object() {
                continue;
            }
            for kind in ["vehicles", "pedestrians"] {
                if let Some(points) = transport[kind]["points"].as_array() {
                    for row in points {
                        used.insert(row[1].as_u64().ok_or("invalid entry index")? as usize);
                    }
                }
            }
            frames.push(json!([f["sequence"], f["tick"], transport]));
        }
    }
    fs::create_dir_all(&out)?;
    let mut packages = vec![];
    for (i, path) in args.enumerate() {
        packages.push((i as u64, Arc::new(Package::open(path)?)));
    }
    let refs: Vec<_> = packages.iter().map(|(_, p)| p.as_ref()).collect();
    let mut resolutions = BTreeMap::new();
    for index in used {
        let entry = &catalog["entries"][index];
        let key = &entry["graphics"];
        let part = |n: usize| {
            key[n]
                .as_u64()
                .and_then(|x| u32::try_from(x).ok())
                .ok_or("missing graphics key")
        };
        let root = ModelKey {
            type_id: 0x00B1B104,
            group: part(1)?,
            instance: part(0)?,
        };
        let result = trace(&packages, vec![root]);
        if !full || !result.models.is_empty() || result.steps.iter().any(|s| s.parts.is_some()) {
            resolutions.insert(index, result);
        }
    }
    fs::write(
        out.join("traffic.json"),
        serde_json::to_vec(
            &json!({"entries":resolutions,"frames":frames,"environment":catalog["environment"]}),
        )?,
    )?;
    let descriptor = ResourceId {
        type_id: 0x00B1B104,
        group: 0x40002D00,
        instance: 0x22706EFA,
    };
    let (pkg, e) = refs
        .iter()
        .find_map(|p| p.entry(descriptor).map(|e| (*p, e)))
        .ok_or("missing sim descriptor")?;
    let props = PropertyFile::parse(&pkg.read(e)?)?;
    let animations = actor_graphics::keys(&props, 0x0BD62579);
    let mut clips = BTreeMap::new();
    let keys = actor_graphics::keys(&props, 0x0BD62577);
    if keys.len() < 29 {
        return Err("incomplete sim descriptor".into());
    }
    for (i, k) in keys.iter().take(29).enumerate() {
        if i < 9 && i % 3 == 2 {
            continue;
        }
        let id = ResourceId {
            type_id: 0x2F4E681B,
            group: k.group_id,
            instance: k.instance_id,
        };
        let part = read_part(&refs, id)?;
        if i < 9 {
            let (pkg, e) = refs
                .iter()
                .find_map(|p| p.entry(id).map(|e| (*p, e)))
                .ok_or("missing body")?;
            let data = pkg.read(e)?;
            let rw = rw4::Rw4File::parse(&data)?;
            let hash = animations
                .get(i)
                .ok_or("missing animation key")?
                .instance_id;
            let mut targets = vec![];
            for s in rw.sections().iter().filter(|s| s.type_code == 0xff0001) {
                let b = data
                    .get(s.pos as usize..)
                    .and_then(|b| b.get(..s.size as usize))
                    .ok_or("invalid animation table")?;
                targets.extend(animation_sections(b, hash));
            }
            let [target] = targets.as_slice() else {
                return Err("ambiguous or missing clip".into());
            };
            let clip = rw
                .sections_of_type(rw4::SectionType::ANIM)
                .position(|s| s.number == *target)
                .ok_or("missing animation section")?;
            if part.animation_count != rw.sections_of_type(rw4::SectionType::ANIM).count()
                || part.head_joint.is_none()
            {
                return Err("incomplete animated body".into());
            }
            clips.insert(i, clip);
        }

        fs::write(
            out.join(format!("part{i}.json")),
            serde_json::to_vec(&part)?,
        )?;
    }
    let mut cars = BTreeSet::new();
    for result in resolutions.values() {
        if let Some(m) = result.models.first() {
            let k = &m.tgi;
            if cars.insert((k.group, k.instance)) {
                let part = read_part(
                    &refs,
                    ResourceId {
                        type_id: k.type_id,
                        group: k.group,
                        instance: k.instance,
                    },
                )?;
                fs::write(
                    out.join(format!("car{}-{}.json", k.group, k.instance)),
                    serde_json::to_vec(&part.glbs)?,
                )?;
            }
        }
    }
    fs::write(out.join("clips.json"), serde_json::to_vec(&clips)?)?;
    println!("{:?} {} cars", clips, cars.len());
    println!("{} entries {} ticks", resolutions.len(), frames.len());
    Ok(())
}

// RW4 0xFF0001 pairs animation hashes with section numbers, not glTF clip indices.
fn animation_sections(data: &[u8], hash: u32) -> Vec<u32> {
    let word = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
    if data.len() < 8 || data.len() - 8 != word(&data[4..8]) as usize * 8 {
        return vec![];
    }
    data[8..]
        .chunks_exact(8)
        .filter(|p| word(&p[..4]) == hash)
        .map(|p| word(&p[4..]))
        .collect()
}
#[cfg(test)]
mod tests {
    use super::animation_sections;

    #[test]
    fn resolve_by_animation_hash_and_reject_truncated_pairs() {
        let words = [0x800000u32, 2, 0x2a72b9a8, 11, 0x6fb760ff, 0];
        let table: Vec<_> = words.into_iter().flat_map(u32::to_le_bytes).collect();
        assert_eq!(animation_sections(&table, 0x2a72b9a8), [11]);
        assert_eq!(animation_sections(&table, 0x6fb760ff), [0]);
        assert!(animation_sections(&table[..23], 0x2a72b9a8).is_empty());
    }
}

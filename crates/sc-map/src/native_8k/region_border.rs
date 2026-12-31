//! SC/cGraphicsGame/StartGame loads NonSim 0807DCE9 at 40804300 | quality.
//! SC/cToolRegion/CreateRegionUnitBorderEffects resolves three city exports
//! from that same NonSim. PlayArea determines picking, not beam length.
use dbpf::{OverlayEntry, ResourceId};
use sc_properties::{Kind, PropertyFile, Value, region_3d::fnv1_lower, swarm::SwarmCollection};

const BAD: &str = "mapEditor.invalidExpandedOutput";
const STOCK: u32 = crate::half_coast::CITY_SCRIPT;
const COLLECTION: u32 = 0x0807_dce9;
const CITY: [(u32, u32); 3] = [
    (0x0e96_56bf, 0x0bc7_df8c),
    (0x0e97_a634, 0xca24_8a29),
    (0x0eaf_7007, 0xf542_cd70),
];
pub(super) const SPATIAL: &[u32] = &[
    0x094c1884, 0x0b105d2c, COLLECTION, CITY[0].0, CITY[1].0, CITY[2].0,
];

fn scoped(script: u32, original: u32) -> u32 {
    fnv1_lower(&format!("openscp_{script:08x}_city_border_{original:08x}"))
}

fn non_sim(script: u32) -> ResourceId {
    ResourceId {
        type_id: 0x00b1_b104,
        group: 0x40e0_c800,
        instance: script,
    }
}
fn swarm(group: u32, instance: u32) -> ResourceId {
    ResourceId {
        type_id: 0xea51_18b0,
        group,
        instance,
    }
}

fn field(p: &mut PropertyFile, hash: u32) -> Result<&mut u32, String> {
    match p
        .values
        .iter_mut()
        .find(|v| v.hash == hash)
        .map(|v| &mut v.kind)
    {
        Some(Kind::Scalar(Value::Key(k))) if k.group == 0 && k.type_id == 0 => Ok(&mut k.instance),
        _ => Err(BAD.into()),
    }
}

fn one(rows: &[OverlayEntry], id: ResourceId) -> Result<&[u8], String> {
    let mut hits = rows.iter().filter(|row| row.id == id);
    let data = hits.next().ok_or(BAD)?;
    if hits.next().is_some() {
        return Err(BAD.into());
    }
    Ok(&data.data)
}

fn expand(data: &[u8], script: u32) -> Result<Vec<u8>, String> {
    let fx = SwarmCollection::parse(data).map_err(|_| BAD)?;
    let mut out = data.to_vec();
    let beam = fx
        .component_section(16)
        .filter(|s| s.version == 2 && s.count >= 4)
        .ok_or(BAD)?;
    let meta = fx
        .component_section(2)
        .filter(|s| s.version == 2 && s.count >= 11)
        .ok_or(BAD)?;
    let directory = data
        .len()
        .checked_sub(12 + fx.imports.len() * 8 + fx.exports.len() * 12)
        .ok_or(BAD)?;

    // Beam v2 starts with 18 fixed bytes, then width, colour and alpha curves,
    // four floats, two endpoints and the remaining 87 bytes in these records.
    let mut pos = beam.payload_offset;
    for index in 0..=3 {
        pos += 18;
        for stride in [4, 12, 4] {
            let count = u32::from_be_bytes(data.get(pos..pos + 4).ok_or(BAD)?.try_into().unwrap());
            if count > 1 {
                return Err(BAD.into());
            }
            pos += 4 + stride * count as usize;
        }
        pos += 16;
        if pos + 111 > beam.payload_offset + beam.payload_size {
            return Err(BAD.into());
        }
        if index > 0 {
            for (offset, sign) in [(0, -1f32), (12, 1f32)] {
                let p = pos + offset;
                if data[p..p + 4] != (sign * 1024.).to_be_bytes() || data[p + 4..p + 12] != [0; 8] {
                    return Err(BAD.into());
                }
                out[p..p + 4].copy_from_slice(&(sign * 4096.).to_be_bytes());
            }
        }
        pos += 111;
    }
    for (i, (_, name)) in CITY.into_iter().enumerate() {
        let alias = scoped(script, name);
        if fx.exports.iter().any(|e| e.name_hash == alias) {
            return Err(BAD.into());
        }
        let slot = fx
            .exports
            .iter()
            .position(|e| e.name_hash == name && e.group_id == 0)
            .ok_or(BAD)?;
        let entry = directory + 12 * slot + 8;
        if data[entry..entry + 4] != name.to_be_bytes() {
            return Err(BAD.into());
        }
        out[entry..entry + 4].copy_from_slice(&alias.to_be_bytes());
        let mut index = fx.exports[slot].effect_index.ok_or(BAD)?;
        // The two animated styles use a metaparticle referencing the preceding
        // four-beam effect. Validate the source reference before editing it.
        if i != 0 {
            let [block] = fx.visual_effects[index].blocks.as_slice() else {
                return Err(BAD.into());
            };
            if block.type_code != 2 || block.component_index != 8 + i as i32 {
                return Err(BAD.into());
            }
            index = index.checked_sub(1).ok_or(BAD)?;
            let p = meta.payload_offset + [0, 4755, 5246][i];
            if p + 4 > meta.payload_offset + meta.payload_size
                || data[p..p + 4] != (index as u32).to_be_bytes()
            {
                return Err(BAD.into());
            }
        }
        let blocks = &fx.visual_effects[index].blocks;
        if blocks.len() != 4 {
            return Err(BAD.into());
        }
        for (block, (axis, sign)) in blocks.iter().zip([(0, -1f32), (0, 1.), (1, 1.), (1, -1.)]) {
            let mut offset = [0.; 3];
            offset[axis] = sign * 1024.;
            if block.type_code != 16
                || block.component_index != 1 + i as i32
                || block.transform.offset != offset
            {
                return Err(BAD.into());
            }
            let at = block.translation_at + axis * 4;
            out[at..at + 4].copy_from_slice(&(sign * 4096.).to_be_bytes());
        }
    }
    Ok(out)
}

// Never replace the shared 622B9CD7 collection: older maps can coexist.
pub(super) fn bind(rows: &mut Vec<OverlayEntry>) -> Result<(), String> {
    let mut ids = rows.iter().filter(|row| row.id == non_sim(row.id.instance));
    let id = ids.next().ok_or(BAD)?.id;
    if ids.next().is_some() || matches!(id.instance, 0 | STOCK) {
        return Err(BAD.into());
    }
    let mut p = PropertyFile::parse(one(rows, id)?).map_err(|_| BAD)?;
    for (hash, original) in CITY.into_iter().chain([(COLLECTION, STOCK)]) {
        let target = field(&mut p, hash)?;
        if *target != original {
            return Err(BAD.into());
        }
        *target = if hash == COLLECTION {
            id.instance
        } else {
            scoped(id.instance, original)
        };
    }
    rows.iter_mut().find(|row| row.id == id).ok_or(BAD)?.data =
        p.encode_canonical().map_err(|_| BAD)?;
    for group in 0x40804300..=0x40804302 {
        let bytes = expand(one(rows, swarm(group, STOCK))?, id.instance)?;
        rows.push(OverlayEntry::new(swarm(group, id.instance), bytes));
    }
    Ok(())
}

pub(super) fn verify(rows: &[OverlayEntry], script: u32) -> Result<(), String> {
    let mut p = PropertyFile::parse(one(rows, non_sim(script))?).map_err(|_| BAD)?;
    if *field(&mut p, COLLECTION)? != script {
        return Err(BAD.into());
    }
    for (hash, name) in CITY {
        if *field(&mut p, hash)? != scoped(script, name) {
            return Err(BAD.into());
        }
    }
    for group in 0x40804300..=0x40804302 {
        let actual = one(rows, swarm(group, script))?;
        if actual != expand(one(rows, swarm(group, STOCK))?, script)? {
            return Err(BAD.into());
        }
        let fx = SwarmCollection::parse(actual).map_err(|_| BAD)?;
        if CITY
            .iter()
            .any(|&(_, name)| fx.exported_effect(scoped(script, name)).is_none())
        {
            return Err(BAD.into());
        }
    }
    Ok(())
}

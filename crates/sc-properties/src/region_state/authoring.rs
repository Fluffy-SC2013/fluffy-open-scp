//! Lossless new-city starter/path assembly. Does not migrate or open player saves.
use super::{read_state_observing_units, read_state_prefix};

fn word(bytes: &[u8], offset: usize) -> Result<u32, String> {
    Ok(u32::from_be_bytes(
        bytes
            .get(offset..offset + 4)
            .ok_or("Truncated starter")?
            .try_into()
            .unwrap(),
    ))
}
fn append(out: &mut Vec<u8>, values: impl IntoIterator<Item = u32>) {
    for value in values {
        out.extend(value.to_be_bytes());
    }
}
/// Port of the verified migration probe's record rewrite: preserves native bins,
/// flags and transform encoding; remaps table slots, UIDs, map UV and connections.
pub fn assemble_new_city(
    target: &[u8],
    donor: &[u8],
    starters: &[(u32, u32, [f32; 3])],
    half: f32,
    half_height: f32,
    paths: &[u8],
) -> Result<Vec<u8>, String> {
    if !half.is_finite()
        || half <= 0.
        || !half_height.is_finite()
        || half_height <= 0.
        || starters
            .iter()
            .any(|(_, _, p)| p.iter().any(|v| !v.is_finite()))
    {
        return Err("Invalid starter coordinates".into());
    }
    let mut target_ranges = Vec::new();
    let (state, end) =
        read_state_observing_units(target, |id, range| target_ranges.push((id, range)))
            .map_err(|e| format!("Target parse: {e}"))?;
    if state.version != 17 || target_ranges.len() != 1 || target_ranges[0].0 != 0x484e6e46 {
        return Err("Expected a new city with its tax controller".into());
    }
    let mut donor_ranges = Vec::new();
    let (source, _) = read_state_observing_units(donor, |id, range| donor_ranges.push((id, range)))
        .map_err(|e| format!("Donor parse: {e}"))?;
    if source.version != 17 {
        return Err("Expected retail v17 donor".into());
    }
    let first = target_ranges[0].1.start;
    let uid_at = 16 + 8 * word(target, 12)? as usize;
    let uid_at = uid_at + 12 + 8 * word(target, uid_at + 4)? as usize;
    let mut next_uid = word(target, uid_at)?;
    let mut remap = std::collections::BTreeMap::new();
    for (i, (wanted_slot, id, _)) in starters.iter().enumerate() {
        let matches: Vec<_> = donor_ranges
            .iter()
            .filter(|(other, range)| {
                other == id && word(donor, range.start).ok() == Some(*wanted_slot)
            })
            .collect();
        if matches.len() != 1 {
            return Err(format!("Ambiguous donor starter {id:08X}"));
        }
        let slot = word(donor, matches[0].1.start)?;
        if remap.insert(slot, (i + 1) as u32).is_some() {
            return Err("Duplicate donor starter".into());
        }
    }
    let telemetry = donor_ranges
        .iter()
        .find(|(id, _)| *id == 0x484e6e46)
        .ok_or("Missing donor telemetry")?;
    remap.insert(word(donor, telemetry.1.start)?, 0);
    let mut out = target[..first - 12].to_vec();
    append(
        &mut out,
        [(starters.len() + 1) as u32, (starters.len() + 1) as u32, 13],
    );
    out.extend_from_slice(&target[target_ranges[0].1.clone()]);
    for (wanted_slot, id, position) in starters {
        let record = &donor[donor_ranges
            .iter()
            .find(|(other, range)| {
                other == id && word(donor, range.start).ok() == Some(*wanted_slot)
            })
            .unwrap()
            .1
            .clone()];
        let slot = *remap.get(&word(record, 0)?).unwrap();
        let flags = u16::from_be_bytes(record[28..30].try_into().unwrap());
        let transform_end =
            30 + if flags & 1 != 0 { 4 } else { 0 } + if flags & 2 != 0 { 36 } else { 0 };
        let old_end = transform_end + if flags & 4 != 0 { 12 } else { 0 };
        let bins = word(record, old_end + 16)? as usize;
        let connections_at = old_end + 20 + bins * 8;
        let count = word(record, connections_at)? as usize;
        append(
            &mut out,
            [slot, *id, next_uid, word(record, 12)?, word(record, 16)?],
        );
        next_uid = next_uid.checked_add(1).ok_or("Starter UID overflow")?;
        append(
            &mut out,
            [
                ((position[0] + half) / (2. * half)).to_bits(),
                ((position[1] + half_height) / (2. * half_height)).to_bits(),
            ],
        );
        let has_position = *position != [0.; 3];
        out.extend(((flags & !4) | if has_position { 4 } else { 0 }).to_be_bytes());
        out.extend_from_slice(&record[30..transform_end]);
        if has_position {
            append(&mut out, position.map(f32::to_bits));
        }
        out.extend_from_slice(&record[old_end..connections_at]);
        let mut connections = Vec::new();
        for i in 0..count {
            let original = word(record, connections_at + 4 + i * 4)?;
            // A custom city may omit optional rail, boat or air portals.
            // These are the donor trade controller's optional transport edges.
            if *id == 0x4109a3cd && matches!(original, 17..=19) && !remap.contains_key(&original) {
                continue;
            }
            connections.push(
                *remap
                    .get(&original)
                    .ok_or("Starter connects outside selected topology")?,
            );
        }
        append(&mut out, [connections.len() as u32]);
        append(&mut out, connections);
    }
    out[uid_at..uid_at + 4].copy_from_slice(&next_uid.to_be_bytes());
    out.extend_from_slice(paths);
    out.extend_from_slice(&target[end.pos..]);
    let (check, _) = read_state_prefix(&out)
        .map_err(|e| format!("Assembly readback: {e}; uid_at={uid_at}, first={first}"))?;
    if check.units.len() != starters.len() + 1
        || check
            .maps
            .iter()
            .zip(&state.maps)
            .any(|(a, b)| a.id != b.id || a.values != b.values)
    {
        return Err("Starter assembly readback failed".into());
    }
    Ok(out)
}

/// Region bootstraps contain no starter units (or only the native tax unit).
/// Locate their existing path section using the normal v17 table decoder.
pub fn replace_region_paths(raw:&[u8], paths:&[u8])->Result<Vec<u8>,String>{
    let mut after_unit=None;
    let (state,end)=read_state_observing_units(raw,|_,r|after_unit=Some(r.end))?;
    let start=if let Some(pos)=after_unit {pos} else {
        let (mut reader,_,_,count,version)=super::map_reader(raw)?;
        for _ in 0..count {reader.u()?; let cells=reader.count(4_194_304)?;reader.take(cells*4+if version==4{8}else{4})?;}
        reader.take(12)?;
        reader.pos
    };
    if state.version!=17 || word(raw,start)?!=6 {return Err("Unsupported region path table".into());}
    let mut out=raw[..start].to_vec();out.extend_from_slice(paths);out.extend_from_slice(&raw[end.pos..]);
    read_state_prefix(&out)?;
    Ok(out)
}

//! Lossless new-city starter/path assembly. Does not migrate or open player saves.
use super::{read_state_observing_units, read_state_prefix};

const GOLDEN_HALF: f32 = 4096.;
/// Centred 8 km recipe. Slot 25 is the region-to-box origin subtracted by
/// GetRegionalTransform / RegionalTransformToBoxTransform, not a portal.
/// Keep the donor's vertical datum but never its Cape Trinity XY offset.
pub const CENTERED_STARTERS: [(u32, u32, [f32; 3]); 11] = [
    (0, 0xe9708da6, [0., 0., 0.]),
    (2, 0xead38a03, [0., 0., -846.]),
    (8, 0xfdc12539, [0., 0., -200.]),
    (25, 0x9085e5ac, [0., 0., -846.]),
    (11, 0xf9cb4467, [0., -4000., -55.3]),
    (12, 0xc557a5d1, [0., 4000., -55.3]),
    (15, 0x4109a3cd, [2048., 0., 244.7]),
    (16, 0xa70fd2ca, [2048., -4032., -846.]),
    (17, 0xa30b4f58, [2112., -4032., -846.]),
    (18, 0xb9426eca, [-1024., 0., -863.]),
    (19, 0xc069767c, [2048., 3800., -155.3]),
];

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

#[derive(Clone, Copy)]
struct PathSeg {
    entry_id: u32,
    a: [f32; 3],
    b: [f32; 3],
}

fn read_be_u32(paths: &[u8], pos: &mut usize) -> Option<u32> {
    let w = u32::from_be_bytes(paths.get(*pos..*pos + 4)?.try_into().ok()?);
    *pos += 4;
    Some(w)
}

fn read_slot_header(paths: &[u8], pos: &mut usize) -> Option<(usize, std::collections::HashSet<usize>)> {
    let total = read_be_u32(paths, pos)? as usize;
    let free_n = read_be_u32(paths, pos)? as usize;
    let mut free = std::collections::HashSet::with_capacity(free_n);
    for _ in 0..free_n {
        free.insert(read_be_u32(paths, pos)? as usize);
    }
    Some((total, free))
}

fn decode_v6_segments(paths: &[u8]) -> Option<Vec<PathSeg>> {
    let mut pos = 0usize;
    if read_be_u32(paths, &mut pos)? != 6 {
        return None;
    }
    let (n_pts, free_pts) = read_slot_header(paths, &mut pos)?;
    let mut pts = Vec::with_capacity(n_pts);
    for _ in 0..n_pts {
        pts.push([
            f32::from_bits(read_be_u32(paths, &mut pos)?),
            f32::from_bits(read_be_u32(paths, &mut pos)?),
            f32::from_bits(read_be_u32(paths, &mut pos)?),
        ]);
    }
    let (n_tan, _) = read_slot_header(paths, &mut pos)?;
    pos = pos.checked_add(n_tan.checked_mul(12)?)?;
    if pos > paths.len() {
        return None;
    }
    let (n_segs, free_segs) = read_slot_header(paths, &mut pos)?;
    let mut raw_segs = Vec::new();
    for i in 0..n_segs {
        if free_segs.contains(&i) {
            continue;
        }
        raw_segs.push([
            read_be_u32(paths, &mut pos)?,
            read_be_u32(paths, &mut pos)?,
            read_be_u32(paths, &mut pos)?,
            read_be_u32(paths, &mut pos)?,
            read_be_u32(paths, &mut pos)?,
            read_be_u32(paths, &mut pos)?,
            read_be_u32(paths, &mut pos)?,
        ]);
    }
    let pt_meta = read_be_u32(paths, &mut pos)? as usize;
    pos = pos.checked_add(pt_meta.checked_mul(16)?)?;
    if pos > paths.len() {
        return None;
    }
    let (n_paths, free_paths) = read_slot_header(paths, &mut pos)?;
    let mut path_entries = vec![0u32; n_paths];
    for (i, slot) in path_entries.iter_mut().enumerate() {
        if free_paths.contains(&i) {
            continue;
        }
        *slot = read_be_u32(paths, &mut pos)?;
        pos = pos.checked_add(20)?;
        if pos > paths.len() {
            return None;
        }
    }
    let mut out = Vec::with_capacity(raw_segs.len());
    for s in raw_segs {
        let (ia, ib, ip) = (s[0] as usize, s[1] as usize, s[6] as usize);
        if free_pts.contains(&ia) || free_pts.contains(&ib) {
            continue;
        }
        let (&a, &b, &entry_id) = (pts.get(ia)?, pts.get(ib)?, path_entries.get(ip)?);
        if entry_id != 0 {
            out.push(PathSeg { entry_id, a, b });
        }
    }
    Some(out)
}

fn portal_matches_entry(portal_id: u32, entry_id: u32) -> bool {
    match portal_id {
        0xa70fd2ca | 0x22dd0345 => matches!(
            entry_id,
            0x017a430a | 0x4cb8f48e | 0xf77cacd0 | 0x7bca0112 | 0x5203387d
        ),
        0xa30b4f58 => matches!(
            entry_id,
            0x7b7a0394 | 0x6f140e38 | 0x5509dda9 | 0xc24e2ff4
        ),
        0xb9426eca => matches!(entry_id, 0xf2c46aa3 | 0x04f90ccd),
        _ => false,
    }
}

fn pt_key(p: [f32; 3]) -> [u32; 3] {
    p.map(|v| if v == 0.0 { 0 } else { v.to_bits() })
}

/// Compute the retail outward-tangent rotation matrix `[oy, -ox, 0, ox, oy, 0, 0, 0, 1]`
/// (`det = +1`, local `+Y` pointing along the path toward the nearer chain endpoint).
pub fn portal_rotation_for_segments(
    portal_id: u32,
    position: [f32; 3],
    all_segments: &[([f32; 3], [f32; 3], u32)],
) -> Option<[f32; 9]> {
    let segs: Vec<([f32; 3], [f32; 3])> = all_segments
        .iter()
        .filter(|&&(_, _, entry)| portal_matches_entry(portal_id, entry))
        .map(|&(a, b, _)| (a, b))
        .collect();
    if segs.is_empty() {
        return None;
    }
    let mut best = None;
    for (idx, &(a, b)) in segs.iter().enumerate() {
        let (dx, dy) = (f64::from(b[0]) - f64::from(a[0]), f64::from(b[1]) - f64::from(a[1]));
        let len2 = dx * dx + dy * dy;
        if len2 <= 1e-9 {
            continue;
        }
        let t = (((f64::from(position[0]) - f64::from(a[0])) * dx
            + (f64::from(position[1]) - f64::from(a[1])) * dy)
            / len2)
            .clamp(0.0, 1.0);
        let qx = f64::from(a[0]) + t * dx;
        let qy = f64::from(a[1]) + t * dy;
        let d = (f64::from(position[0]) - qx).hypot(f64::from(position[1]) - qy);
        if best.as_ref().is_none_or(|&(prev_d, _, _, _)| d < prev_d) {
            best = Some((d, idx, t, len2.sqrt()));
        }
    }
    let (_, best_idx, t_proj, best_len) = best?;
    let (a, b) = segs[best_idx];

    let walk = |start_pt: [f32; 3]| -> f64 {
        let mut cur = pt_key(start_pt);
        let mut prev_seg = best_idx;
        let mut dist = 0.0f64;
        for _ in 0..segs.len() {
            let mut next_hit = None;
            let mut deg = 0usize;
            for (j, &(sa, sb)) in segs.iter().enumerate() {
                if j == prev_seg {
                    continue;
                }
                if pt_key(sa) == cur {
                    deg += 1;
                    next_hit = Some((j, sb));
                } else if pt_key(sb) == cur {
                    deg += 1;
                    next_hit = Some((j, sa));
                }
            }
            if deg != 1 {
                break;
            }
            let (j, next_pt) = next_hit.unwrap();
            let (sa, sb) = segs[j];
            dist += (f64::from(sb[0]) - f64::from(sa[0])).hypot(f64::from(sb[1]) - f64::from(sa[1]));
            cur = pt_key(next_pt);
            prev_seg = j;
        }
        dist
    };

    let d_a = t_proj * best_len + walk(a);
    let d_b = (1.0 - t_proj) * best_len + walk(b);
    let (ox, oy) = if d_a <= d_b {
        (f64::from(a[0]) - f64::from(b[0]), f64::from(a[1]) - f64::from(b[1]))
    } else {
        (f64::from(b[0]) - f64::from(a[0]), f64::from(b[1]) - f64::from(a[1]))
    };
    let norm = ox.hypot(oy);
    if norm <= 1e-9 {
        return None;
    }
    let (ox, oy) = ((ox / norm) as f32, (oy / norm) as f32);
    Some([oy, -ox, 0.0, ox, oy, 0.0, 0.0, 0.0, 1.0])
}

fn is_golden_half_coast(
    starters: &[(u32, u32, [f32; 3])],
    half: f32,
    half_height: f32,
    segs: &[PathSeg],
) -> bool {
    half == GOLDEN_HALF
        && half_height == GOLDEN_HALF
        && starters == CENTERED_STARTERS
        && segs
            .iter()
            .filter(|s| s.entry_id == 0x017a430a)
            .all(|s| s.a[0] == 2048.0 && s.b[0] == 2048.0 && s.a[2] == -846.0 && s.b[2] == -846.0)
}

/// Port of the verified migration probe's record rewrite: preserves native bins,
/// flags and transform encoding; remaps table slots, UIDs, map UV, portal tangent
/// rotations and connections.
pub fn assemble_new_city(
    target: &[u8],
    donor: &[u8],
    starters: &[(u32, u32, [f32; 3])],
    half: f32,
    half_height: f32,
    paths: &[u8],
) -> Result<Vec<u8>, String> {
    assemble_new_city_impl(target, donor, starters, &[], half, half_height, paths)
}

/// Extra units cloned from a donor record but written under another entry id.
/// The map builder uses this to author the stock region edge marker (`0x22DD0345`) at
/// border road ends, so a new city is region-linked on first load without the player
/// having to build to the box edge. `(source entry, source slot, entry, position)`.
pub fn assemble_new_city_with_units(
    target: &[u8],
    donor: &[u8],
    starters: &[(u32, u32, [f32; 3])],
    extra: &[(u32, u32, u32, [f32; 3])],
    half: f32,
    half_height: f32,
    paths: &[u8],
) -> Result<Vec<u8>, String> {
    assemble_new_city_impl(target, donor, starters, extra, half, half_height, paths)
}

fn assemble_new_city_impl(
    target: &[u8],
    donor: &[u8],
    starters: &[(u32, u32, [f32; 3])],
    extra: &[(u32, u32, u32, [f32; 3])],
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
        || extra
            .iter()
            .any(|(_, _, _, p)| p.iter().any(|v| !v.is_finite()))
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
    let decoded_segs = decode_v6_segments(paths).unwrap_or_default();
    let preserve_golden_donor_rot = is_golden_half_coast(starters, half, half_height, &decoded_segs);
    let seg_tuples: Vec<([f32; 3], [f32; 3], u32)> = decoded_segs
        .iter()
        .map(|s| (s.a, s.b, s.entry_id))
        .collect();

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
        [
            (starters.len() + extra.len() + 1) as u32,
            (starters.len() + extra.len() + 1) as u32,
            13,
        ],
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
        let scale_end = 30 + if flags & 1 != 0 { 4 } else { 0 };
        let transform_end = scale_end + if flags & 2 != 0 { 36 } else { 0 };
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
        let custom_rot = if preserve_golden_donor_rot {
            None
        } else {
            portal_rotation_for_segments(*id, *position, &seg_tuples)
        };
        if let Some(rot) = custom_rot {
            let new_flags = (flags & !4) | 2 | if has_position { 4 } else { 0 };
            out.extend(new_flags.to_be_bytes());
            out.extend_from_slice(&record[30..scale_end]);
            append(&mut out, rot.map(f32::to_bits));
        } else {
            out.extend(((flags & !4) | if has_position { 4 } else { 0 }).to_be_bytes());
            out.extend_from_slice(&record[30..transform_end]);
        }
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
    // Cloned donor records written under a caller-chosen entry id (region edge marker).
    for (index, (source_entry, source_slot, entry, position)) in extra.iter().enumerate() {
        let record = &donor[donor_ranges
            .iter()
            .find(|(other, range)| {
                other == source_entry && word(donor, range.start).ok() == Some(*source_slot)
            })
            .ok_or("Missing synthetic donor record")?
            .1
            .clone()];
        let flags = u16::from_be_bytes(record[28..30].try_into().unwrap());
        let scale_end = 30 + if flags & 1 != 0 { 4 } else { 0 };
        let transform_end = scale_end + if flags & 2 != 0 { 36 } else { 0 };
        let old_end = transform_end + if flags & 4 != 0 { 12 } else { 0 };
        let bins = word(record, old_end + 16)? as usize;
        let connections_at = old_end + 20 + bins * 8;
        let count = word(record, connections_at)? as usize;
        let controller = *entry == super::highway_traffic::CONNECTION;
        if controller && (*source_entry != *entry || *source_slot != 9 || flags != 14
            || !super::highway_traffic::pristine_connection(&record[old_end + 20..connections_at])) {
            return Err("Invalid stock highway connection controller".into());
        }
        if (!controller && bins != 0) || count != 0 {
            return Err("Synthetic donor record carries state".into());
        }
        let slot = (starters.len() + 1 + index) as u32;
        append(
            &mut out,
            [slot, *entry, next_uid, word(record, 12)?, word(record, 16)?],
        );
        next_uid = next_uid.checked_add(1).ok_or("Starter UID overflow")?;
        append(
            &mut out,
            [
                ((position[0] + half) / (2. * half)).to_bits(),
                ((position[1] + half_height) / (2. * half_height)).to_bits(),
            ],
        );
        let extra_rot = portal_rotation_for_segments(*entry, *position, &seg_tuples)
            .or_else(|| (*entry == 0x22dd0345).then_some([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]));
        if let Some(rot) = extra_rot {
            out.extend(((flags & !4) | 2 | 4).to_be_bytes());
            out.extend_from_slice(&record[30..scale_end]);
            append(&mut out, rot.map(f32::to_bits));
        } else {
            out.extend(((flags & !4) | 4).to_be_bytes());
            out.extend_from_slice(&record[30..transform_end]);
        }
        append(&mut out, position.map(f32::to_bits));
        out.extend_from_slice(&record[old_end..connections_at]);
        append(&mut out, [0]);
    }
    out[uid_at..uid_at + 4].copy_from_slice(&next_uid.to_be_bytes());
    out.extend_from_slice(paths);
    out.extend_from_slice(&target[end.pos..]);
    if extra.iter().any(|e| e.2 == super::highway_traffic::STARTER) {
        super::highway_traffic::align(&mut out, half, half_height)?;
    }
    let (check, _) = read_state_prefix(&out)
        .map_err(|e| format!("Assembly readback: {e}; uid_at={uid_at}, first={first}"))?;
    if check.units.len() != starters.len() + extra.len() + 1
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_rotation_is_proper_outward_basis_and_direction_invariant() {
        // East-west highway entering at x = -4096, heading east to +4096; portal at x = -4032.
        let forward = [
            ([-4096.0, 100.0, -840.0], [-3840.0, 100.0, -840.0], 0x017a430a),
            ([-3840.0, 100.0, -840.0], [4096.0, 100.0, -840.0], 0x017a430a),
        ];
        let reversed = [
            ([4096.0, 100.0, -840.0], [-3840.0, 100.0, -840.0], 0x017a430a),
            ([-3840.0, 100.0, -840.0], [-4096.0, 100.0, -840.0], 0x017a430a),
        ];
        let r_fwd = portal_rotation_for_segments(0xa70fd2ca, [-4032.0, 100.0, -840.0], &forward).unwrap();
        let r_rev = portal_rotation_for_segments(0xa70fd2ca, [-4032.0, 100.0, -840.0], &reversed).unwrap();
        for (a, b) in r_fwd.iter().zip(&r_rev) {
            assert!((a - b).abs() < 1e-6);
        }
        // Outward toward x = -4096 is (-1, 0): row1 = (-1, 0, 0), row0 = (0, 1, 0), det = +1.
        assert!((r_fwd[3] - (-1.0)).abs() < 1e-6);
        assert!(r_fwd[4].abs() < 1e-6);
        let det = r_fwd[0] * r_fwd[4] - r_fwd[1] * r_fwd[3];
        assert!((det - 1.0).abs() < 1e-6);

        // San Diego V6-like oblique north entry: (443.8, 4096) -> (420.7, 4027.9) -> interior.
        let sd = [
            ([443.8, 4096.0, -930.4], [420.7, 4027.9, -932.5], 0x017a430a),
            ([420.7, 4027.9, -932.5], [100.0, 2000.0, -940.0], 0x017a430a),
        ];
        let r_sd = portal_rotation_for_segments(0xa70fd2ca, [423.1, 4035.5, -932.2], &sd).unwrap();
        assert!(r_sd[4] > 0.9, "local +Y must point outward north: {:?}", r_sd);
        let det_sd = r_sd[0] * r_sd[4] - r_sd[1] * r_sd[3];
        assert!((det_sd - 1.0).abs() < 1e-5);
    }
}

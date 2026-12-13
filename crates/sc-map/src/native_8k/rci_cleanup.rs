//! Opt-in extension of the private city rules. No timer or host process hooks.
use super::{Artifact, OverlayEntry, Package, ResourceId, read, sha};
use sc_properties::{Key, Kind, PropType, Property, PropertyFile, Value, region_3d::fnv1_lower};

const ABANDONED: u32 = 0x2bf942cf;
const GROWTH_BIN: u32 = 0x44d6b15d;
const ZONES: [u32; 3] = [0xc51657e5, 0x617c1f67, 0x1c8b3668];
// CanRunRule checks the zone slot before accessing zone resources.
// The success-only destroy action runs the EcoGame destroy event and handlers.
const USE_ZONE: u32 = 1 << 27;
const DESTROY_ON_SUCCESS: u32 = 1 << 28;
const BAD: &str = "mapEditor.rciCleanupUnsupported";
const NONE: u32 = u32::MAX;
const FLAG: u64 = 1 << 11;
// Burning, foundation, normal, rubble, construction, fire, vacant, bulldozing, protected.
const BLOCK: u64 = (1 << 12)
    | (1 << 13)
    | (1 << 14)
    | (1 << 15)
    | (1 << 16)
    | (1 << 20)
    | (1 << 22)
    | (1 << 27)
    | (1 << 38);
type Result<T> = std::result::Result<T, &'static str>;

struct Cursor<'a>(&'a [u8], usize);
impl Cursor<'_> {
    fn skip(&mut self, n: usize) -> Result<()> {
        self.1 = self
            .1
            .checked_add(n)
            .filter(|&end| end <= self.0.len())
            .ok_or(BAD)?;
        Ok(())
    }
    fn word(&mut self) -> Result<u32> {
        let start = self.1;
        self.skip(4)?;
        Ok(u32::from_be_bytes(
            self.0[start..self.1].try_into().unwrap(),
        ))
    }
    fn table(&mut self, width: usize) -> Result<()> {
        let count = self.word()? as usize;
        self.skip(count.checked_mul(width).ok_or(BAD)?)
    }
}

// AEB unit records have variable transport lists. Preserve all original rule
// indices, event offsets, and the complete shared pool by appending only.
fn extend(src: &[u8]) -> Result<Vec<u8>> {
    let mut c = Cursor(src, 0);
    if (c.word()?, c.word()?, c.word()?) != (5, 2, 14) || src.get(12) != Some(&0) {
        return Err(BAD);
    }
    c.skip(1)?;
    let count = c.word()?;
    let id = fnv1_lower("openscp_abandoned_growth_cleanup");
    let mut follower = None;
    let mut retry = None;
    let mut periodic = None;
    for _ in 0..count {
        let start = c.1;
        let mut w = [0u32; 34];
        for v in &mut w {
            *v = c.word()?
        }
        if w[0] == id {
            return Err(BAD);
        }
        // The normal-state periodic check already branches to 4026E288
        // on failure. That rule rejects abandoned lots. Its unused failure
        // edge lets existing abandoned units retry without scanning the city.
        if w[0] == 0x68615ea7 {
            if periodic.is_some() || w[22] != 1 || w[23] != 0x4026e288 || w[2] == NONE {
                return Err(BAD);
            }
            periodic = Some(w[13]);
        }
        if w[0] == 0x4026e288 {
            if retry.is_some() || w[1] != 0 || w[22] != 0 || w[23] != 0 || w[19] == 0 || w[33] != 0
            {
                return Err(BAD);
            }
            retry = Some((start, w[13]));
        }
        // Native OnStateChange follower. Require its existing failure path and
        // preserve the original success event list and all accounting operations.
        if w[0] == 0x7b8c1ff3 {
            if follower.is_some()
                || w[1] != 0
                || w[18] != 0
                || w[19] != 0
                || w[23] == 0
                || w[33] != 0
                || w[4] > 128
            {
                return Err(BAD);
            }
            follower = Some((start, w));
        }
        c.skip((w[33] as usize).checked_mul(12).ok_or(BAD)?)?;
        c.skip(8)?;
    }
    let end = c.1;
    let (start, w) = follower.ok_or(BAD)?;
    for (tag, size) in [(5, 72), (8, 104)] {
        if c.word()? != tag {
            return Err(BAD);
        }
        c.table(size)?
    }
    if c.word()? != 2 {
        return Err(BAD);
    }
    for _ in 0..c.word()? {
        c.skip(21)?;
        for width in [12, 12, 8] {
            c.table(width)?
        }
    }
    for _ in 0..c.word()? {
        if c.word()? == id {
            return Err(BAD);
        }
        c.skip(4)?
    }
    for _ in 0..2 {
        for _ in 0..c.word()? {
            c.table(20)?
        }
    }
    let len = c.word()? as usize;
    let pool = src.get(c.1..).ok_or(BAD)?;
    if pool.len() != len || len > i32::MAX as usize - 100 {
        return Err(BAD);
    }
    let slice = |off: u32, n: usize| pool.get(off as usize..).and_then(|p| p.get(..n)).ok_or(BAD);
    let (retry_start, retry_flags) = retry.ok_or(BAD)?;
    let expected = |mask: u64, value: u64| [mask.to_le_bytes(), value.to_le_bytes()].concat();
    if slice(periodic.ok_or(BAD)?, 16)? != expected(0x4000, 0x4000)
        || slice(retry_flags, 16)? != expected(0x9a800, 0x80000)
    {
        return Err(BAD);
    }
    let flags = slice(w[13], 16)?;
    let local = slice(w[3], w[4] as usize * 12)?;
    if flags != [FLAG.to_le_bytes(), FLAG.to_le_bytes()].concat()
        || !local.chunks_exact(12).any(|v| {
            v == [
                ABANDONED.to_le_bytes(),
                0u32.to_le_bytes(),
                1u32.to_le_bytes(),
            ]
            .concat()
        })
    {
        return Err(BAD);
    }

    let mut extra = Vec::new();
    for f in [FLAG | BLOCK, FLAG, 0, 0, 0, 0, 0, 0] {
        extra.extend(f.to_le_bytes())
    }
    // Require the local abandonment counter, a growth-only resource slot,
    // and the R/C/I zone marker. Equal input/output leaves the bins unchanged.
    for v in [ABANDONED, 1, 1, GROWTH_BIN, 0, 0, GROWTH_BIN, 1, 1] {
        extra.extend(v.to_le_bytes())
    }
    let off = len as u32;
    let rule: [u32; 36] = [
        id,
        USE_ZONE | DESTROY_ON_SUCCESS,
        NONE,
        off + 64,
        2,
        NONE,
        0,
        NONE,
        0,
        off + 88,
        1,
        NONE,
        0,
        off,
        0,
        1,
        1,
        0,
        0,
        0,
        NONE,
        0,
        0,
        0,
        NONE,
        0,
        0,
        0,
        0,
        0,
        0,
        NONE,
        0,
        0,
        0,
        0,
    ];
    let mut out = src[..end].to_vec();
    out[retry_start + 88..retry_start + 92].copy_from_slice(&1u32.to_be_bytes());
    out[retry_start + 92..retry_start + 96].copy_from_slice(&id.to_be_bytes());
    out[13..17].copy_from_slice(&(count + 1).to_be_bytes());
    out[start + 72..start + 76].copy_from_slice(&1u32.to_be_bytes());
    out[start + 76..start + 80].copy_from_slice(&id.to_be_bytes());
    for v in rule {
        out.extend(v.to_be_bytes())
    }
    out.extend(&src[end..c.1 - 4]);
    out.extend(&((len + extra.len()) as u32).to_be_bytes());
    out.extend(pool);
    out.extend(extra);
    Ok(out)
}

fn marked_zone(data: &[u8]) -> Result<Vec<u8>> {
    let mut props = PropertyFile::parse(data).map_err(|_| BAD)?;
    if props.get(0x08080d58).is_none() || props.get(0x00b2cccb).is_some() {
        return Err(BAD);
    }
    for (hash, prop_type, value) in [
        (
            0x07e0ad23,
            PropType::Key,
            Value::Key(Key {
                type_id: 0,
                group: 0,
                instance: GROWTH_BIN,
            }),
        ),
        (0x07e0ad24, PropType::Int32, Value::Int32(1)),
        (0x08635e12, PropType::Int32, Value::Int32(1)),
    ] {
        if props.get(hash).is_some() {
            return Err(BAD);
        }
        props.values.push(Property {
            hash,
            prop_type,
            kind: Kind::Array(vec![value]),
            encoding: sc_properties::PropertyEncoding {
                flags: 0x30,
                array_item_size: Some(if hash == 0x07e0ad23 { 12 } else { 4 }),
            },
        });
    }
    let bytes = props.encode_canonical().map_err(|_| BAD)?;
    let check = PropertyFile::parse(&bytes).map_err(|_| BAD)?;
    if !props
        .values
        .iter()
        .all(|v| check.get(v.hash).is_some_and(|p| p.kind == v.kind))
    {
        return Err(BAD);
    }
    Ok(bytes)
}

// The game enumerates each simulation zone group by ID. Overlays with
// stock TGIs can lose precedence to the installed simulation package.
// Keep every zone instance (also non-RCI), changing only the group reference.
fn bind_zone_group(
    entries: &mut Vec<OverlayEntry>,
    scripts: &Package,
    sim_id: ResourceId,
) -> Result<()> {
    const GROUPS: u32 = 0x09138113;
    let sim = entries.iter().position(|r| r.id == sim_id).ok_or(BAD)?;
    let original = &entries[sim].data;
    let mut props = PropertyFile::parse(original).map_err(|_| BAD)?;
    let Kind::Array(keys) = &mut props
        .values
        .iter_mut()
        .find(|v| v.hash == GROUPS)
        .ok_or(BAD)?
        .kind
    else {
        return Err(BAD);
    };
    let private = fnv1_lower(&format!("openscp_rci_zones_{:08x}", sim_id.instance));
    if private == 0
        || private == NONE
        || entries.iter().any(|r| r.id.group == private)
        || scripts.entries().iter().any(|r| r.id.group == private)
    {
        return Err(BAD);
    }
    let mut copies = Vec::new();
    let mut matched = false;
    for key in keys {
        let Value::Key(k) = key else { return Err(BAD) };
        let group = k.group;
        let sources: Vec<_> = scripts
            .entries()
            .iter()
            .filter(|e| e.id.type_id == sim_id.type_id && e.id.group == group)
            .collect();
        if !sources.iter().any(|e| ZONES.contains(&e.id.instance)) {
            continue;
        }
        if matched
            || k.instance != NONE
            || !ZONES
                .iter()
                .all(|id| sources.iter().filter(|e| e.id.instance == *id).count() == 1)
        {
            return Err(BAD);
        }
        matched = true;
        for src in sources {
            let data = read(scripts, src.id).map_err(|_| BAD)?;
            let bytes = if ZONES.contains(&src.id.instance) {
                marked_zone(&data)?
            } else {
                data
            };
            copies.push(OverlayEntry::new(
                ResourceId {
                    group: private,
                    ..src.id
                },
                bytes,
            ));
        }
        k.group = private;
    }
    if !matched {
        return Err(BAD);
    }
    let bytes = props.encode_canonical().map_err(|_| BAD)?;
    super::properties_unchanged_except(original, &bytes, &[GROUPS]).map_err(|_| BAD)?;
    if PropertyFile::parse(&bytes)
        .map_err(|_| BAD)?
        .get(GROUPS)
        .map(|v| &v.kind)
        != props.get(GROUPS).map(|v| &v.kind)
    {
        return Err(BAD);
    }
    entries[sim].data = bytes;
    entries.extend(copies);
    Ok(())
}

pub fn enable(output: &mut Artifact, scripts: &Package) -> Result<()> {
    if scripts
        .entry(ResourceId {
            type_id: 0x00b1b104,
            group: 0x40e0c100,
            instance: GROWTH_BIN,
        })
        .is_none()
    {
        return Err(BAD);
    }
    let mut entries: Vec<_> = dbpf::memory::entries(&output.map)
        .map_err(|_| BAD)?
        .into_iter()
        .map(|r| OverlayEntry::new(r.id, r.data))
        .collect();
    let mut rules = entries
        .iter_mut()
        .filter(|e| e.id.type_id == 0x08068aeb && e.id.group == 0x40800200);
    let row = rules.next().ok_or(BAD)?;
    if rules.next().is_some() || scripts.entry(row.id).is_some() {
        return Err(BAD);
    }
    row.data = extend(&row.data)?;
    let sim_id = ResourceId {
        type_id: 0x00b1b104,
        ..row.id
    };
    bind_zone_group(&mut entries, scripts, sim_id)?;
    let map = crate::half_coast::write_overlay(&entries).map_err(|_| BAD)?;
    let check = dbpf::memory::entries(&map).map_err(|_| BAD)?;
    if check.len() != entries.len()
        || !entries
            .iter()
            .all(|e| check.iter().any(|v| v.id == e.id && v.data == e.data))
    {
        return Err(BAD);
    }
    output.receipt.map_sha256 = sha(&map);
    output
        .receipt
        .pending_game_acceptance
        .push("abandoned RCI cleanup and redevelopment");
    output.map = map;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Vec<u8> {
        let mut data = vec![];
        for v in [5u32, 2, 14] {
            data.extend(v.to_be_bytes());
        }
        data.push(0);
        data.extend(3u32.to_be_bytes());
        let mut follower = [0u32; 36];
        follower[0] = 0x7b8c1ff3;
        follower[3] = 64;
        follower[4] = 1;
        follower[23] = 0xd2e2d8c6;
        let mut periodic = [0u32; 36];
        periodic[0] = 0x68615ea7;
        periodic[13] = 76;
        periodic[22] = 1;
        periodic[23] = 0x4026e288;
        let mut retry = [0u32; 36];
        retry[0] = periodic[23];
        retry[13] = 92;
        retry[19] = 0xbd01c8e8;
        for v in follower
            .into_iter()
            .chain(periodic)
            .chain(retry)
            .chain([5, 0, 8, 0, 2, 0, 0, 0, 0, 108])
        {
            data.extend(v.to_be_bytes());
        }
        for v in [FLAG, FLAG, 0, 0, 0, 0, 0, 0] {
            data.extend(v.to_le_bytes())
        }
        for v in [ABANDONED, 0, 1] {
            data.extend(v.to_le_bytes())
        }
        for v in [0x4000u64, 0x4000, 0x9a800, 0x80000] {
            data.extend(v.to_le_bytes());
        }
        data
    }

    #[test]
    fn appends_only_a_guarded_success_rule() {
        let input = library();
        let out = extend(&input).unwrap();
        let guard = 17 + 3 * 144;
        let word = |offset| u32::from_be_bytes(out[offset..offset + 4].try_into().unwrap());
        assert_eq!(word(13), 4);
        assert_eq!(word(17 + 2 * 144 + 23 * 4), word(guard));
        assert_eq!(word(17 + 2 * 144 + 19 * 4), 0xbd01c8e8);
        assert_eq!(word(17 + 19 * 4), word(guard));
        assert_eq!(word(17 + 23 * 4), 0xd2e2d8c6);
        assert_eq!(word(guard + 4), USE_ZONE | DESTROY_ON_SUCCESS);
        assert_eq!(word(guard + 23 * 4), 0);
        let extra = &out[out.len() - 100..];
        let mask = u64::from_le_bytes(extra[..8].try_into().unwrap());
        let want = u64::from_le_bytes(extra[8..16].try_into().unwrap());
        assert_eq!(FLAG & mask, want);
        assert_ne!(0, want);
        for bit in [12, 13, 14, 15, 16, 20, 22, 27, 38] {
            assert_ne!((FLAG | (1 << bit)) & mask, want);
        }
        assert_eq!(extend(&out), Err(BAD));
    }

    #[test]
    fn rejects_partial_data_or_a_different_abandonment_action() {
        let mut input = library();
        for end in 0..input.len() {
            assert_eq!(extend(&input[..end]), Err(BAD));
        }
        input[17 + 19 * 4 + 3] = 1;
        assert_eq!(extend(&input), Err(BAD));
        input[17 + 19 * 4 + 3] = 0;
        let last = input.len() - 36;
        input[last] = 0;
        assert_eq!(extend(&input), Err(BAD));
    }
}

//! Bounded retail 5/2/14 parser. Standalone probe; no production codec changes.
//! Layout evidence: tmp/school-dissection/parse_rules.py and dbpf/src/erz.rs.
use serde::Serialize;
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Debug, Serialize)]
pub struct PropOp {
    pub property: u32,
    pub multiplier: f32,
    pub addend: f32,
    pub data32: u32,
    pub data16: u16,
    pub data8: u8,
    pub operation: u8,
}
#[derive(Clone, Debug, Serialize)]
pub struct ResourceOp {
    pub scope: usize,
    pub resource: u32,
    pub input: i32,
    pub output: i32,
}
#[derive(Clone, Debug, Serialize)]
pub struct FromBinOp {
    pub source_flags: u8,
    pub target_flags: u8,
    pub target_operation: u16,
    pub source_resource: u32,
}
#[derive(Clone, Debug, Serialize)]
pub struct Rule {
    pub id: u32,
    pub raw: Vec<u32>,
    pub operations: Vec<ResourceOp>,
    pub from_bin_resources: Vec<u32>,
    pub from_bin_ops: Vec<FromBinOp>,
    pub properties: Vec<PropOp>,
    pub transport_ops: Vec<(u32, f32, f32)>,
    /// Only resource ops + flags/min/max + handler/transport + branch presence.
    /// NOT behavioral equivalence: omits scheduling, flags payload and other ops.
    pub operation_signature: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Library {
    pub unit_count: usize,
    pub map_count: usize,
    pub global_count: usize,
    pub zone_count: usize,
    pub rules: BTreeMap<u32, Rule>,
}
/// Historical 4/2/13 UnitRule prefix only; later sections remain undecoded.
pub fn legacy_unit_ids(data: &[u8]) -> Result<(std::collections::BTreeSet<u32>, usize)> {
    let mut r = Reader { data, at: 0 };
    if (r.u32()?, r.u32()?, r.u32()?) != (4, 2, 13) {
        return Err("LEGACY_PREFIX_UNSUPPORTED_VERSION".into());
    }
    if r.take(1)?[0] != 0 {
        return Err("LEGACY_PREFIX_NAMES_UNSUPPORTED".into());
    }
    let n = r.count()?;
    let mut ids = std::collections::BTreeSet::new();
    for _ in 0..n {
        let words: Vec<_> = r
            .take(152)?
            .chunks_exact(4)
            .map(|v| u32::from_be_bytes(v.try_into().unwrap()))
            .collect();
        if !ids.insert(words[0]) {
            return Err("LEGACY_DUPLICATE_UNIT_ID".into());
        }
        r.rows(words[37] as usize, 12)?;
        r.take(8)?;
    }
    let end = r.at;
    r.take(8)?;
    Ok((ids, end))
}
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(n).ok_or("AEB_OFFSET_OVERFLOW")?;
        let slice = self
            .data
            .get(self.at..end)
            .ok_or_else(|| format!("AEB_TRUNCATED@{}+{}", self.at, n))?;
        self.at = end;
        Ok(slice)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn count(&mut self) -> Result<usize> {
        let n = self.u32()? as usize;
        if n > 2_000_000 {
            return Err("AEB_COUNT_LIMIT".into());
        }
        Ok(n)
    }
    fn rows(&mut self, n: usize, width: usize) -> Result<&'a [u8]> {
        self.take(n.checked_mul(width).ok_or("AEB_SIZE_OVERFLOW")?)
    }
    fn tag(&mut self, tag: u32) -> Result<()> {
        let got = self.u32()?;
        if got != tag {
            return Err(format!("AEB_TAG:{got}!={tag}"));
        }
        Ok(())
    }
}
fn le(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}
fn pool_rows(pool: &[u8], offset: u32, n: u32, width: usize) -> Result<&[u8]> {
    if n == 0 {
        return Ok(&[]);
    }
    // Zero is a valid pool start (H&V CF6A7344 global[0]); count decides empty.
    if offset == u32::MAX {
        return Err("AEB_NONEMPTY_NULL_POOL".into());
    }
    let bytes = (n as usize)
        .checked_mul(width)
        .ok_or("AEB_POOL_SIZE_OVERFLOW")?;
    let end = (offset as usize)
        .checked_add(bytes)
        .ok_or("AEB_POOL_OFFSET_OVERFLOW")?;
    pool.get(offset as usize..end)
        .ok_or("AEB_POOL_BOUNDS".into())
}
pub fn parse(data: &[u8]) -> Result<Library> {
    let mut r = Reader { data, at: 0 };
    let version = (r.u32()?, r.u32()?, r.u32()?);
    if version != (5, 2, 14) {
        return Err(format!("AEB_UNSUPPORTED_VERSION:{version:?}"));
    }
    if r.take(1)?[0] != 0 {
        return Err("AEB_NAMES_INCLUDED_UNSUPPORTED".into());
    }
    let count = r.count()?;
    let mut raw_rules = Vec::new();
    for _ in 0..count {
        // Serialized order is prefix (through T), transport array, then tid/hid.
        // Reading all 36 words before T mislabels the first transport's life
        // float (often -1.0 / BF800000) as a native handler ID.
        let mut raw: Vec<u32> = r
            .take(136)?
            .chunks_exact(4)
            .map(|v| u32::from_be_bytes(v.try_into().unwrap()))
            .collect();
        let ts = r
            .rows(raw[33] as usize, 12)?
            .chunks_exact(12)
            .map(|v| {
                (
                    u32::from_be_bytes(v[..4].try_into().unwrap()),
                    f32::from_bits(u32::from_be_bytes(v[4..8].try_into().unwrap())),
                    f32::from_bits(u32::from_be_bytes(v[8..12].try_into().unwrap())),
                )
            })
            .collect::<Vec<_>>();
        raw.push(r.u32()?);
        raw.push(r.u32()?);
        raw_rules.push((raw, ts));
    }
    r.tag(5)?;
    let maps = r.count()?;
    r.rows(maps, 72)?;
    r.tag(8)?;
    let globals = r.count()?;
    r.rows(globals, 104)?;
    r.tag(2)?;
    let zones = r.count()?;
    for _ in 0..zones {
        r.take(21)?;
        for width in [12, 12, 8] {
            let n = r.count()?;
            r.rows(n, width)?;
        }
    }
    let n = r.count()?;
    let mut mappings = BTreeMap::new();
    for _ in 0..n {
        let id = r.u32()?;
        let idx = r.u32()? as usize;
        if mappings.insert(id, idx).is_some() {
            return Err("AEB_DUPLICATE_PROP_MAP".into());
        }
    }
    let n = r.count()?;
    let mut sets = Vec::new();
    for _ in 0..n {
        let n = r.count()?;
        let mut ops = Vec::new();
        for _ in 0..n {
            let p = r.take(20)?;
            let be = |at: usize| u32::from_be_bytes(p[at..at + 4].try_into().unwrap());
            ops.push(PropOp {
                property: be(0),
                multiplier: f32::from_bits(be(4)),
                addend: f32::from_bits(be(8)),
                data32: be(12),
                data16: u16::from_be_bytes(p[16..18].try_into().unwrap()),
                data8: p[18],
                operation: p[19],
            });
        }
        sets.push(ops);
    }
    let n = r.count()?;
    for _ in 0..n {
        let n = r.count()?;
        r.rows(n, 20)?;
    }
    let n = r.u32()? as usize;
    let pool = r.take(n)?;
    if r.at != data.len() {
        return Err(format!("AEB_TRAILING_BYTES:{}", data.len() - r.at));
    }
    let mut rules = BTreeMap::new();
    for (raw, transport_ops) in raw_rules {
        let mut operations = Vec::new();
        for scope in 0..4 {
            for v in pool_rows(pool, raw[3 + scope * 2], raw[4 + scope * 2], 12)?.chunks_exact(12) {
                operations.push(ResourceOp {
                    scope,
                    resource: le(v, 0),
                    input: le(v, 4) as i32,
                    output: le(v, 8) as i32,
                });
            }
        }
        let from_bin_ops: Vec<_> = pool_rows(pool, raw[11], raw[12], 8)?
            .chunks_exact(8)
            .map(|v| FromBinOp {
                source_flags: v[0],
                target_flags: v[1],
                target_operation: u16::from_le_bytes(v[2..4].try_into().unwrap()),
                source_resource: le(v, 4),
            })
            .collect();
        let from_bin_resources = pool_rows(pool, raw[11], raw[12], 8)?
            .chunks_exact(8)
            .map(|v| le(v, 4))
            .collect();
        let properties = match mappings.get(&raw[0]) {
            Some(&i) => sets.get(i).ok_or("AEB_PROP_MAP_BOUNDS")?.clone(),
            None => vec![],
        };
        let operation_signature = serde_json::to_string(&(
            &operations,
            raw[1],
            raw[15],
            raw[16],
            raw[34],
            raw[35],
            raw[19] != 0,
            raw[23] != 0,
        ))
        .unwrap();
        let id = raw[0];
        if rules
            .insert(
                id,
                Rule {
                    id,
                    raw,
                    operations,
                    from_bin_resources,
                    from_bin_ops,
                    properties,
                    transport_ops,
                    operation_signature,
                },
            )
            .is_some()
        {
            return Err("AEB_DUPLICATE_RULE_ID".into());
        }
    }
    Ok(Library {
        unit_count: count,
        map_count: maps,
        global_count: globals,
        zone_count: zones,
        rules,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u8> {
        let mut d = Vec::new();
        for v in [5u32, 2, 14] {
            d.extend(v.to_be_bytes())
        }
        d.push(0);
        for v in [0u32, 5, 0, 8, 0, 2, 0, 0, 0, 0, 0] {
            d.extend(v.to_be_bytes())
        }
        d
    }
    #[test]
    fn empty_exact_and_truncated_rejected() {
        let d = fixture();
        assert_eq!(parse(&d).unwrap().unit_count, 0);
        for i in 0..d.len() {
            assert!(parse(&d[..i]).is_err(), "{i}")
        }
    }
    #[test]
    fn rejects_version_names_and_trailing() {
        let mut d = fixture();
        d.push(0);
        assert!(parse(&d).is_err());
        d.pop();
        d[12] = 1;
        assert!(parse(&d).is_err());
        d[12] = 0;
        d[11] = 13;
        assert!(parse(&d).is_err())
    }
    #[test]
    fn pool_bounds_are_checked() {
        assert!(pool_rows(&[0; 12], 8, 1, 12).is_err());
        assert!(pool_rows(&[], 0, 1, 12).is_err());
        assert!(pool_rows(&[], 0, 0, 12).is_ok());
        assert_eq!(pool_rows(&[7; 12], 0, 1, 12).unwrap(), &[7; 12]);
    }
}

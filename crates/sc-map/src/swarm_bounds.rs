//! Structural Swarm bounds port from half_coast_settlement_and_dataview_audit.py
//! parse_swarm_dataview_bounds / expand_swarm_dataview_bounds (lines 711–903).
use sc_properties::swarm::SwarmCollection;
struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}
impl Cursor<'_> {
    fn skip(&mut self, n: usize) -> Result<(), String> {
        self.pos = self
            .pos
            .checked_add(n)
            .filter(|&v| v <= self.bytes.len())
            .ok_or("Truncated Swarm component")?;
        Ok(())
    }
    fn word(&mut self) -> Result<u32, String> {
        let p = self.pos;
        self.skip(4)?;
        Ok(u32::from_be_bytes(self.bytes[p..p + 4].try_into().unwrap()))
    }
    fn array(&mut self, stride: usize, tail: usize) -> Result<(), String> {
        let n = self.word()? as usize;
        self.skip(
            n.checked_mul(stride)
                .and_then(|v| v.checked_add(tail))
                .ok_or("Swarm array overflow")?,
        )
    }
}
pub fn expand(raw: &[u8], half: f32) -> Result<Vec<u8>, String> {
    if !half.is_finite() || half <= 0. {
        return Err("Invalid Swarm bounds".into());
    }
    let collection = SwarmCollection::parse(raw).map_err(|e| e.to_string())?;
    let section = collection
        .components
        .iter()
        .find(|s| s.type_code == 13)
        .ok_or("Missing distribute section")?;
    if section.version != 5 {
        return Err("Unsupported distribute version".into());
    }
    let mut r = Cursor {
        bytes: raw,
        pos: section.payload_offset,
    };
    let mut out = raw.to_vec();
    let mut distribute_count = 0;
    for _ in 0..section.count {
        r.skip(18)?; // flags, density, child index/type, source id/kind
        let at = r.pos;
        let value = f32::from_bits(r.word()?);
        if (value - 1024.).abs() < 1e-3 {
            out[at..at + 4].copy_from_slice(&half.to_be_bytes());
            distribute_count += 1;
        }
        r.skip(54)?;
        r.array(4, 4)?;
        for _ in 0..3 {
            r.array(4, 0)?;
        }
        r.skip(24)?;
        r.array(12, 12)?;
        r.array(4, 4)?;
        let surfaces = r.word()?;
        for _ in 0..surfaces {
            r.skip(40)?;
            r.array(12, 0)?;
        }
        r.skip(83)?;
    }
    if r.pos != section.payload_offset + section.payload_size || distribute_count != 3 {
        return Err("Distribute bounds contract mismatch".into());
    }
    let maps = collection
        .resources
        .iter()
        .find(|s| s.type_code == 0)
        .ok_or("Missing map resource section")?;
    if maps.version != 0 || maps.payload_size != maps.count as usize * 135 {
        return Err("Unsupported map resource layout".into());
    }
    let mut map_count = 0;
    for i in 0..maps.count as usize {
        let at = maps.payload_offset + i * 135 + 21;
        let expected = [-1024f32, -1024., 1024., 1024.];
        if raw[at..at + 16]
            .chunks_exact(4)
            .zip(expected)
            .all(|(b, v)| (f32::from_be_bytes(b.try_into().unwrap()) - v).abs() < 1e-3)
        {
            for (j, v) in [-half, -half, half, half].iter().enumerate() {
                out[at + j * 4..at + j * 4 + 4].copy_from_slice(&v.to_be_bytes());
            }
            map_count += 1;
        }
    }
    if map_count != 6 {
        return Err("Map resource bounds contract mismatch".into());
    }
    SwarmCollection::parse(&out).map_err(|e| e.to_string())?;
    Ok(out)
}

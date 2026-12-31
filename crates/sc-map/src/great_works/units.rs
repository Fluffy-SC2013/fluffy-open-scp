//! Preserve the v17 bootstrap (including map sums, existing units, path sets
//! and the opaque trailer). Only donor records and the table counters change.
use super::*;
use crate::multi_city::{gzip_deterministic, unpack_gz};
use sc_properties::region_state::{RegionState, observe_unit_ranges};
use std::ops::Range;

// cToolRegion creates the 2048 m border effects from the regional city's
// transform. Only this representative scales, never the sites or their links.
const BORDER_SCALE: f32 = 2. * HALF / 2048.;
const REPRESENTATIVE: u32 = 0x8c9c_3f0f;
const EMPTY: u32 = 0x0eaa_3965;
const CONTRIBUTOR: u32 = 0xda9f_c2ba;
const PROXY: u32 = 0x3232_4e80;
const LOCAL_LINK: u32 = 0x8c21_4a11;
const TARGET: u32 = 0x29bf_e583;
const MATERIALS: [u32; 8] = [
    0xeb18_0582,
    0xeb18_0581,
    0xeb18_0580,
    0xeb18_0587,
    0xeb18_0586,
    0xeb18_0585,
    0xeb18_0584,
    0xeb18_058b,
];

fn word(bytes: &[u8], i: usize) -> Result<u32, String> {
    Ok(u32::from_be_bytes(
        bytes.get(i..i + 4).ok_or(MALFORMED)?.try_into().unwrap(),
    ))
}
fn put(bytes: &mut [u8], i: usize, value: u32) {
    bytes[i..i + 4].copy_from_slice(&value.to_be_bytes())
}

struct Table {
    state: RegionState,
    rows: Vec<Range<usize>>,
    next: usize,
    header: usize,
    end: usize,
    slots: u32,
}

impl Table {
    fn parse(raw: &[u8]) -> Result<Self, String> {
        let mut rows = Vec::new();
        let (state, _) = observe_unit_ranges(raw, |_, r| rows.push(r))?;
        if state.version != 17 {
            return Err(MALFORMED.into());
        }
        let env = 16 + 8 * word(raw, 12)? as usize;
        let next = env + 12 + 8 * word(raw, env + 4)? as usize;
        let sum = if word(raw, next + 12)? == 4 { 8 } else { 4 };
        let header = next
            + 16
            + state
                .maps
                .iter()
                .map(|m| 8 + 4 * m.values.len() + sum)
                .sum::<usize>();
        let end = rows.last().map_or(header + 12, |r| r.end);
        let slots = word(raw, header + 4)?;
        if word(raw, header)? as usize != rows.len()
            || word(raw, header + 8)? != 13
            || word(raw, end)? != 6
        {
            return Err(MALFORMED.into());
        }
        Ok(Self {
            state,
            rows,
            next,
            header,
            end,
            slots,
        })
    }
    fn unit<'a>(&self, raw: &'a [u8], entry: u32, slot: Option<u32>) -> Result<Record<'a>, String> {
        let mut matches = self
            .state
            .units
            .iter()
            .zip(&self.rows)
            .filter(|(u, r)| u.id == entry && slot.is_none_or(|i| word(raw, r.start) == Ok(i)));
        let (_, range) = matches.next().ok_or(MALFORMED)?;
        if matches.next().is_some() {
            return Err(MALFORMED.into());
        }
        Record::parse(&raw[range.clone()])
    }
}

struct Record<'a> {
    bytes: &'a [u8],
    transform: usize,
    links: usize,
    slot: u32,
    uid: u32,
}
impl<'a> Record<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self, String> {
        // v17 writes the optional uniform scale before the rotation matrix.
        let transform = match bytes.get(28..30) {
            Some([0, 14]) => 30,
            Some([0, 15]) if word(bytes, 4)? == REPRESENTATIVE => 34,
            _ => return Err(MALFORMED.into()),
        };
        let links = transform + 68 + 8 * word(bytes, transform + 64)? as usize;
        if links + 4 + 4 * word(bytes, links)? as usize != bytes.len() {
            return Err(MALFORMED.into());
        }
        Ok(Self {
            bytes,
            transform,
            links,
            slot: word(bytes, 0)?,
            uid: word(bytes, 8)?,
        })
    }
    fn pos(&self) -> [f32; 3] {
        std::array::from_fn(|i| {
            f32::from_bits(word(self.bytes, self.transform + 36 + 4 * i).unwrap())
        })
    }
    fn connected(&self, expected: &[u32]) -> bool {
        self.bytes[self.links + 4..]
            .chunks_exact(4)
            .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
            .eq(expected.iter().copied())
    }
    fn bin(&self, id: u32) -> Option<u32> {
        self.bytes[self.transform + 68..self.links]
            .chunks_exact(8)
            .find(|b| b[..4] == id.to_be_bytes())
            .map(|b| u32::from_be_bytes(b[4..].try_into().unwrap()))
    }
    // Both local records must target their own regional site, never the donor
    // or the first site. Rewrite only the existing retail reference bin.
    fn emit_local(
        &self,
        out: &mut Vec<u8>,
        slot: u32,
        uid: u32,
        pos: [f32; 3],
        axis: [f32; 2],
        peer: u32,
        target: u32,
    ) -> Result<(), String> {
        let start = out.len();
        self.emit(out, slot, uid, pos, axis, &[peer]);
        let bin = out[start + 98..start + self.links]
            .chunks_exact_mut(8)
            .find(|bin| bin[..4] == TARGET.to_be_bytes())
            .ok_or(MALFORMED)?;
        if word(bin, 4)? != WORK_UID {
            return Err(MALFORMED.into());
        }
        put(bin, 4, target);
        Ok(())
    }
    fn emit(
        &self,
        out: &mut Vec<u8>,
        slot: u32,
        uid: u32,
        pos: [f32; 3],
        axis: [f32; 2],
        links: &[u32],
    ) {
        let start = out.len();
        let city = uid == CITY_UID;
        out.extend_from_slice(&self.bytes[..30]);
        let transform = if city {
            out[start + 29] |= 1;
            out.extend_from_slice(&BORDER_SCALE.to_be_bytes());
            34
        } else {
            30
        };
        out.extend_from_slice(&self.bytes[self.transform..self.links]);
        let b = &mut out[start..];
        put(b, 0, slot);
        put(b, 8, uid);
        for k in 0..2 {
            put(b, 20 + k * 4, (pos[k] / (2. * HALF) + 0.5).to_bits());
        }
        let [x, y] = axis;
        for (k, v) in [x, y, 0., -y, x, 0., 0., 0., 1.]
            .into_iter()
            .chain(pos)
            .enumerate()
        {
            put(b, transform + k * 4, v.to_bits());
        }
        // The one-city region has no trade partners. Never inherit the
        // highway, rail, water or air partner counts of the donor city.
        if city {
            for bin in b[transform + 68..].chunks_exact_mut(8) {
                if matches!(
                    word(bin, 0),
                    Ok(0x6c70_c8c2 | 0x02ec_1cac | 0x7ebf_2822 | 0x065b_bc0e)
                ) {
                    put(bin, 4, 0);
                }
            }
        }
        out.extend_from_slice(&(links.len() as u32).to_be_bytes());
        out.extend(links.iter().flat_map(|v| v.to_be_bytes()));
    }
}

pub(super) fn append(
    packed: &[u8],
    ep1: &Package,
    instance: u32,
    sites: &[Placement],
) -> Result<Vec<u8>, String> {
    let raw = unpack_gz(packed)?;
    let current = Table::parse(&raw)?;
    let id = dbpf::ResourceId {
        type_id: BOOT,
        group: 0xdacb_5a49,
        instance,
    };
    let stock = unpack_gz(
        &ep1.read(ep1.entry(id).ok_or(MALFORMED)?)
            .map_err(|e| e.to_string())?,
    )?;
    let donor = Table::parse(&stock)?;
    let mut out = raw[..current.end].to_vec();
    let region = instance == REGION;
    let count = u32::try_from(sites.len()).map_err(|_| MALFORMED)?;
    let pairs = count.checked_mul(2).ok_or(MALFORMED)?;
    let n = pairs.checked_add(u32::from(region)).ok_or(MALFORMED)?;
    let slot = current.slots;
    let uid = word(&raw, current.next)?;
    let next_uid = if region {
        uid.max(
            site_ids(sites.len() - 1)?
                .1
                .checked_add(1)
                .ok_or(MALFORMED)?,
        )
    } else {
        uid.checked_add(pairs).ok_or(MALFORMED)?
    };
    put(&mut out, current.next, next_uid);
    put(
        &mut out,
        current.header,
        (current.rows.len() as u32)
            .checked_add(n)
            .ok_or(MALFORMED)?,
    );
    put(
        &mut out,
        current.header + 4,
        slot.checked_add(n).ok_or(MALFORMED)?,
    );
    let (work, controller) = if region {
        let city = donor.unit(&stock, REPRESENTATIVE, Some(2))?;
        let work = donor.unit(&stock, EMPTY, Some(7))?;
        let controller = donor.unit(&stock, CONTRIBUTOR, Some(55))?;
        if [city.uid, work.uid, controller.uid] != [CITY_UID, WORK_UID, LINK_UID]
            || !controller.connected(&[2, 7])
        {
            return Err(MALFORMED.into());
        }
        let links: Vec<_> = (0..count)
            .flat_map(|i| [slot + 2 * i + 2, slot + 2 * i + 1])
            .collect();
        city.emit(
            &mut out,
            slot,
            CITY_UID,
            [0., 0., sites[0].site[2]],
            [1., 0.],
            &links,
        );
        (work, controller)
    } else {
        (
            donor.unit(&stock, PROXY, Some(5))?,
            donor.unit(&stock, LOCAL_LINK, Some(24))?,
        )
    };
    for (i, p) in sites.iter().enumerate() {
        let (work_uid, link_uid) = site_ids(i)?;
        let offset = i as u32 * 2;
        let base = slot + offset + u32::from(region);
        let [dx, dy] = p.axis;
        let site_axis = [-dy, dx];
        let link_axis = [-dx, -dy];
        // Retail controller sits to the left of the junction, facing the road.
        let [x, y, z] = p.junction;
        let link = [x - 15.45 * dy, y + 15.45 * dx, z];
        if region {
            work.emit(
                &mut out,
                base,
                work_uid,
                p.site,
                site_axis,
                &[base + 1, slot],
            );
            controller.emit(&mut out, base + 1, link_uid, link, link_axis, &[slot, base]);
        } else {
            work.emit_local(
                &mut out,
                base,
                uid + offset,
                p.site,
                site_axis,
                base + 1,
                work_uid,
            )?;
            controller.emit_local(
                &mut out,
                base + 1,
                uid + offset + 1,
                link,
                link_axis,
                base,
                work_uid,
            )?;
        }
    }
    out.extend_from_slice(&raw[current.end..]);
    gzip_deterministic(&out)
}

pub(super) fn verify(
    packed: &[u8],
    instance: u32,
    points: &[[f32; 2]],
) -> Result<Vec<[[f32; 3]; 2]>, String> {
    let raw = unpack_gz(packed)?;
    let table = Table::parse(&raw)?;
    let mut ids = std::collections::BTreeSet::new();
    let mut slots = std::collections::BTreeSet::new();
    let next = word(&raw, table.next)?;
    let region = instance == REGION;
    let mut sites = Vec::new();
    let mut links = Vec::new();
    for (u, r) in table.state.units.iter().zip(&table.rows) {
        let uid = word(&raw, r.start + 8)?;
        let slot = word(&raw, r.start)?;
        if uid >= next || !ids.insert(uid) || slot >= table.slots || !slots.insert(slot) {
            return Err(MALFORMED.into());
        }
        match (region, u.id) {
            (true, EMPTY) | (false, PROXY) => sites.push(Record::parse(&raw[r.clone()])?),
            (true, CONTRIBUTOR) | (false, LOCAL_LINK) => {
                links.push(Record::parse(&raw[r.clone()])?)
            }
            _ => {}
        }
    }
    if sites.len() != points.len() || links.len() != points.len() {
        return Err(MALFORMED.into());
    }
    let (origin, scale) = if region {
        (REPRESENTATIVE, BORDER_SCALE)
    } else {
        (0x9085_e5ac, 1.)
    };
    let mut anchors = table.state.units.iter().filter(|u| u.id == origin);
    let anchor = anchors.next().ok_or(MALFORMED)?;
    if anchors.next().is_some() || anchor.position[..2] != [0., 0.] || anchor.scale != scale {
        return Err(MALFORMED.into());
    }
    let city = if region {
        let city = table.unit(&raw, REPRESENTATIVE, None)?;
        let expected: Vec<_> = links
            .iter()
            .zip(&sites)
            .flat_map(|(l, s)| [l.slot, s.slot])
            .collect();
        if city.uid != CITY_UID || !city.connected(&expected) {
            return Err(MALFORMED.into());
        }
        Some(city)
    } else {
        None
    };
    // The pre-isolation city uses stock entries. Only its final, private
    // utility network receives new IDs. The region keeps its stock entries.
    let private = instance == CITY && !table.state.curves.iter().any(|c| c.entry_id == ACCESS);
    let entry = |id| {
        if private {
            crate::native_8k::utility_entry(table.state.environment, id)
        } else {
            id
        }
    };
    let access_id = entry(ACCESS);
    let highway_id = entry(HIGHWAY_GROUND);
    // A site has its own access path. Validate each path as a continuous
    // chain and match by endpoint, independent of the path serialization order.
    let mut paths = std::collections::BTreeMap::new();
    for curve in table
        .state
        .curves
        .iter()
        .filter(|c| c.entry_id == access_id)
    {
        let (_, end) = paths
            .entry(curve.path)
            .or_insert((curve.controls[0], curve.controls[0]));
        if *end != curve.controls[0] {
            return Err(MALFORMED.into());
        }
        *end = curve.controls[3];
    }
    if paths.len() != points.len() {
        return Err(MALFORMED.into());
    }
    let mut result = Vec::with_capacity(points.len());
    for (i, ((site, link), point)) in sites.iter().zip(&links).zip(points).enumerate() {
        let (work_uid, link_uid) = site_ids(i)?;
        if let Some(c) = &city {
            if site.uid != work_uid
                || link.uid != link_uid
                || !site.connected(&[link.slot, c.slot])
                || !link.connected(&[c.slot, site.slot])
                || MATERIALS.iter().any(|&id| link.bin(id).is_none())
            {
                return Err(MALFORMED.into());
            }
        } else if !site.connected(&[link.slot])
            || !link.connected(&[site.slot])
            || site.bin(TARGET) != Some(work_uid)
            || link.bin(TARGET) != Some(work_uid)
        {
            return Err(MALFORMED.into());
        }
        let pos = site.pos();
        let &(junction, _) = paths
            .values()
            .find(|(_, end)| *end == pos)
            .ok_or(MALFORMED)?;
        if pos[..2] != *point
            || !table.state.curves.iter().any(|c| {
                c.entry_id == highway_id && (c.controls[0] == junction || c.controls[3] == junction)
            })
        {
            return Err(MALFORMED.into());
        }
        result.push([pos, link.pos()]);
    }
    Ok(result)
}

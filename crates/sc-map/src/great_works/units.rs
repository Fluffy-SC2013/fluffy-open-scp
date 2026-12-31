//! Preserve the v17 bootstrap (including map sums, existing units, path sets
//! and the opaque trailer). Only donor records and the table counters change.
use super::*;
use crate::multi_city::{gzip_deterministic, unpack_gz};
use sc_properties::region_state::{RegionState, observe_unit_ranges};
use std::ops::Range;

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
    links: usize,
    slot: u32,
    uid: u32,
}
impl<'a> Record<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self, String> {
        // All five records have explicit orientation and position, no scale.
        if bytes.get(28..30) != Some(&[0, 14]) {
            return Err(MALFORMED.into());
        }
        let links = 98 + 8 * word(bytes, 94)? as usize;
        if links + 4 + 4 * word(bytes, links)? as usize != bytes.len() {
            return Err(MALFORMED.into());
        }
        Ok(Self {
            bytes,
            links,
            slot: word(bytes, 0)?,
            uid: word(bytes, 8)?,
        })
    }
    fn pos(&self) -> [f32; 3] {
        std::array::from_fn(|i| f32::from_bits(word(self.bytes, 66 + 4 * i).unwrap()))
    }
    fn connected(&self, expected: &[u32]) -> bool {
        self.bytes[self.links + 4..]
            .chunks_exact(4)
            .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
            .eq(expected.iter().copied())
    }
    fn bin(&self, id: u32) -> Option<u32> {
        self.bytes[98..self.links]
            .chunks_exact(8)
            .find(|b| b[..4] == id.to_be_bytes())
            .map(|b| u32::from_be_bytes(b[4..].try_into().unwrap()))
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
        out.extend_from_slice(&self.bytes[..self.links]);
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
            put(b, 30 + k * 4, v.to_bits());
        }
        // The one-city region has no trade partners. Never inherit the
        // highway, rail, water or air partner counts of the donor city.
        if uid == CITY_UID {
            for bin in b[98..].chunks_exact_mut(8) {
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
    p: &Placement,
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
    let n = if region { 3 } else { 2 };
    let slot = current.slots;
    let uid = word(&raw, current.next)?;
    let next_uid = if region {
        uid.max(LINK_UID + 1)
    } else {
        uid.checked_add(2).ok_or(MALFORMED)?
    };
    put(&mut out, current.next, next_uid);
    put(&mut out, current.header, current.rows.len() as u32 + n);
    put(&mut out, current.header + 4, slot + n);
    let [dx, dy] = p.axis;
    let site_axis = [-dy, dx];
    let link_axis = [-dx, -dy];
    // In both Cape Trinity bootstrap layers the controller is offset to the
    // left of the access junction, facing back along the access road.
    let [x, y, z] = p.junction;
    let link = [x - 15.45 * dy, y + 15.45 * dx, z];
    if region {
        let city = donor.unit(&stock, REPRESENTATIVE, Some(2))?;
        let work = donor.unit(&stock, EMPTY, Some(7))?;
        let controller = donor.unit(&stock, CONTRIBUTOR, Some(55))?;
        if [city.uid, work.uid, controller.uid] != [CITY_UID, WORK_UID, LINK_UID]
            || !controller.connected(&[2, 7])
        {
            return Err(MALFORMED.into());
        }
        city.emit(
            &mut out,
            slot,
            CITY_UID,
            [0., 0., p.site[2]],
            [1., 0.],
            &[slot + 2, slot + 1],
        );
        work.emit(
            &mut out,
            slot + 1,
            WORK_UID,
            p.site,
            site_axis,
            &[slot + 2, slot],
        );
        controller.emit(
            &mut out,
            slot + 2,
            LINK_UID,
            link,
            link_axis,
            &[slot, slot + 1],
        );
    } else {
        donor.unit(&stock, PROXY, Some(5))?.emit(
            &mut out,
            slot,
            uid,
            p.site,
            site_axis,
            &[slot + 1],
        );
        donor.unit(&stock, LOCAL_LINK, Some(24))?.emit(
            &mut out,
            slot + 1,
            uid + 1,
            link,
            link_axis,
            &[slot],
        );
    }
    out.extend_from_slice(&raw[current.end..]);
    gzip_deterministic(&out)
}

pub(super) fn verify(
    packed: &[u8],
    instance: u32,
    point: [f32; 2],
) -> Result<[[f32; 3]; 2], String> {
    let raw = unpack_gz(packed)?;
    let table = Table::parse(&raw)?;
    let mut ids = std::collections::BTreeSet::new();
    let next = word(&raw, table.next)?;
    for r in &table.rows {
        let uid = word(&raw, r.start + 8)?;
        if uid >= next || !ids.insert(uid) {
            return Err(MALFORMED.into());
        }
    }
    let one = |id| table.unit(&raw, id, None);
    let (site, controller) = if instance == REGION {
        let c = one(REPRESENTATIVE)?;
        let w = one(EMPTY)?;
        let link = one(CONTRIBUTOR)?;
        if [c.uid, w.uid, link.uid] != [CITY_UID, WORK_UID, LINK_UID]
            || !c.connected(&[link.slot, w.slot])
            || !w.connected(&[link.slot, c.slot])
            || !link.connected(&[c.slot, w.slot])
            || MATERIALS.iter().any(|&id| link.bin(id).is_none())
        {
            return Err(MALFORMED.into());
        }
        (w, link)
    } else {
        let proxy = one(PROXY)?;
        let link = one(LOCAL_LINK)?;
        if !proxy.connected(&[link.slot])
            || !link.connected(&[proxy.slot])
            || proxy.bin(TARGET) != Some(WORK_UID)
            || link.bin(TARGET) != Some(WORK_UID)
        {
            return Err(MALFORMED.into());
        }
        (proxy, link)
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
    let mut access = table
        .state
        .curves
        .iter()
        .filter(|c| c.entry_id == access_id);
    let first = access.next().ok_or(MALFORMED)?;
    let junction = first.controls[0];
    let mut end = first.controls[3];
    for c in access {
        if c.controls[0] != end || c.path != first.path {
            return Err(MALFORMED.into());
        }
        end = c.controls[3];
    }
    if site.pos()[..2] != point
        || end != site.pos()
        || !table.state.curves.iter().any(|c| {
            c.entry_id == highway_id && (c.controls[0] == junction || c.controls[3] == junction)
        })
    {
        return Err(MALFORMED.into());
    }
    Ok([site.pos(), controller.pos()])
}

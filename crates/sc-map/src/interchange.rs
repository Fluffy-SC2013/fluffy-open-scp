//! Retail interchange bootstrap unit and its three baked junction segments.
use crate::multi_city::{city_boot_instance, gzip_deterministic, unpack_gz};
use dbpf::{Package, ResourceId};
use sc_properties::region_state::{observe_unit_ranges, read_state};

pub const INTERNAL: u32 = 0x7bca0112;
pub const CITY_ROAD: u32 = 0x6f3f4505;
pub const UNIT: u32 = 0x30360939;
pub struct Placement {
    pub city: u32,
    pub position: [f32; 3],
    pub rotation: [f32; 9],
}
pub fn regional(entry: u32) -> bool {
    crate::transport::is_highway_entry(entry) || matches!(entry, INTERNAL | CITY_ROAD | crate::great_works::ACCESS)
}
fn word(b: &[u8], at: usize) -> Result<u32, String> {
    Ok(u32::from_be_bytes(
        b.get(at..at + 4)
            .ok_or("mapEditor.invalidExit")?
            .try_into()
            .unwrap(),
    ))
}
fn put(b: &mut [u8], at: usize, value: u32) {
    b[at..at + 4].copy_from_slice(&value.to_be_bytes());
}

fn append(
    raw: &[u8],
    donor: &[u8],
    exits: &[&Placement],
    origin: [f32; 2],
    size: f32,
) -> Result<Vec<u8>, String> {
    let mut records = Vec::new();
    let (before, _) = observe_unit_ranges(raw, |_, r| records.push(r))?;
    if before.version != 17 {
        return Err("Unsupported interchange bootstrap version".into());
    }
    let env_at = 16 + 8 * word(raw, 12)? as usize;
    let uid_at = env_at + 12 + 8 * word(raw, env_at + 4)? as usize;
    let first_uid = word(raw, uid_at)?;
    let maps_at = uid_at + 8;
    let sum_bytes = if word(raw, maps_at + 4)? == 4 { 8 } else { 4 };
    let table = maps_at
        + 8
        + before
            .maps
            .iter()
            .map(|m| 8 + 4 * m.values.len() + sum_bytes)
            .sum::<usize>();
    let first = table + 12;
    let end = records.last().map_or(first, |r| r.end);
    let count = word(raw, table)?;
    let slots = word(raw, table + 4)?;
    if count as usize != records.len() || word(raw, table + 8)? != 13 || word(raw, end)? != 6 {
        return Err("Invalid interchange unit table".into());
    }
    let n = exits.len() as u32;
    let mut out = raw[..end].to_vec();
    put(
        &mut out,
        first - 12,
        count.checked_add(n).ok_or("Unit count overflow")?,
    );
    put(
        &mut out,
        first - 8,
        slots.checked_add(n).ok_or("Slot overflow")?,
    );
    put(
        &mut out,
        uid_at,
        first_uid.checked_add(n).ok_or("UID overflow")?,
    );
    for (i, e) in exits.iter().enumerate() {
        let mut record = donor.to_vec();
        let pos = [
            e.position[0] - origin[0],
            e.position[1] - origin[1],
            e.position[2],
        ];
        put(&mut record, 0, slots + i as u32);
        put(&mut record, 8, first_uid + i as u32);
        for j in 0..2 {
            put(&mut record, 20 + 4 * j, (pos[j] / size + 0.5).to_bits());
        }
        for (j, v) in e.rotation.iter().chain(pos.iter()).enumerate() {
            put(&mut record, 30 + j * 4, v.to_bits());
        }
        out.extend(record);
    }
    out.extend_from_slice(&raw[end..]);
    let state = read_state(&out)?;
    if state.units.len() != before.units.len() + exits.len()
        || state.units[before.units.len()..]
            .iter()
            .zip(exits)
            .any(|(u, e)| {
                u.id != UNIT
                    || u.rotation != e.rotation
                    || u.position
                        != [
                            e.position[0] - origin[0],
                            e.position[1] - origin[1],
                            e.position[2],
                        ]
            })
    {
        return Err("Interchange bootstrap readback failed".into());
    }
    for e in exits {
        let at = |x: f32, y: f32| {
            [
                e.position[0] - origin[0] + x * e.rotation[0] + y * e.rotation[3],
                e.position[1] - origin[1] + x * e.rotation[1] + y * e.rotation[4],
                e.position[2],
            ]
        };
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 0.02);
        let center = at(0., 88.);
        for endpoint in [at(-128., 88.), at(128., 88.)] {
            if !state.curves.iter().any(|curve| {
                curve.entry_id == crate::transport::HIGHWAY_GROUND
                    && (near(curve.controls[0], endpoint) || near(curve.controls[3], endpoint))
            }) {
                return Err("Interchange highway connection readback failed".into());
            }
        }
        for endpoint in [at(-128., 88.), at(128., 88.), at(0., -40.)] {
            if !state.curves.iter().any(|c| {
                c.entry_id == INTERNAL
                    && near(c.controls[0], center)
                    && near(c.controls[3], endpoint)
            }) {
                return Err("Interchange junction readback failed".into());
            }
        }
        if !state
            .curves
            .iter()
            .any(|c| c.entry_id == CITY_ROAD && near(c.controls[0], at(0., -40.)))
        {
            return Err("Interchange city road readback failed".into());
        }
    }
    Ok(out)
}
pub fn install(
    map: &[u8],
    ep1: &Package,
    exits: &[Placement],
    cities: &[(u32, [f32; 2], f32)],
    region_size: f32,
) -> Result<Vec<u8>, String> {
    let id = ResourceId {
        type_id: 0x08068aed,
        group: 0xaca226c2,
        instance: 0x021bda2e,
    };
    let stock = unpack_gz(
        &ep1.read(ep1.entry(id).ok_or("Missing retail interchange donor")?)
            .map_err(|e| e.to_string())?,
    )?;
    let mut range = None;
    observe_unit_ranges(&stock, |entry, r| {
        if entry == UNIT {
            range = Some(r)
        }
    })?;
    let donor = &stock[range.ok_or("Missing retail interchange")?];
    if donor.len() != 102
        || donor[28..30] != 14u16.to_be_bytes()
        || word(donor, 94)? != 0
        || word(donor, 98)? != 0
    {
        return Err("Unsupported interchange donor".into());
    }
    let mut rows = dbpf::memory::entries(map).map_err(|e| e.to_string())?;
    let mut apply = |inst, selection: Vec<&Placement>, origin, size| -> Result<(), String> {
        let row = rows
            .iter_mut()
            .find(|r| r.id.type_id == id.type_id && r.id.instance == inst)
            .ok_or("Missing interchange bootstrap")?;
        row.data = gzip_deterministic(&append(
            &unpack_gz(&row.data)?,
            donor,
            &selection,
            origin,
            size,
        )?)?;
        Ok(())
    };
    apply(0x7439cb9c, exits.iter().collect(), [0., 0.], region_size)?;
    for (i, (uid, origin, size)) in cities.iter().enumerate() {
        let selection: Vec<_> = exits.iter().filter(|e| e.city == *uid).collect();
        if !selection.is_empty() {
            let bootstrap = if cities.len() == 1 && *size == 8192. {
                0x031bdb87
            } else {
                city_boot_instance(i, *uid)
            };
            apply(bootstrap, selection, *origin, *size)?;
        }
    }
    crate::half_coast::write_overlay(&rows)
}

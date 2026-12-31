//! Validate the bytes consumed by the game, including cached build outputs.
use super::{unpack, verify_discovery};
use dbpf::OverlayEntry;
use sc_properties::{PropertyFile, Value};

pub const CONTRACT: &str = "openscp.map-output/8k-20270101-border";
const BAD: &str = "mapEditor.invalidExpandedOutput";
const SHALLOW: &str = "mapEditor.shallowExpandedWater";

// Round to the native height grid so the nearest fully wet 2x2 cell retains 10 metres after
// subtracting the 48 raw units used in the simulation water-depth field.
fn limits(sea: f64) -> (f64, f64) {
    let rpm = crate::native_height::RAW_PER_METER;
    let plane = (sea + 1024.) * rpm;
    (plane, (plane - 10. * rpm - 50.).round())
}

pub fn finish_water(h: &mut [u16], sea: f64) -> Result<(), String> {
    let (plane, limit) = limits(sea as f32 as f64);
    for v in h {
        if f64::from(*v) < plane {
            if limit < 0. {
                return Err(SHALLOW.into());
            }
            *v = (*v).min(limit as u16);
        }
    }
    Ok(())
}

fn single<'a>(
    rows: &'a [OverlayEntry],
    test: impl Fn(&dbpf::ResourceId) -> bool,
) -> Result<&'a [u8], String> {
    let mut matches = rows.iter().filter(|r| test(&r.id));
    let row = matches.next().ok_or(BAD)?;
    if matches.next().is_some() {
        return Err(BAD.into());
    }
    Ok(&row.data)
}

pub fn verify(map: &[u8], env: u32) -> Result<(), String> {
    verify_discovery(map, env)?;
    let rows = dbpf::memory::entries(map).map_err(|e| e.to_string())?;
    crate::great_works::verify(&rows)?;
    for quality in 0..4 {
        let lib = single(&rows, |k| {
            k.type_id == 0x0469a3f7 && k.group == 0x40212004 && k.instance == quality
        })?;
        if !super::dataview::verified(lib) {
            return Err(BAD.into());
        }
    }
    // Region and city descriptors share an instance. Group IDs are project-specific.
    let mut sea_level = None;
    for row in rows
        .iter()
        .filter(|r| r.id.type_id == 0x00b1b104 && r.id.instance == 0x51e7a18d)
    {
        let props = PropertyFile::parse(&row.data).map_err(|_| BAD)?;
        if let Some(p) = props.get(crate::authored_environment::SEA_PROPERTY) {
            let Some(Value::Float(sea)) = p.scalar() else {
                return Err(BAD.into());
            };
            if !sea.is_finite() || sea_level.replace(f64::from(*sea)).is_some() {
                return Err(BAD.into());
            }
        }
    }
    let (plane, limit) = limits(sea_level.ok_or(BAD)?);
    let height = single(&rows, |k| {
        k.type_id == 0x03e421f0 && k.group == env && k.instance == 0x8238c400
    })?;
    if height.len() != 20 + 1024 * 1024 * 2 {
        return Err(BAD.into());
    }
    for v in height[20..].chunks_exact(2) {
        let z = f64::from(u16::from_le_bytes([v[0], v[1]]));
        if z < plane && z > limit {
            return Err(SHALLOW.into());
        }
    }
    let mut found = false;
    for entry in rows.iter().filter(|r| r.id.type_id == 0x08068aed) {
        let raw = unpack(&entry.data)?;
        let state = sc_properties::region_state::read_state(&raw)?;
        if state.environment != env {
            continue;
        }
        if found
            || state.maps.is_empty()
            || state
                .maps
                .iter()
                .any(|m| m.size != 512 || m.values.len() != 512 * 512)
        {
            return Err(BAD.into());
        }
        crate::deposit_bins::verify(&raw)?;
        super::utilities::verify(&rows, &state)?;
        super::link_graphics::verify(&rows, &state)?;
        found = true;
        let script = u32::from_be_bytes(raw.get(4..8).ok_or(BAD)?.try_into().unwrap());
        let sim = single(&rows, |k| {
            k.type_id == 0x00b1b104 && k.group == 0x40800200 && k.instance == script
        })?;
        let prop = PropertyFile::parse(sim).map_err(|_| BAD)?;
        super::region_border::verify(&rows, script)?;
        let Some([Value::BoundingBox { min, max }]) = prop.get(0x07e0ac05).and_then(|p| p.array())
        else {
            return Err(BAD.into());
        };
        if min[..2] != [-4096.; 2] || max[..2] != [4096.; 2] {
            return Err(BAD.into());
        }
    }
    if !found {
        return Err(BAD.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_shallow_cells_and_graded_banks_are_checked_without_moving_land() {
        let mut h = [100, 4927, 4928, 5500];
        finish_water(&mut h, -870.).unwrap();
        assert_eq!(h, [100, 4558, 4928, 5500]);
        let once = h;
        finish_water(&mut h, -870.).unwrap();
        assert_eq!(h, once);
        assert!(finish_water(&mut [0], -1020.).is_err());
    }
}

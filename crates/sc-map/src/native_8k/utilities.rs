//! Regional highways do not join the city pipe pools. Retail normally puts
//! 6F3F4505 inside CityBox. Our 8192 m CityBox includes the regional highway.
//! Keep the region, original path properties and all road geometry intact.
use super::{properties_unchanged_except, read};
use crate::transport::{HIGHWAY_BRIDGE, HIGHWAY_GROUND, HIGHWAY_TUNNEL};
use dbpf::{OverlayEntry, Package, ResourceId};
use sc_properties::{
    Key, Kind, PropertyFile, Value,
    region_state::{RegionState, observe_path_entries},
};
use std::collections::BTreeMap;

const PROP: u32 = 0x00b1b104;
const SIM: u32 = 0x40e0c400;
const ART: u32 = 0x40e1c400;
const FILTERS: u32 = 0x0d6498e8;
const POWER: u32 = 0x5dfac324;
const WATER_AND_SEWAGE: u32 = 0xc0d6deee;
const HIGHWAYS: [u32; 5] = [
    HIGHWAY_GROUND,
    HIGHWAY_BRIDGE,
    HIGHWAY_TUNNEL,
    crate::interchange::INTERNAL,
    0xbfe01791, // Great Works spur
];

fn prop(group: u32, instance: u32) -> ResourceId {
    ResourceId {
        type_id: PROP,
        group,
        instance,
    }
}

/// The private simulation and graphics rows must have the same instance:
/// cEcoGameScripts resolves the NonSim group by simulation key.
pub fn utility_entry(environment: u32, original: u32) -> u32 {
    sc_properties::region_3d::fnv1_lower(&format!(
        "openscp_city_{environment:08x}_highway_{original:08x}"
    ))
}

#[derive(Default)]
pub(super) struct Bindings(Vec<(usize, u32, u32)>);

impl Bindings {
    pub fn inspect(raw: &[u8], env: u32) -> Result<(RegionState, Self), String> {
        let mut bindings = Self::default();
        let state = observe_path_entries(raw, |id, at| {
            if HIGHWAYS.contains(&id) {
                bindings.0.push((at, id, utility_entry(env, id)));
            }
        })?;
        if state.environment != env {
            return Err("Incorrect city environment for highway bindings".into());
        }
        Ok((state, bindings))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    fn replace(&self, raw: &mut [u8], restore: bool) -> Result<(), String> {
        for &(at, stock, private) in &self.0 {
            let (from, to) = if restore {
                (private, stock)
            } else {
                (stock, private)
            };
            let id = raw
                .get_mut(at..at + 4)
                .ok_or("Truncated highway path table")?;
            if id != from.to_be_bytes() {
                return Err("Unexpected city highway path binding".into());
            }
            id.copy_from_slice(&to.to_be_bytes());
        }
        Ok(())
    }

    pub fn bind(&self, raw: &mut [u8]) -> Result<(), String> {
        self.replace(raw, false)
    }
    pub fn restore_checked(&self, raw: &mut [u8]) -> Result<(), String> {
        self.replace(raw, true)
    }
}

fn parse(bytes: &[u8]) -> Result<PropertyFile, String> {
    PropertyFile::parse(bytes).map_err(|e| e.to_string())
}

// SC::cTransportPipe::CreateNewPool reads the sink's 0D64C2A7, not the
// carrier's filter. 979CC22E is only the fallback for an unspecified sink.
// Use the actual untyped network keys from the retail city-side road.
fn networks(scripts: &Package, game: &Package) -> Result<[Key; 2], String> {
    let donor = parse(&read(scripts, prop(SIM, crate::interchange::CITY_ROAD))?)?;
    let members = donor
        .get(FILTERS)
        .and_then(|f| f.array())
        .ok_or("Missing city road networks")?;
    let key = |sink: u32, expected: u32| -> Result<Key, String> {
        let file = parse(&read(game, prop(0x40e1c500, sink))?)?;
        let Some(Value::Key(key)) = file.get(0x0d64c2a7).and_then(|f| f.scalar()) else {
            return Err(format!("Missing pipe filter on sink {sink:08x}"));
        };
        if key.instance != expected || !members.contains(&Value::Key(*key)) {
            return Err(format!(
                "City road excludes pipe filter for sink {sink:08x}"
            ));
        }
        Ok(*key)
    };
    let water = key(0x562a687d, WATER_AND_SEWAGE)?;
    if water != key(0x767285c0, WATER_AND_SEWAGE)? {
        return Err("Water and sewage networks differ".into());
    }
    Ok([key(0x6daa42eb, POWER)?, water])
}

fn extend(sim: &[u8], networks: &[Key; 2]) -> Result<Vec<u8>, String> {
    let mut file = parse(sim)?;
    let Some(Kind::Array(members)) = file
        .values
        .iter_mut()
        .find(|p| p.hash == FILTERS)
        .map(|p| &mut p.kind)
    else {
        return Err("Missing highway path filters".into());
    };
    if !members.iter().all(|v| matches!(v, Value::Key(_)))
        || !members
            .iter()
            .any(|v| matches!(v,Value::Key(k) if k.instance==0x979cc22e))
    {
        return Err("Invalid highway path filters".into());
    }
    for &network in networks {
        if !members.contains(&Value::Key(network)) {
            members.push(Value::Key(network));
        }
    }
    let result = file.encode_canonical().map_err(|e| e.to_string())?;
    properties_unchanged_except(sim, &result, &[FILTERS])?;
    if parse(&result)?.get(FILTERS) != file.get(FILTERS) {
        return Err("Highway filter writeback differs".into());
    }
    Ok(result)
}

pub(super) fn entries<'a>(
    cities: impl Iterator<Item = &'a Bindings>,
    scripts: &Package,
    game: &Package,
    source: &Package,
) -> Result<Vec<OverlayEntry>, String> {
    let used: BTreeMap<_, _> = cities
        .flat_map(|paths| paths.0.iter().map(|&(_, stock, id)| (stock, id)))
        .collect();
    if used.is_empty() {
        return Ok(vec![]);
    }
    let networks = networks(scripts, game)?;
    let mut rows = vec![];
    for (stock, id) in used {
        if matches!(id, 0 | u32::MAX)
            || [source, scripts, game].iter().any(|p| {
                p.entries().iter().any(|e| {
                    e.id.type_id == PROP && e.id.group & 0xffff == 0xc400 && e.id.instance == id
                })
            })
        {
            return Err("City highway path identity collision".into());
        }
        let sim = read(scripts, prop(SIM, stock))?;
        let art = read(game, prop(ART, stock))?;
        parse(&art)?;
        rows.push(OverlayEntry::new(prop(SIM, id), extend(&sim, &networks)?));
        rows.push(OverlayEntry::new(prop(ART, id), art));
    }
    Ok(rows)
}

/// Older map releases have no private entries. For every referenced alias
/// require both halves, including on archive readback before installation.
pub(super) fn verify(rows: &[OverlayEntry], state: &RegionState) -> Result<(), String> {
    for stock in HIGHWAYS {
        let id = utility_entry(state.environment, stock);
        if !state.curves.iter().any(|c| c.entry_id == id) {
            continue;
        }
        let get = |group| {
            rows.iter()
                .find(|r| r.id == prop(group, id))
                .ok_or("Missing city highway resource")
        };
        let file = parse(&get(SIM)?.data)?;
        parse(&get(ART)?.data)?;
        let filters = file
            .get(FILTERS)
            .and_then(|p| p.array())
            .ok_or("Missing city highway filters")?;
        for filter in [POWER, WATER_AND_SEWAGE, 0x979cc22e] {
            if !filters
                .iter()
                .any(|v| matches!(v,Value::Key(k) if k.instance==filter))
            {
                return Err("Incomplete city highway networks".into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sc_properties::region_state::{StateCurve, StateMap, read_state, write_state};
    use std::path::PathBuf;

    fn fixture() -> Vec<u8> {
        let ids = HIGHWAYS.into_iter().chain([
            crate::interchange::CITY_ROAD,
            crate::transport::RAIL_GROUND,
            crate::transport::SHIPPING_MAIN,
            HIGHWAY_GROUND,
        ]);
        write_state(&RegionState {
            version: 20,
            environment: 17,
            // The same words in map data must never be remapped.
            maps: vec![StateMap {
                id: HIGHWAY_BRIDGE,
                size: 1,
                values: vec![HIGHWAY_GROUND as i32],
            }],
            units: vec![],
            curves: ids
                .enumerate()
                .map(|(path, entry_id)| StateCurve {
                    path,
                    entry_id,
                    controls: std::array::from_fn(|i| [(3 * path + i) as f32, 0., 42.]),
                })
                .collect(),
        })
        .unwrap()
    }

    #[test]
    fn only_live_city_highway_records_change_and_unexpected_ids_fail_readback() {
        let mut raw = fixture();
        let original = raw.clone();
        let (before, paths) = Bindings::inspect(&raw, 17).unwrap();
        assert_eq!(paths.len(), 6);
        assert!(Bindings::inspect(&raw, 18).is_err());
        assert!(paths.restore_checked(&mut raw).is_err());
        paths.bind(&mut raw).unwrap();
        assert!(paths.bind(&mut raw).is_err());
        let after = read_state(&raw).unwrap();
        assert_eq!(after.maps[0].values, before.maps[0].values);
        for (old, new) in before.curves.iter().zip(after.curves.iter()) {
            let expected = if HIGHWAYS.contains(&old.entry_id) {
                utility_entry(17, old.entry_id)
            } else {
                old.entry_id
            };
            assert_eq!(new.entry_id, expected);
            assert_eq!(new.controls, old.controls);
        }
        paths.restore_checked(&mut raw).unwrap();
        assert_eq!(raw, original);
    }

    fn sources() -> (Package, Package, Package) {
        let dir = PathBuf::from(std::env::var_os("OPENSCP_MAP_SOURCE_DIR").unwrap());
        let scripts =
            Package::open(dir.join("../SimCityUserData/EcoGame/SimCity-Scripts_287520926.package"))
                .unwrap();
        let game = Package::open(dir.join("SimCity_Game.package")).unwrap();
        let source = Package::open(std::env::var_os("OPENSCP_HIGHWAY_FIXTURE").unwrap()).unwrap();
        (scripts, game, source)
    }

    #[test]
    #[ignore = "requires retail source and unprocessed 8K fixture"]
    fn retail_highways_gain_both_pipe_filters_and_keep_all_traffic_and_graphics() {
        let (scripts, game, source) = sources();
        let mut raw = fixture();
        let (_, paths) = Bindings::inspect(&raw, 17).unwrap();
        paths.bind(&mut raw).unwrap();
        let state = read_state(&raw).unwrap();
        let rows = entries([&paths].into_iter(), &scripts, &game, &source).unwrap();
        assert_eq!(rows.len(), HIGHWAYS.len() * 2);
        verify(&rows, &state).unwrap();
        for stock in HIGHWAYS {
            let get = |group| {
                &rows
                    .iter()
                    .find(|r| r.id == prop(group, utility_entry(17, stock)))
                    .unwrap()
                    .data
            };
            assert_eq!(get(ART), &read(&game, prop(ART, stock)).unwrap());
            let original = parse(&read(&scripts, prop(SIM, stock)).unwrap()).unwrap();
            let updated = parse(get(SIM)).unwrap();
            let a = original.get(FILTERS).unwrap().array().unwrap();
            let b = updated.get(FILTERS).unwrap().array().unwrap();
            assert!(b.starts_with(a));
            assert_eq!(b.len(), a.len() + 2);
        }
        let mut missing = rows.clone();
        missing.pop();
        assert!(verify(&missing, &state).is_err());
        let mut damaged = rows;
        damaged
            .iter_mut()
            .find(|r| r.id == prop(SIM, utility_entry(17, HIGHWAY_GROUND)))
            .unwrap()
            .data = read(&scripts, prop(SIM, HIGHWAY_GROUND)).unwrap();
        assert!(verify(&damaged, &state).is_err());
    }

    #[test]
    #[ignore = "requires retail source and unprocessed 8K fixture"]
    fn native_processor_rebinds_city_and_preserves_region_and_runtime() {
        let (scripts, game, source) = sources();
        let app = Package::open(
            PathBuf::from(std::env::var_os("OPENSCP_MAP_SOURCE_DIR").unwrap())
                .join("SimCity_App.package"),
        )
        .unwrap();
        let output = super::super::process(
            &source,
            &scripts,
            &game,
            &app,
            super::super::RUNTIME,
            "HighwayTest",
        )
        .unwrap();
        assert!(output.receipt.city_highway_utility_paths > 0);
        assert!(output.receipt.highway_traffic_starters > 0);
        assert_eq!(output.shared_runtime, super::super::RUNTIME);
        eprintln!(
            "city roads={} traffic={} output={}",
            output.receipt.city_highway_utility_paths,
            output.receipt.highway_traffic_starters,
            output.receipt.map_sha256
        );
    }
}

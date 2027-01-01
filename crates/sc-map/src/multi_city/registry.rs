//! Construct the same retail UI cards when compiling or reopening an isolated road-only region.
//! Only numeric fields and a validated template token can enter the shared scripts.
use super::*;

pub(super) fn city_keys(index: usize, uid: u32) -> (u32, u32) {
    if index == 0 {
        (
            fnv1_lower("openscp_halfcoast_city_name"),
            fnv1_lower("openscp_halfcoast_city_description"),
        )
    } else {
        (
            fnv1_lower(&format!("openscp_halfcoast_city_{}_name", uid)),
            fnv1_lower(&format!("openscp_halfcoast_city_{}_description", uid)),
        )
    }
}

pub(super) fn city_card(
    template: &str,
    uid: u32,
    (name_hash, desc_hash): (u32, u32),
    scores: [u8; 5],
    buildable: u8,
    has_rail: bool,
    has_ship: bool,
) -> String {
    format!(
        r#"{uid}:{{cityName:"{template}.json!0x{name_hash:08x}",cityDescription:"{template}.json!0x{desc_hash:08x}",percentageBuildable:"{buildable}",residentialDesirability:"3",wind:"{wind}",water:"{water}",coal:"{coal}",rawOre:"{ore}",crudeOil:"{oil}",tornadoes:"0",earthquakes:"0",rail:"{has_rail}",shipping:"{has_ship}",resources:[]}}"#,
        wind = scores[0],
        water = scores[1],
        coal = scores[2],
        ore = scores[3],
        oil = scores[4],
    )
}

pub(super) fn region_card(template: &str, city_cards_js: &[String]) -> String {
    let reg_name_hash = fnv1_lower("openscp_halfcoast_region_name");
    let reg_desc_hash = fnv1_lower("openscp_halfcoast_region_description");
    format!(
        r#"{template}:{{Enabled:1,regionName:"{template}.json!0x{reg_name_hash:08x}",regionDescription:"{template}.json!0x{reg_desc_hash:08x}",regionLoadingImage:"{template}_LoadingBackDrop.png",labels:{{}},cities:{{{cities_js}}}}},"#,
        cities_js = city_cards_js.join(","),
    )
}

/// Recompute the card from the persisted 2048 m plots. Never copy JavaScript
/// from a supplied map. The caller supplies the group's native sea level.
pub fn road_card(pkg: &Package, template: &str, group: u32, sea: f32) -> Result<String, String> {
    const INVALID: &str = "mapEditor.runtimeUiInvalid";
    if !template.starts_with("OpenSCPMap")
        || !template.bytes().all(|c| c.is_ascii_alphanumeric())
        || !sea.is_finite()
    {
        return Err(INVALID.into());
    }
    let (uids, _, envs) = sc_properties::region_3d::plot_table(pkg, group).ok_or(INVALID)?;
    let bindings = region_bootstrap::catalog(pkg)?;
    let [binding] = bindings.as_slice() else {
        return Err(INVALID.into());
    };
    if binding.region != group
        || !(1..=MAX_RETAIL_CITIES).contains(&uids.len())
        || uids.len() != envs.len()
        || binding.sites.len() != uids.len() + 1
    {
        return Err(INVALID.into());
    }
    let mut rows = Vec::new();
    for (index, (uid, env)) in uids.iter().zip(envs).enumerate() {
        let key = &binding
            .sites
            .iter()
            .find(|(s, _)| s == uid)
            .ok_or(INVALID)?
            .1;
        let state = read_state(&unpack_gz(&read(
            pkg,
            id(key.type_id, key.group, key.instance),
        )?)?)?;
        if state.environment != env
            || state.maps.iter().any(|m| m.size != CITY_ECO_SIDE)
            || state.curves.iter().any(|c| {
                is_rail_entry(c.entry_id) || matches!(c.entry_id, SHIPPING_MAIN | SHIPPING_SHORE)
            })
        {
            return Err(INVALID.into());
        }
        let mut scores = [0; 5];
        for (slot, &(_, map_id, lo, hi)) in scores.iter_mut().zip(&RATING_FIELDS) {
            if let Some(m) = state.maps.iter().find(|m| m.id == map_id) {
                *slot = rating_score(&m.values, lo, hi);
            }
        }
        let tile = pkg
            .entries()
            .iter()
            .find(|e| e.id.type_id == F0 && e.id.group == env)
            .ok_or(INVALID)?;
        let bytes = read(pkg, tile.id)?;
        if bytes.len() != 20 + CITY_F0_SIDE * CITY_F0_SIDE * 2 {
            return Err(INVALID.into());
        }
        let heights: Vec<_> = bytes[20..]
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        let buildable = buildable_percentage(&heights, ((sea + 1024.) * 32.).round() as i32);
        let uid = uid.parse::<u32>().map_err(|_| INVALID)?;
        rows.push(city_card(
            template,
            uid,
            city_keys(index, uid),
            scores,
            buildable,
            false,
            false,
        ));
    }
    Ok(region_card(template, &rows))
}

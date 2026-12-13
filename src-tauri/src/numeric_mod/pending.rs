//! Presentation-only capabilities. These descriptors never authorize a write.
use super::*;
#[derive(Serialize)]
pub(super) struct Upcoming {
    id: String,
    group: &'static str,
    original: Option<f64>,
}
pub(super) fn kind(chain: &[(ResourceId, PropertyFile)]) -> Option<String> {
    // Presentation classification from the previously surveyed stock plants;
    // these IDs do not grant edit permission or identify an output owner.
    if chain.first().is_some_and(|(id, _)| {
        id.group & 0xffff == 0xC000
            && [
                0xB5923139, 0x94C243EB, 0x6E296726, 0x9122C84D, 0xDA87B792, 0x03BEC006, 0x34E340A2,
            ]
            .contains(&id.instance)
    }) {
        return Some("powerPlant".into());
    }
    if chain.iter().any(|(_, f)| {
        f.get(0x0D5A1674).and_then(|p| p.scalar()).is_some_and(
            |v| matches!(v,PropValue::String8(s) if s.to_ascii_lowercase().contains("residential")),
        )
    }) {
        return Some("residence".into());
    }
    if chain
        .iter()
        .any(|(_, f)| f.get(0x0E33502E).is_some() && f.get(0x0E335022).is_some())
    {
        return Some("residence".into());
    }
    if chain
        .first()
        .is_some_and(|(id, _)| id.instance == 0x071D31E5)
    {
        return Some("omega".into());
    }
    // This capacity column is also used by parks. Classify from the effective
    // education category instead of assigning an educational meaning to a hash.
    if chain
        .iter()
        .find_map(|(_, f)| f.get(0x0AFE27B1))
        .is_some_and(|p| {
            p.keys().any(|k| {
                k.instance == 0x95A9D6FD && k.group == 0 && (k.type_id == 0 || k.type_id == TYPE)
            })
        })
    {
        return Some("education".into());
    }
    if chain.iter().any(|(_, f)| {
        f.get(0x0AFB9881).is_some() || f.get(0x0D2FEBC0).is_some() || f.get(0x0C0F20DC).is_some()
    }) {
        return Some("production".into());
    }
    None
}
pub(super) fn describe(
    root: &Path,
    asset: &Asset,
    known: &[Field],
) -> Result<Vec<Upcoming>, String> {
    if asset.core.is_none() && asset.source.is_some() {
        return Ok(vec![]);
    }
    let chain = if let (Some(package), Some(core)) = (snapshot(root, asset)?, &asset.core) {
        source::chain(source::tgi(core)?, |id| {
            let e = package
                .entries()
                .iter()
                .find(|e| e.id == id)
                .ok_or("numericStudio.errors.inheritance")?;
            package.read(e).map_err(error)
        })?
    } else {
        vec![]
    };
    // Recompute resolved snapshots so previously cached false education hints
    // disappear when old projects are reopened, without a manual refresh.
    let hint = kind(&chain).or_else(|| asset.kind_hint.clone().filter(|hint| hint != "education"));
    let unknown = asset.core.is_none() && hint.is_none();
    let mut specs: Vec<(&str, &'static str, Option<u32>)> = vec![
        ("constructionCost", "costs", Some(0x0A8A41DA)),
        ("maintenanceCost", "costs", Some(0x09AE19D7)),
        ("minimumWorkers", "labor", Some(0x0A7917C8)),
        ("jobsW1", "labor", Some(0x0A7917C5)),
        ("jobsW2", "labor", Some(0x0A7917C6)),
        ("jobsW3", "labor", Some(0x0A7917C7)),
        ("workersW1", "labor", Some(0x0E3F65A9)),
        ("workersW2", "labor", Some(0x0E3F65B3)),
        ("workersW3", "labor", Some(0x0E3F65B4)),
        ("powerAmount", "power", Some(0x0B88904E)),
        ("powerInterval", "power", Some(0x0AFB9882)),
        ("powerCapacity", "power", Some(0x0C09DAA0)),
        ("waterAmount", "water", Some(0x0C09DA65)),
        ("waterInterval", "water", Some(0x0C09DA6A)),
        ("waterCapacity", "water", Some(0x0C09DA5A)),
        ("sewageAmount", "sewage", None),
        ("sewageInterval", "sewage", None),
        ("individualBuildLimit", "limits", None),
        ("sharedBuildLimit", "limits", None),
        ("garbageAmount", "garbage", Some(0x0C216562)),
        ("garbageInterval", "garbage", None),
    ];
    let shift_names = [
        "shift0", "shift1", "shift2", "shift3", "shift4", "shift5", "shift6", "shift7",
    ];
    for (i, id) in shift_names.iter().enumerate() {
        specs.push((id, "labor", Some(0x0D00853A + i as u32)));
    }
    if unknown || hint.as_deref() == Some("residence") {
        specs.extend([
            ("population", "residence", Some(0x0A7917CB)),
            ("residentWorkers", "residence", Some(0x0E33502E)),
            ("residentShoppers", "residence", Some(0x0E335022)),
            ("residentChildren", "residence", Some(0x0A7917CC)),
        ]);
    }
    if unknown || hint.as_deref() == Some("education") {
        specs.extend([
            ("studentCapacity", "education", Some(0x0AD7FAC9)),
            ("schoolBusPassengers", "transport", None),
            ("schoolBusCount", "transport", None),
        ]);
    }
    if unknown || matches!(hint.as_deref(), Some("production" | "omega" | "powerPlant")) {
        specs.extend([
            (
                if hint.as_deref() == Some("powerPlant") {
                    "electricityOutput"
                } else {
                    "productionAmount"
                },
                "production",
                None,
            ),
            ("productionInterval", "production", None),
            ("fuelAmount", "production", None),
            ("rawStorage", "production", None),
            ("productStorage", "production", None),
            ("airPollution", "pollution", Some(0x0C131CC4)),
            ("groundPollution", "pollution", Some(0x0C131CFC)),
        ]);
    }
    if unknown || hint.as_deref() == Some("omega") {
        specs.extend([
            ("omegaOre", "omega", None),
            ("omegaOil", "omega", None),
            ("omegaProcessors", "omega", None),
            ("omegaOutput", "omega", None),
        ]);
    }
    Ok(specs
        .into_iter()
        .filter(|(id, _, _)| !known.iter().any(|f| f.id == *id))
        .map(|(id, group, hash)| Upcoming {
            id: id.into(),
            group,
            original: hash.and_then(|h| inherited_number(&chain, h).map(|(_, v)| v)),
        })
        .collect())
}

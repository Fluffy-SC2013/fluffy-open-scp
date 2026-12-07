//! RCI reverse lookup. Require a full state-table membership proof and a unique
//! zoned simulation owner. Variant lots must agree on template, state identities
//! and footprint; instance equality alone never grants an identity.
use super::*;
use sc_properties::{Key, Kind};
use std::collections::BTreeSet;
const STATES: u32 = 0x0CA5CF4A;
const STATE_IDS: u32 = 0x0CA5CF4B;
fn normalize(k: &Key) -> ResourceId {
    ResourceId {
        type_id: if k.type_id == 0 { TYPE } else { k.type_id },
        group: k.group,
        instance: k.instance,
    }
}
fn property(chain: &[(ResourceId, PropertyFile)], hash: u32) -> Option<&sc_properties::Property> {
    chain.iter().find_map(|(_, f)| f.get(hash))
}
fn reference(chain: &[(ResourceId, PropertyFile)], hash: u32) -> Option<ResourceId> {
    let p = property(chain, hash)?;
    match &p.kind {
        Kind::Scalar(PropValue::Key(k)) => Some(normalize(k)),
        Kind::Array(v) if v.len() == 1 => match &v[0] {
            PropValue::Key(k) => Some(normalize(k)),
            _ => None,
        },
        _ => None,
    }
}
fn state_table(chain: &[(ResourceId, PropertyFile)]) -> Option<(Vec<ResourceId>, Vec<ResourceId>)> {
    let rows = property(chain, STATES)?.array()?;
    let names = property(chain, STATE_IDS)?.array()?;
    let keys = |rows: &[PropValue]| {
        rows.iter()
            .map(|v| match v {
                PropValue::Key(k) => Some(normalize(k)),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
    };
    let (rows, names) = (keys(rows)?, keys(names)?);
    if rows.is_empty()
        || rows.len() != names.len()
        || names.iter().any(|k| k.instance == 0)
        || names
            .iter()
            .map(|k| k.instance)
            .collect::<BTreeSet<_>>()
            .len()
            != names.len()
        || !rows.contains(&chain.first()?.0)
    {
        return None;
    }
    Some((rows, names))
}
fn same_family(a: &[(ResourceId, PropertyFile)], b: &[(ResourceId, PropertyFile)]) -> bool {
    let (Some((a_id, _)), Some((b_id, _))) = (a.first(), b.first()) else {
        return false;
    };
    if a_id == b_id {
        return state_table(a).is_some();
    }
    // The stock lot family byte is shared by rotated/style pools (40/41/42).
    if a_id.instance != b_id.instance || a_id.group & 0x00FF0000 != b_id.group & 0x00FF0000 {
        return false;
    }
    if reference(a, 0x00B2CCCB).is_none() || reference(a, 0x00B2CCCB) != reference(b, 0x00B2CCCB) {
        return false;
    }
    if state_table(a)
        .zip(state_table(b))
        .is_none_or(|(a, b)| a.1 != b.1)
    {
        return false;
    }
    [0x0BBBCDED, 0x0BBBCE2A].into_iter().all(|h| {
        let x = inherited_number(a, h).map(|(_, v)| v);
        let y = inherited_number(b, h).map(|(_, v)| v);
        x.is_some_and(|v| v > 0.0) && x == y
    })
}
pub(super) fn resolve(
    input: ResourceId,
    ids: &[ResourceId],
    simulation: &std::collections::HashSet<ResourceId>,
    read: impl Fn(ResourceId) -> Result<Vec<u8>, String>,
) -> Result<Option<(ResourceId, Vec<ResourceId>)>, String> {
    if input.group == 0x40E1C000 {
        return resolve_menu_graphics(input, ids, simulation, &read);
    }
    let mut lots = vec![];
    for id in ids
        .iter()
        .filter(|id| id.group & 0xF000 == 0xA000 && (0x40..=0x43).contains(&(id.group >> 24)))
    {
        let Ok(bytes) = read(*id) else { continue };
        let Ok(file) = PropertyFile::parse(&bytes) else {
            continue;
        };
        if !file
            .get(STATES)
            .is_some_and(|p| p.keys().any(|k| normalize(k) == input))
        {
            continue;
        }
        let chain = source::chain(*id, &read)?;
        if state_table(&chain).is_some_and(|(rows, _)| rows.contains(&input)) {
            lots.push(chain);
        }
    }
    if lots.is_empty() {
        return Ok(None);
    }
    let mut matches = BTreeMap::<(u32, u32), (ResourceId, Vec<ResourceId>)>::new();
    for id in ids
        .iter()
        .filter(|id| simulation.contains(id) && id.group & 0xffff == 0xC000)
    {
        let Ok(chain) = source::chain(*id, &read) else {
            continue;
        };
        if !reference(&chain, 0x092F9CB4).is_some_and(|k| k.instance != 0) {
            continue;
        }
        let Some(graphics) =
            reference(&chain, 0x08E17ED7).filter(|k| k.type_id == TYPE && k.group != 0)
        else {
            continue;
        };
        if !lots
            .iter()
            .any(|lot| lot[0].0.instance == graphics.instance)
        {
            continue;
        }
        let linked = source::chain(graphics, &read)?;
        for lot in &lots {
            if same_family(lot, &linked) {
                let mut proof = vec![input];
                proof.extend(lot.iter().chain(linked.iter()).map(|(id, _)| *id));
                matches
                    .entry((id.group, id.instance))
                    .or_insert((*id, proof));
            }
        }
    }
    if matches.len() > 1 {
        return Err("numericStudio.errors.ambiguous".into());
    }
    Ok(matches.into_values().next())
}

// Municipal appearance resources are not RCI state-table entries. Follow the
// exact forward graphics reference from a unique menu-anchored simulation Unit.
// No group rewriting or instance-only fallback is permitted.
fn resolve_menu_graphics(
    input: ResourceId,
    ids: &[ResourceId],
    simulation: &std::collections::HashSet<ResourceId>,
    read: impl Fn(ResourceId) -> Result<Vec<u8>, String>,
) -> Result<Option<(ResourceId, Vec<ResourceId>)>, String> {
    let mut anchors = BTreeMap::new();
    for menu in ids
        .iter()
        .filter(|id| matches!(id.group & 0xffff, 0x8A01 | 0xC900))
    {
        let Ok(bytes) = read(*menu) else { continue };
        let Ok(file) = PropertyFile::parse(&bytes) else {
            continue;
        };
        let Some(target) = reference(&[(*menu, file)], 0x0975695F).filter(|k| k.type_id == TYPE)
        else {
            continue;
        };
        let candidates = simulation
            .iter()
            .filter(|id| {
                id.type_id == TYPE
                    && id.group & 0xffff == 0xC000
                    && id.instance == target.instance
                    && (target.group == 0 || id.group == target.group)
            })
            .copied()
            .collect::<Vec<_>>();
        if candidates.len() == 1 {
            let unit = candidates[0];
            anchors
                .entry((unit.group, unit.instance))
                .or_insert((unit, *menu));
        }
    }
    let mut found = vec![];
    for (unit, menu) in anchors.into_values() {
        // An unrelated tool may have an unavailable prototype. It must not
        // prevent resolving a complete, independently proven building chain.
        let Ok(chain) = source::chain(unit, &read) else {
            continue;
        };
        if reference(&chain, 0x08E17ED7) == Some(input) {
            found.push((unit, vec![input, menu]));
        }
    }
    if found.len() > 1 {
        return Err("numericStudio.errors.ambiguous".into());
    }
    Ok(found.pop())
}

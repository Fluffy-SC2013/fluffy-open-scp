//! Existing water/power consumer profiles only. Buffer capacities and mirrors
//! remain source values; this never applies the new-building 3x derivation.
use super::*;
struct Consumer {
    id: u32,
    group: &'static str,
    amount: (u32, &'static str),
    capacity: u32,
    interval: (u32, &'static str),
}
const CONSUMERS: [Consumer; 2] = [
    Consumer {
        id: 0x48939D96,
        group: "power",
        amount: (0x0B88904E, "powerAmount"),
        capacity: 0x0C09DAA0,
        interval: (0x0AFB9882, "powerInterval"),
    },
    Consumer {
        id: 0x825B4CA4,
        group: "water",
        amount: (0x0C09DA65, "waterAmount"),
        capacity: 0x0C09DA5A,
        interval: (0x0C09DA6A, "waterInterval"),
    },
];
fn property(chain: &[(ResourceId, PropertyFile)], hash: u32) -> Option<&sc_properties::Property> {
    chain.iter().find_map(|(_, file)| file.get(hash))
}
fn active(chain: &[(ResourceId, PropertyFile)], id: u32) -> bool {
    let base = chain.first().is_some_and(|(id, _)| id.group == 0x40E0C000);
    let matches = |p: &sc_properties::Property| {
        p.keys().any(|k| {
            k.instance == id
                && (k.type_id == 0 || k.type_id == TYPE)
                && (k.group == 0x40E0C700 || (k.group == 0 && base))
        })
    };
    !property(chain, 0x0A0209B2).is_some_and(matches)
        && (0x0A0209A2..=0x0A0209A5).any(|h| property(chain, h).is_some_and(matches))
}
pub(super) fn profiles(chain: &[(ResourceId, PropertyFile)]) -> Vec<ResourceId> {
    CONSUMERS
        .iter()
        .filter(|c| active(chain, c.id))
        .map(|c| ResourceId {
            type_id: TYPE,
            group: 0x40E0C700,
            instance: c.id,
        })
        .collect()
}
pub(super) fn fields(
    chain: &[(ResourceId, PropertyFile)],
    package: &Package,
) -> Result<Vec<Field>, String> {
    let mut result = vec![];
    for c in &CONSUMERS {
        if !active(chain, c.id) {
            continue;
        }
        let id = ResourceId {
            type_id: TYPE,
            group: 0x40E0C700,
            instance: c.id,
        };
        // Older snapshots have no consumer proof and stay compatible as read-only.
        if !package.entries().iter().any(|e| e.id == id) {
            continue;
        }
        let proof = source::chain(id, |id| {
            let e = package
                .entries()
                .iter()
                .find(|e| e.id == id)
                .ok_or("numericStudio.errors.inheritance")?;
            package.read(e).map_err(error)
        })?;
        let keys = property(&proof, 0x0A6FE749).and_then(|p| p.array());
        let hashes = property(&proof, 0x0A6FE74A).and_then(|p| p.array());
        let (Some(keys), Some(hashes)) = (keys, hashes) else {
            continue;
        };
        if keys.len() != hashes.len() {
            return Err("numericStudio.errors.inheritance".into());
        }
        let bound = |hash| {
            keys.iter().zip(hashes).any(|(k, v)| {
                matches!(k,PropValue::Key(k) if k.instance!=0)
                    && match v {
                        PropValue::UInt32(v) => *v == hash,
                        PropValue::Int32(v) => *v as u32 == hash,
                        _ => false,
                    }
            })
        };
        if !bound(c.amount.0) || !bound(c.capacity) {
            continue;
        }
        let Some((_, capacity)) = inherited_number(chain, c.capacity).filter(|(_, v)| *v >= 1.0)
        else {
            continue;
        };
        for ((hash, name), maximum) in [
            (c.amount, capacity.min(16_777_216.0)),
            (c.interval, 16_777_216.0),
        ] {
            if let Some((owner, original)) =
                inherited_number(chain, hash).filter(|(_, v)| *v >= 0.0)
            {
                result.push(Field {
                    id: name.into(),
                    group: c.group,
                    hash,
                    original,
                    owner: owner.to_string(),
                    minimum: 1.0,
                    maximum,
                    step: 1.0,
                });
            }
        }
    }
    Ok(result)
}
pub(super) fn validate_edits(asset: &Asset, fields: &[Field]) -> Result<(), String> {
    for c in &CONSUMERS {
        if let Some(field) = fields.iter().find(|f| f.id == c.amount.1) {
            if asset
                .edits
                .get(&field.id)
                .is_some_and(|v| *v != field.original && *v > field.maximum)
            {
                return Err("numericStudio.errors.value".into());
            }
        }
    }
    Ok(())
}

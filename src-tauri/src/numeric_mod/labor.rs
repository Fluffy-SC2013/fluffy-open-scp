//! Adapter for the existing 30645625 labor contract. Never creates, replaces or
//! enables a bundle. A matching active profile and captured bindings are required.
use super::*;
const PROFILE: u32 = 0x30645625;
pub(super) fn profile_id() -> ResourceId {
    ResourceId {
        type_id: TYPE,
        group: 0x40E0C700,
        instance: PROFILE,
    }
}
fn effective(chain: &[(ResourceId, PropertyFile)], hash: u32) -> Option<&sc_properties::Property> {
    chain.iter().find_map(|(_, f)| f.get(hash))
}
pub(super) fn active(chain: &[(ResourceId, PropertyFile)]) -> bool {
    !profiles(chain).is_empty()
}
fn active_profile(chain: &[(ResourceId, PropertyFile)], profile: u32) -> bool {
    let matches = |p: &sc_properties::Property| {
        p.keys().any(|k| {
            k.instance == profile
                && (k.type_id == 0 || k.type_id == TYPE)
                && (k.group == 0 || k.group == 0x40E0C700)
        })
    };
    !(effective(chain, 0x0A0209B2).is_some_and(matches))
        && (0x0A0209A2..=0x0A0209A5).any(|hash| effective(chain, hash).is_some_and(matches))
}
pub(super) fn fields(
    chain: &[(ResourceId, PropertyFile)],
    package: &Package,
) -> Result<Vec<Field>, String> {
    let mut fields: Vec<Field> = vec![];
    for profile in profiles(chain) {
        for field in fields_for(chain, package, profile)? {
            if fields.iter().any(|f| f.id == field.id) {
                return Err("numericStudio.errors.ambiguous".into());
            }
            fields.push(field);
        }
    }
    Ok(fields)
}
pub(super) fn profiles(chain: &[(ResourceId, PropertyFile)]) -> Vec<ResourceId> {
    let zoned = effective(chain, 0x092F9CB4).is_some_and(|p| p.keys().any(|k| k.instance != 0));
    [PROFILE, 0xBC7613A3, 0xD07C5A04]
        .into_iter()
        .filter(|id| (*id == PROFILE || zoned) && active_profile(chain, *id))
        .map(|instance| ResourceId {
            type_id: TYPE,
            group: 0x40E0C700,
            instance,
        })
        .collect()
}
fn fields_for(
    chain: &[(ResourceId, PropertyFile)],
    package: &Package,
    profile: ResourceId,
) -> Result<Vec<Field>, String> {
    if !active_profile(chain, profile.instance) {
        return Ok(vec![]);
    }
    // Existing cost-only snapshots did not capture this extra proof resource.
    // Keep those projects readable without fetching or mutating their source.
    if !package.entries().iter().any(|entry| entry.id == profile) {
        return Ok(vec![]);
    }
    let bundle = source::chain(profile, |id| {
        let e = package
            .entries()
            .iter()
            .find(|e| e.id == id)
            .ok_or("numericStudio.errors.inheritance")?;
        package.read(e).map_err(error)
    })?;
    let keys = effective(&bundle, 0x0A6FE749)
        .and_then(|p| p.array())
        .ok_or("numericStudio.errors.inheritance")?;
    let hashes = effective(&bundle, 0x0A6FE74A)
        .and_then(|p| p.array())
        .ok_or("numericStudio.errors.inheritance")?;
    if keys.len() != hashes.len() {
        return Err("numericStudio.errors.inheritance".into());
    }
    let bound = |resource: u32, hash: u32| {
        keys.iter().zip(hashes).any(|(key, field)| {
            matches!(key,PropValue::Key(k) if k.instance==resource)
                && match field {
                    PropValue::UInt32(v) => *v == hash,
                    PropValue::Int32(v) => *v as u32 == hash,
                    _ => false,
                }
        })
    };
    // This profile's threshold and MoneyToken capacity read the same source
    // parameter. Changing the Unit parameter keeps those original bindings.
    // BC7613A3 is the stock commercial jobs consumer; its MoneyToken uses
    // customer totals instead of the labor threshold. Industrial/municipal
    // profiles retain the original dual threshold binding requirement.
    if !bound(0x5378D6F9, 0x0A7917C8)
        || (profile.instance != 0xBC7613A3 && !bound(0x54B5A6C6, 0x0A7917C8))
    {
        return Ok(vec![]);
    }
    let value = |hash| inherited_number(chain, hash);
    let mut result = vec![];
    if let Some((owner, original)) = value(0x0A7917C8) {
        let jobs: Option<Vec<_>> = [0x0A7917C5, 0x0A7917C6, 0x0A7917C7]
            .into_iter()
            .map(|h| value(h).map(|(_, v)| v))
            .collect();
        if let Some(jobs) = jobs.filter(|jobs| {
            jobs.iter()
                .all(|v| v.is_finite() && *v >= 0.0 && v.fract() == 0.0)
        }) {
            let total: f64 = jobs.iter().sum();
            if total >= 1.0 && original >= 0.0 && original.fract() == 0.0 {
                result.push(Field {
                    id: "minimumWorkers".into(),
                    group: "labor",
                    hash: 0x0A7917C8,
                    original,
                    owner: owner.to_string(),
                    minimum: 1.0,
                    maximum: total.min(100_000.0),
                    step: 1.0,
                });
            }
        }
    }
    let schedule: Option<Vec<_>> = (0..8)
        .map(|index| {
            let hash = 0x0D00853A + index;
            let (owner, file) = chain.iter().find(|(_, f)| f.get(hash).is_some())?;
            let PropValue::Int32(original) = file.get(hash)?.scalar()? else {
                return None;
            };
            (*original >= 0).then(|| Field {
                id: format!("shift{index}"),
                group: "labor",
                hash,
                original: f64::from(*original),
                owner: owner.to_string(),
                minimum: 0.0,
                maximum: 100_000.0,
                step: 1.0,
            })
        })
        .collect();
    if let Some(schedule) = schedule {
        result.extend(schedule)
    }
    // Retail jobs are initialized from 74B/74C, not capacities 749/74A.
    // Require the three exact Jobs resource identities and source multipliers.
    let initial_keys = effective(&bundle, 0x0A6FE74B).and_then(|p| p.array());
    let initial_hashes = effective(&bundle, 0x0A6FE74C).and_then(|p| p.array());
    let initial_scales = effective(&bundle, 0x0A6FE74E).and_then(|p| p.array());
    let jobs = [
        (0x0A7917C5, "jobsW1", 0xD3A424B9),
        (0x0A7917C6, "jobsW2", 0xD3A424BA),
        (0x0A7917C7, "jobsW3", 0xD3A424BB),
    ];
    let job_fields: Option<Vec<_>> = jobs
        .into_iter()
        .map(|(hash, id, resource)| {
            let has_binding = match (initial_keys, initial_hashes, initial_scales) {
                (Some(k), Some(h), Some(s)) if k.len() == h.len() && h.len() == s.len() => {
                    let matches: Vec<_> = k.iter().zip(h).zip(s).filter(|((k, _), _)| matches!(k,PropValue::Key(k) if k.instance==resource && k.group==0 && (k.type_id==0 || k.type_id==TYPE))).collect();
                    matches.len()==1 && matches!(matches[0].0.1, PropValue::UInt32(v) if *v==hash)
                        && matches!(matches[0].1, PropValue::Float(v) if *v==1.0)
                },
                _ => false,
            };
            let (owner, original) = value(hash)?;
            (has_binding && original >= 0.0 && original.fract() == 0.0).then(|| Field {
                id: id.into(),
                group: "labor",
                hash,
                original,
                owner: owner.to_string(),
                minimum: 0.0,
                maximum: 100_000.0,
                step: 1.0,
            })
        })
        .collect();
    if let Some(jobs) = job_fields {
        if let Some(minimum) = result.iter_mut().find(|f| f.id == "minimumWorkers") {
            minimum.maximum = 100_000.0;
        }
        result.extend(jobs);
    }
    Ok(result)
}

pub(super) fn validate_edits(asset: &Asset, fields: &[Field]) -> Result<(), String> {
    let names = ["jobsW1", "jobsW2", "jobsW3"];
    let jobs: Option<Vec<_>> = names
        .iter()
        .map(|id| fields.iter().find(|f| &f.id == id))
        .collect();
    if let Some(jobs) = jobs {
        if !fields.iter().any(|f| {
            (names.contains(&f.id.as_str()) || f.id == "minimumWorkers")
                && asset.edits.get(&f.id).is_some_and(|v| *v != f.original)
        }) {
            return Ok(());
        }
        let total: f64 = jobs
            .iter()
            .map(|f| asset.edits.get(&f.id).copied().unwrap_or(f.original))
            .sum();
        let minimum = fields
            .iter()
            .find(|f| f.id == "minimumWorkers")
            .map(|f| asset.edits.get(&f.id).copied().unwrap_or(f.original))
            .unwrap_or(0.0);
        if total > 100_000.0 || minimum > total {
            return Err("numericStudio.errors.jobs".into());
        }
    }
    Ok(())
}
pub(super) fn derived_total(
    asset: &Asset,
    fields: &[Field],
    package: &Package,
) -> Result<Option<(Field, f64)>, String> {
    if !fields.iter().any(|f| {
        ["jobsW1", "jobsW2", "jobsW3"].contains(&f.id.as_str())
            && asset.edits.get(&f.id).is_some_and(|v| *v != f.original)
    }) {
        return Ok(None);
    }
    let total: f64 = fields
        .iter()
        .filter(|f| ["jobsW1", "jobsW2", "jobsW3"].contains(&f.id.as_str()))
        .map(|f| asset.edits.get(&f.id).copied().unwrap_or(f.original))
        .sum();
    let core = source::tgi(
        asset
            .core
            .as_deref()
            .ok_or("numericStudio.errors.unresolved")?,
    )?;
    let chain = source::chain(core, |id| {
        let e = package
            .entries()
            .iter()
            .find(|e| e.id == id)
            .ok_or("numericStudio.errors.inheritance")?;
        package.read(e).map_err(error)
    })?;
    let Some((owner, file)) = chain
        .iter()
        .find(|(_, file)| file.get(0x0A7917C3).is_some())
    else {
        return Ok(None);
    };
    let original = numeric(file, 0x0A7917C3).ok_or("numericStudio.errors.fieldType")?;
    Ok(Some({
        (
            Field {
                id: "__jobsTotal".into(),
                group: "labor",
                hash: 0x0A7917C3,
                original,
                owner: owner.to_string(),
                minimum: 0.0,
                maximum: 100_000.0,
                step: 1.0,
            },
            total,
        )
    }))
}

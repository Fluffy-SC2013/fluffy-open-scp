//! Unit registration and non-simulation entry selection, before state or LOD.
//! See SimCity-dev-ida.c, FindNonSimProps and GB::FindUnitNonSimProps.
use super::{Missing, PROP, Packages, PropertyFile, ResourceId, Value, scripts, unique_graphics};

fn prop(group: u32, instance: u32) -> ResourceId {
    ResourceId {
        type_id: PROP,
        group,
        instance,
    }
}

fn local_key(file: &PropertyFile, hash: u32) -> Option<ResourceId> {
    let Value::Key(key) = file.get(hash)?.scalar()? else {
        return None;
    };
    (matches!(key.type_id, 0 | PROP) && key.instance != 0).then(|| prop(key.group, key.instance))
}

fn group_column(file: &PropertyFile, column: u32) -> &[Value] {
    file.get(column).and_then(|p| p.array()).unwrap_or_default()
}

fn paired_groups(
    sim: &PropertyFile,
    graphics: Option<&PropertyFile>,
    column: u32,
) -> Vec<(u32, u32)> {
    let targets = graphics
        .map(|f| group_column(f, column))
        .unwrap_or_default();
    // Preserve the index even for a hole in either column. Extra simulation
    // groups can still contain local links, or supply their own model.
    group_column(sim, column)
        .iter()
        .enumerate()
        .filter_map(|(i, value)| {
            let Value::Key(k) = value else { return None };
            let group = match targets.get(i) {
                Some(Value::Key(key)) => key.group,
                _ => 0,
            };
            (k.group != 0).then_some((k.group, group))
        })
        .collect()
}

fn entry(
    unit: ResourceId,
    file: &PropertyFile,
    paired: u32,
    group: u32,
    exists: impl Fn(ResourceId) -> bool,
) -> ResourceId {
    // 08E17ED7 is LOCAL. Do not inherit a parent's link or try the
    // same-IID graphics group when an explicit link fails.
    let target =
        local_key(file, 0x08e17ed7).or_else(|| (paired != 0).then(|| prop(paired, unit.instance)));
    let base = target.filter(|&id| exists(id)).unwrap_or(unit);
    let alternate = prop(group, base.instance);
    if group != 0 && exists(alternate) {
        alternate
    } else {
        base
    }
}

pub(super) struct UnitGroups(Vec<(u32, u32)>);

impl UnitGroups {
    pub(super) fn read(host: &Packages<'_>, column: u32) -> Self {
        let mut pairs = Vec::new();
        for &id in host.index.keys() {
            if id.type_id != PROP
                || !(id.group == scripts::ADDON
                    || (id.group == scripts::CITY && id.instance == scripts::CITY_SCRIPT))
            {
                continue;
            }
            let Ok(sim) = host.prop(id) else { continue };
            let graphics = local_key(&sim, 0x0c947abc).and_then(|key| host.prop(key).ok());
            pairs.extend(paired_groups(&sim, graphics.as_ref(), column));
        }
        pairs.sort_unstable();
        pairs.dedup();
        Self(pairs)
    }

    #[cfg(feature = "native-render")]
    pub(super) fn simulation(
        &self,
        host: &Packages<'_>,
        instance: u32,
    ) -> Result<Option<ResourceId>, Missing> {
        unique_graphics(
            instance,
            self.0
                .iter()
                .map(|&(group, _)| prop(group, instance))
                .filter(|id| host.index.contains_key(id)),
        )
    }

    pub(super) fn lookup(
        &self,
        host: &Packages<'_>,
        instance: u32,
        group: u32,
    ) -> Result<Option<ResourceId>, Missing> {
        let exists = |id| host.index.contains_key(&id);
        let mut links = Vec::new();
        for &(source, paired) in &self.0 {
            let unit = prop(source, instance);
            if exists(unit) {
                links.push(entry(unit, &host.prop(unit)?, paired, group, exists));
            }
        }
        unique_graphics(instance, links.into_iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::properties::{Key, Kind, PropType, Property};

    fn key(group: u32, instance: u32) -> Value {
        Value::Key(Key {
            group,
            instance,
            type_id: PROP,
        })
    }

    fn file(hash: u32, kind: Kind) -> PropertyFile {
        PropertyFile {
            claimed_count: 1,
            values: vec![Property {
                hash,
                kind,
                prop_type: PropType::Key,
                encoding: Default::default(),
            }],
        }
    }

    #[test]
    fn group_pairs_keep_holes_and_unpaired_simulation_groups() {
        let column = |groups: &[u32]| {
            file(
                0x07e0ac00,
                Kind::Array(groups.iter().map(|&g| key(g, u32::MAX)).collect()),
            )
        };
        let sim = column(&[1, 0, 3, 4, 5]);
        let graphics = column(&[11, 12, 0, 14]);
        assert_eq!(
            paired_groups(&sim, Some(&graphics), 0x07e0ac00),
            [(1, 11), (3, 0), (4, 14), (5, 0)]
        );
        assert_eq!(
            paired_groups(&sim, None, 0x07e0ac00),
            [(1, 0), (3, 0), (4, 0), (5, 0)]
        );
    }

    #[test]
    #[cfg(feature = "native-render")]
    fn resource_bins_read_script_record_even_if_the_display_name_is_separate() {
        let mut host = Packages {
            list: &[],
            index: Default::default(),
        };
        let groups = UnitGroups(vec![(1, 2), (3, 4)]);
        host.index.insert(prop(2, 7), 0);
        assert_eq!(groups.simulation(&host, 7), Ok(None));
        host.index.insert(prop(1, 7), 1);
        assert_eq!(groups.simulation(&host, 7), Ok(Some(prop(1, 7))));
        host.index.insert(prop(3, 7), 2);
        assert_eq!(groups.simulation(&host, 7), Err(Missing::AmbiguousLot(7)));
    }

    #[test]
    fn explicit_alias_precedes_same_iid_and_override_uses_resolved_iid() {
        let unit = prop(1, 8);
        let link = file(0x08e17ed7, Kind::Scalar(key(3, 9)));
        let exists = |id| [prop(2, 8), prop(3, 9), prop(4, 8), prop(4, 9)].contains(&id);
        assert_eq!(entry(unit, &link, 2, 0, exists), prop(3, 9));
        assert_eq!(entry(unit, &link, 2, 4, exists), prop(4, 9));
        assert_eq!(entry(unit, &link, 2, 5, exists), prop(3, 9));
        assert_eq!(entry(unit, &link, 2, 0, |id| id == prop(2, 8)), unit);
        assert_eq!(
            entry(unit, &PropertyFile::default(), 2, 0, exists),
            prop(2, 8)
        );
    }
}

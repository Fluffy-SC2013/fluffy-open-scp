//! Snapshot form of cUnitBinDraw::FillFromProps (7908E0) and Update (78DF40).
use super::{
    lots::Sources,
    saved_units::{number, value},
};
use crate::{
    ResourceId,
    properties::{PropertyFile, Value},
};
use std::collections::HashMap;

fn column(f: &PropertyFile, h: u32) -> &[Value] {
    f.get(h)
        .and_then(|p| p.array().or_else(|| p.scalar().map(std::slice::from_ref)))
        .unwrap_or_default()
}
fn keys(f: &PropertyFile, h: u32) -> impl Iterator<Item = u32> + '_ {
    column(f, h).iter().filter_map(|v| match v {
        Value::Key(k) => Some(k.instance),
        _ => None,
    })
}
fn int(v: &Value) -> Option<u32> {
    match v {
        Value::UInt32(i) => Some(*i),
        Value::Int32(i) => u32::try_from(*i).ok(),
        _ => None,
    }
}
fn capacity(f: &PropertyFile, unit: &PropertyFile, id: u32) -> Option<u32> {
    let row = |h| {
        column(f, h)
            .iter()
            .position(|v| matches!(v,Value::Key(k) if k.instance==id))
    };
    if let Some(i) = row(0xa6fe749)
        && let Some(hash) = column(f, 0xa6fe74a).get(i).and_then(int)
        && let Some(n) = number(unit, hash)
    {
        let mult = match column(f, 0xa6fe74d).get(i) {
            Some(Value::Float(m)) => *m,
            _ => 1.,
        };
        return Some((n * mult) as u32);
    }
    row(0x7e0ad23)
        .and_then(|i| column(f, 0x7e0ad24).get(i))
        .and_then(int)
}
fn capacities(src: Sources, root: ResourceId, ids: &[u32]) -> HashMap<u32, u32> {
    let mut out = HashMap::new();
    let group = root.group.saturating_sub(0x10000);
    let Some(unit) = [group, 0x40e0c000].into_iter().find_map(|group| {
        src.document(ResourceId { group, ..root })
            .filter(|d| !d.properties.values.is_empty())
    }) else {
        return out;
    };
    let f = &unit.properties;
    let excluded: Vec<_> = keys(f, 0xa0209b2).collect();
    for bundle in (0xa0209a2..=0xa0209a5).flat_map(|h| keys(f, h)) {
        if excluded.contains(&bundle) {
            continue;
        }
        let Some(d) = [group | 0x700, 0x40e0c700].into_iter().find_map(|group| {
            src.document(ResourceId {
                group,
                instance: bundle,
                ..root
            })
            .filter(|d| !d.properties.values.is_empty())
        }) else {
            continue;
        };
        for &id in ids {
            if let Some(n) = capacity(&d.properties, f, id) {
                out.insert(id, n);
            }
        }
    }
    for &id in ids {
        if let Some(n) = capacity(f, f, id) {
            out.insert(id, n);
        }
    }
    out
}

// EASTL forward shuffle, EA::StdC::RandomLinearCongruential::RandomUint32Uniform.
// The output uses bits 16..47 of the wide product before truncating the seed.
fn shuffle(slots: &mut [usize], mut seed: u32) {
    if seed == 0 {
        seed = 0xaaaaaaaa
    }
    for i in 1..slots.len() {
        let v = 1103515245u64 * seed as u64 + 12345;
        seed = v as u32;
        let j = (((v >> 16) as u32 as u64 * (i + 1) as u64) >> 32) as usize;
        slots.swap(i, j);
    }
}

pub(super) struct Plan {
    ids: Vec<u32>,
    slots: Vec<usize>,
    random: bool,
    capacities: Option<HashMap<u32, u32>>,
}
impl Plan {
    pub fn read(src: Sources, root: ResourceId, f: &PropertyFile, bin: usize) -> Option<Self> {
        let k = bin as u32;
        let ids: Vec<_> = keys(f, 0xc12ef20 + k).collect();
        if ids.is_empty() {
            return None;
        }
        let flag = |h| matches!(value(f, h), Some(Value::Bool(true)));
        Some(Self {
            capacities: flag(0xc12ef60 + k).then(|| capacities(src, root, &ids)),
            ids,
            slots: column(f, 0xc12ef40 + k)
                .iter()
                .map(|v| int(v).unwrap_or(u32::MAX) as usize)
                .collect(),
            // The randomize flag is shared by all sets, unlike percent fill.
            random: flag(0xc12ef50),
        })
    }
    pub fn select(&self, bins: &HashMap<u32, i32>, seed: u32, n: usize) -> Vec<Option<u32>> {
        let mut slots: Vec<_> = (0..n)
            .map(|i| self.slots.get(i).copied().unwrap_or(i))
            .collect();
        if self.random {
            shuffle(&mut slots, seed)
        }
        // One logical resource slot can drive several transforms. Never
        // allocate by the untrusted maximum slot or an INT_MAX capacity.
        let mut end = 0usize;
        let mut ranges = Vec::new();
        for &id in &self.ids {
            let Some(&amount) = bins.get(&id).filter(|&&a| a > 0) else {
                continue;
            };
            let count = if let Some(caps) = &self.capacities {
                let Some(&cap) = caps.get(&id).filter(|&&c| c > 0) else {
                    continue;
                };
                ((amount as f64 / cap as f64 * n as f64) as f32).ceil() as usize
            } else {
                amount as usize
            };
            end = end.saturating_add(count);
            ranges.push((end, id));
        }
        slots
            .into_iter()
            .map(|slot| {
                ranges
                    .iter()
                    .find(|&&(limit, _)| slot < limit)
                    .map(|&(_, id)| id)
            })
            .collect()
    }
}
#[test]
fn percent_rounds_up_and_resources_share_slots() {
    let plan = Plan {
        ids: vec![1, 2],
        slots: vec![0, 0, 1, 2, 3],
        random: false,
        capacities: Some(HashMap::from([(1, 100), (2, 10)])),
    };
    assert_eq!(
        plan.select(&HashMap::from([(1, 1), (2, 4)]), 7, 5),
        [Some(1), Some(1), Some(2), Some(2), None]
    );
    assert_eq!(plan.select(&HashMap::from([(2, 0)]), 7, 5), [None; 5]);
}
#[test]
fn unit_seed_is_repeatable() {
    let mut a = [0, 1, 2, 3, 4];
    shuffle(&mut a, 7);
    assert_eq!(a, [1, 0, 4, 2, 3]);
    let mut b = [0, 1, 2, 3, 4];
    shuffle(&mut b, 0);
    assert_ne!(a, b);
}

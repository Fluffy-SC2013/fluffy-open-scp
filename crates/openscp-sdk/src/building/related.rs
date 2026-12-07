//! Host-independent reverse identity index. Hosts supply effective resources,
//! verified simulation Units and creation anchors; no package/group whitelist.
use super::{CreationAnchor, MAX_CHAIN, MENU_UNIT, PARENT, PROPERTY_TYPE};
use crate::{
    ResourceId,
    properties::{Kind, Property, PropertyFile, Value},
};
use std::collections::{BTreeMap, HashMap, HashSet};
const GRAPHICS: u32 = 0x08E17ED7;
const STATES: u32 = 0x0CA5CF4A;
const STATE_IDS: u32 = 0x0CA5CF4B;
const CHILDREN: u32 = 0x07E0AD0A;
type Identity = (u32, u32, u32);
fn identity(id: ResourceId) -> Identity {
    (id.type_id, id.group, id.instance)
}
fn normalize(k: &crate::properties::Key) -> ResourceId {
    ResourceId {
        type_id: if k.type_id == 0 {
            PROPERTY_TYPE
        } else {
            k.type_id
        },
        group: k.group,
        instance: k.instance,
    }
}
fn single(p: &Property) -> Option<ResourceId> {
    match &p.kind {
        Kind::Scalar(Value::Key(k)) => Some(normalize(k)),
        Kind::Array(v) if v.len() == 1 => match &v[0] {
            Value::Key(k) => Some(normalize(k)),
            _ => None,
        },
        _ => None,
    }
}
fn keys(p: &Property) -> Option<Vec<ResourceId>> {
    p.array()?
        .iter()
        .map(|v| match v {
            Value::Key(k) => Some(normalize(k)),
            _ => None,
        })
        .collect()
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    Resolved {
        unit: ResourceId,
        witness: Vec<ResourceId>,
        shared_component: bool,
    },
    Ambiguous {
        units: Vec<ResourceId>,
    },
    Unmapped,
    Missing(ResourceId),
    InvalidInheritance(ResourceId),
}
/// An immutable index can resolve an entire annotation library without rereading
/// packages. Every successful result retains exact provenance for snapshots.
pub struct RelatedIndex {
    files: HashMap<ResourceId, PropertyFile>,
    units: HashSet<ResourceId>,
    owners: HashMap<ResourceId, Vec<ResourceId>>,
    menus: HashMap<ResourceId, Vec<ResourceId>>,
    components: HashSet<ResourceId>,
    reverse: HashMap<ResourceId, BTreeMap<Identity, (ResourceId, Vec<ResourceId>)>>,
}
impl RelatedIndex {
    pub fn new(
        files: impl IntoIterator<Item = (ResourceId, PropertyFile)>,
        units: &[ResourceId],
        anchors: &[CreationAnchor],
    ) -> Self {
        let mut this = Self {
            files: files.into_iter().collect(),
            units: units.iter().copied().collect(),
            owners: HashMap::new(),
            menus: HashMap::new(),
            components: HashSet::new(),
            reverse: HashMap::new(),
        };
        for anchor in anchors {
            if this
                .files
                .get(&anchor.source)
                .is_some_and(|f| f.get(MENU_UNIT).is_some())
            {
                this.menus
                    .entry(anchor.source)
                    .or_default()
                    .push(anchor.unit);
            }
            if this.units.contains(&anchor.unit) {
                this.owners
                    .entry(anchor.unit)
                    .or_default()
                    .push(anchor.source);
            }
        }
        // Zoned growth Units are independent creation identities too.
        for unit in units {
            // A shared zoning prototype also carries a Zone. Only a concrete
            // Unit with its own graphics assignment establishes a growth body.
            if !this
                .files
                .get(unit)
                .and_then(|f| f.get(GRAPHICS))
                .and_then(single)
                .is_some_and(|key| key.type_id == PROPERTY_TYPE && key.group != 0)
            {
                continue;
            }
            if let Ok(chain) = this.chain(*unit) {
                if this
                    .property(&chain, 0x092F9CB4)
                    .and_then(single)
                    .is_some_and(|k| k.instance != 0)
                {
                    this.owners.entry(*unit).or_default().push(*unit);
                }
            }
        }
        // Follow explicit assembled child Units. Never promote a shared Parent
        // template merely because it has familiar numeric columns.
        let mut pending = units.to_vec();
        let mut visited = HashSet::new();
        while let Some(owner) = pending.pop() {
            if !visited.insert(owner) {
                continue;
            }
            let Ok(chain) = this.chain(owner) else {
                continue;
            };
            let children = [CHILDREN, 0x07E0AD08]
                .into_iter()
                .flat_map(|hash| {
                    this.property(&chain, hash)
                        .map(|p| {
                            keys(p)
                                .or_else(|| single(p).map(|k| vec![k]))
                                .unwrap_or_default()
                        })
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>();
            for key in children {
                let candidates = units
                    .iter()
                    .filter(|u| {
                        u.type_id == key.type_id
                            && u.instance == key.instance
                            && (key.group == 0 || u.group == key.group)
                    })
                    .copied()
                    .collect::<HashSet<_>>();
                if candidates.len() != 1 {
                    continue;
                }
                let child = *candidates.iter().next().unwrap();
                if !this.owners.contains_key(&child) {
                    this.components.insert(child);
                }
                this.owners.entry(child).or_default().push(owner);
                pending.push(child);
            }
        }
        let mut lot_families = HashMap::<u32, Vec<ResourceId>>::new();
        for (id, file) in &this.files {
            if file.get(STATES).is_some() {
                lot_families.entry(id.instance).or_default().push(*id);
            }
        }
        let owners = this.owners.keys().copied().collect::<Vec<_>>();
        for owner in owners {
            let Ok(chain) = this.chain(owner) else {
                continue;
            };
            let Some(root) = this
                .property(&chain, GRAPHICS)
                .and_then(single)
                .filter(|k| k.type_id == PROPERTY_TYPE && k.group != 0)
            else {
                continue;
            };
            let mut provenance = chain;
            provenance.extend(this.owners[&owner].iter().copied());
            this.register(owner, root, &provenance);
            if let Some(siblings) = lot_families.get(&root.instance) {
                for sibling in siblings {
                    if *sibling != root && this.same_lot_family(root, *sibling) {
                        this.register(owner, *sibling, &provenance);
                    }
                }
            }
        }
        this
    }
    fn chain(&self, mut id: ResourceId) -> Result<Vec<ResourceId>, Resolution> {
        let mut seen = HashSet::new();
        let mut result = vec![];
        loop {
            if id.type_id != PROPERTY_TYPE || !seen.insert(id) || result.len() >= MAX_CHAIN {
                return Err(Resolution::InvalidInheritance(id));
            }
            let Some(file) = self.files.get(&id) else {
                return Err(Resolution::Missing(id));
            };
            result.push(id);
            match file.get(PARENT) {
                None => return Ok(result),
                Some(p) => match single(p) {
                    Some(parent) => id = parent,
                    None => return Err(Resolution::InvalidInheritance(id)),
                },
            }
        }
    }
    fn property(&self, chain: &[ResourceId], hash: u32) -> Option<&Property> {
        chain.iter().find_map(|id| self.files.get(id)?.get(hash))
    }
    fn states(&self, chain: &[ResourceId]) -> Option<(Vec<ResourceId>, Vec<ResourceId>)> {
        let mut rows = keys(self.property(chain, STATES)?)?;
        // State-table group zero is relative to its graphics Lot, not a global
        // instance lookup. EP1 references with explicit groups stay exact.
        for row in &mut rows {
            if row.group == 0 {
                row.group = chain.first()?.group;
            }
        }
        let labels = keys(self.property(chain, STATE_IDS)?)?;
        if rows.is_empty()
            || rows.len() != labels.len()
            || labels.iter().any(|k| k.instance == 0)
            || labels
                .iter()
                .map(|k| identity(*k))
                .collect::<HashSet<_>>()
                .len()
                != labels.len()
            || !rows.contains(chain.first()?)
        {
            return None;
        }
        Some((rows, labels))
    }
    fn number(&self, chain: &[ResourceId], hash: u32) -> Option<f64> {
        match self.property(chain, hash)?.scalar()? {
            Value::Float(v) if v.is_finite() => Some(*v as f64),
            Value::Int32(v) => Some(*v as f64),
            Value::UInt32(v) => Some(*v as f64),
            _ => None,
        }
    }
    fn same_lot_family(&self, a: ResourceId, b: ResourceId) -> bool {
        if a.instance != b.instance {
            return false;
        }
        let (Ok(a), Ok(b)) = (self.chain(a), self.chain(b)) else {
            return false;
        };
        let p = self.property(&a, PARENT).and_then(single);
        if p.is_none() || p != self.property(&b, PARENT).and_then(single) {
            return false;
        }
        if self
            .states(&a)
            .zip(self.states(&b))
            .is_none_or(|(a, b)| a.1 != b.1)
        {
            return false;
        }
        [0x0BBBCDED, 0x0BBBCE2A].into_iter().all(|h| {
            self.number(&a, h).is_some_and(|v| v > 0.0) && self.number(&a, h) == self.number(&b, h)
        })
    }
    fn register(&mut self, owner: ResourceId, root: ResourceId, provenance: &[ResourceId]) {
        let mut pending = vec![(root, provenance.to_vec())];
        let mut seen = HashSet::new();
        while let Some((node, mut path)) = pending.pop() {
            if !seen.insert(node) || seen.len() > 4096 {
                continue;
            }
            let Ok(chain) = self.chain(node) else {
                continue;
            };
            path.extend(chain.iter().copied());
            let rows = self.states(&chain).map(|t| t.0).unwrap_or_default();
            self.reverse
                .entry(node)
                .or_default()
                .entry(identity(owner))
                .or_insert((owner, path.clone()));
            for row in rows {
                if row != node {
                    pending.push((row, path.clone()));
                }
            }
        }
    }
    pub fn resolve(&self, input: ResourceId) -> Resolution {
        let chain = match self.chain(input) {
            Ok(chain) => chain,
            Err(error) => return error,
        };
        if let Some(targets) = self.menus.get(&input) {
            let unique = targets.iter().copied().collect::<HashSet<_>>();
            if unique.len() > 1 {
                return Resolution::Ambiguous {
                    units: unique.into_iter().collect(),
                };
            }
            if let Some(unit) = unique.into_iter().next() {
                let mut witness = chain.clone();
                match self.chain(unit) {
                    Ok(path) => witness.extend(path),
                    Err(error) => return error,
                };
                return Resolution::Resolved {
                    unit,
                    witness,
                    shared_component: false,
                };
            }
        }
        for (distance, node) in chain.iter().enumerate() {
            if self.units.contains(node) && self.owners.contains_key(node) {
                let mut witness = chain[..=distance].to_vec();
                witness.extend(self.owners[node].iter().copied());
                return Resolution::Resolved {
                    unit: *node,
                    witness,
                    shared_component: self.components.contains(node)
                        && self.owners[node]
                            .iter()
                            .copied()
                            .collect::<HashSet<_>>()
                            .len()
                            > 1,
                };
            }
            if let Some(owners) = self.reverse.get(node) {
                if owners.len() > 1 {
                    return Resolution::Ambiguous {
                        units: owners.values().map(|(unit, _)| *unit).collect(),
                    };
                }
                if let Some((unit, path)) = owners.values().next() {
                    let mut witness = chain[..=distance].to_vec();
                    witness.extend(path.iter().copied());
                    return Resolution::Resolved {
                        unit: *unit,
                        witness,
                        shared_component: self.components.contains(unit)
                            && self.owners[unit]
                                .iter()
                                .copied()
                                .collect::<HashSet<_>>()
                                .len()
                                > 1,
                    };
                }
            }
        }
        Resolution::Unmapped
    }
}

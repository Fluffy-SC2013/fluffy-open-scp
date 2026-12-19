//! Offline composition over one immutable, decoded base resource.
use crate::{
    ResourceId,
    package::OverlayEntry,
    properties::{Kind, PropertyFile, Value},
};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub enum ScalarEdit {
    Set(Value),
    Add(Value),
    Multiply(Value),
}

#[derive(Debug, Clone)]
pub enum Edit {
    /// Exclusive for the entire TGI, including models and shaders.
    Replace(Vec<u8>),
    Property {
        hash: u32,
        edit: ScalarEdit,
    },
}

/// The host supplies operations already admitted for this resource and scope.
#[derive(Debug, Clone)]
pub struct ResourceChange {
    pub owner: String,
    pub order: i32,
    pub edit: Edit,
}

/// Pass the entry to the existing DBPF overlay writer. None denotes a whole
/// resource. Owner lists are in execution order, including repeated operations.
#[derive(Debug, PartialEq, Eq)]
pub struct ResourceView {
    pub entry: OverlayEntry,
    pub sources: BTreeMap<Option<u32>, Vec<String>>,
}

#[derive(Debug, thiserror::Error)]
pub enum CompositionError {
    #[error("missing resource owner")]
    MissingOwner,
    #[error("conflicting edits to {id} property {property:?} by {first} and {second}")]
    Conflict {
        id: ResourceId,
        property: Option<u32>,
        first: String,
        second: String,
    },
    #[error("invalid property operation on {id} at {hash:#010x} by {owner}")]
    InvalidEdit {
        id: ResourceId,
        hash: u32,
        owner: String,
    },
    #[error("base PROP cannot be round-tripped losslessly: {0}")]
    NonCanonical(ResourceId),
    #[error(transparent)]
    Property(#[from] crate::properties::Error),
}

fn apply(current: &Value, edit: &ScalarEdit) -> Option<Value> {
    use ScalarEdit::*;
    use Value::*;
    match (current, edit) {
        (Float(_), Set(Float(x))) if !x.is_finite() => None,
        (v, Set(x)) if std::mem::discriminant(v) == std::mem::discriminant(x) => Some(x.clone()),
        (UInt32(x), Add(UInt32(y))) => x.checked_add(*y).map(UInt32),
        (UInt32(x), Multiply(UInt32(y))) => x.checked_mul(*y).map(UInt32),
        (Int32(x), Add(Int32(y))) => x.checked_add(*y).map(Int32),
        (Int32(x), Multiply(Int32(y))) => x.checked_mul(*y).map(Int32),
        (Float(x), Add(Float(y))) => Some(x + y).filter(|v| v.is_finite()).map(Float),
        (Float(x), Multiply(Float(y))) => Some(x * y).filter(|v| v.is_finite()).map(Float),
        _ => None,
    }
}

/// Rebuild from the original bytes after removing a mod. Numeric operations
/// run by ascending order, then owner, then declaration order within one owner.
/// Set is exclusive per hash. Any failure discards the entire candidate.
pub fn compose_resource(
    base: &OverlayEntry,
    changes: &[ResourceChange],
) -> Result<ResourceView, CompositionError> {
    use CompositionError::*;
    let id = base.id;
    let mut ordered: Vec<_> = changes.iter().collect();
    if ordered.iter().any(|c| c.owner.trim().is_empty()) {
        return Err(MissingOwner);
    }
    ordered.sort_by_key(|c| (c.order, &c.owner));
    let mut sources = BTreeMap::new();
    if ordered.is_empty() {
        return Ok(ResourceView {
            entry: base.clone(),
            sources,
        });
    }
    let conflict = |property, first: &ResourceChange, second: &ResourceChange| Conflict {
        id,
        property,
        first: first.owner.clone(),
        second: second.owner.clone(),
    };
    if let Some(index) = ordered
        .iter()
        .position(|c| matches!(c.edit, Edit::Replace(_)))
    {
        let change = ordered[index];
        if ordered.len() > 1 {
            let other = if index == 0 { ordered[1] } else { ordered[0] };
            return Err(conflict(None, change, other));
        }
        let Edit::Replace(bytes) = &change.edit else {
            unreachable!()
        };
        sources.insert(None, vec![change.owner.clone()]);
        return Ok(ResourceView {
            entry: OverlayEntry::new(id, bytes.clone()),
            sources,
        });
    }
    if id.type_id != 0x00b1_b104 {
        let Edit::Property { hash, .. } = ordered[0].edit else {
            unreachable!()
        };
        return Err(InvalidEdit {
            id,
            hash,
            owner: ordered[0].owner.clone(),
        });
    }
    let mut prop = PropertyFile::parse(&base.data)?;
    if prop.encode_canonical()? != base.data {
        return Err(NonCanonical(id));
    }
    let mut first = BTreeMap::new();
    for change in ordered {
        let Edit::Property { hash, edit } = &change.edit else {
            unreachable!()
        };
        let invalid = || InvalidEdit {
            id,
            hash: *hash,
            owner: change.owner.clone(),
        };
        let exclusive = matches!(edit, ScalarEdit::Set(_));
        if let Some(&(prior, locked)) = first.get(hash) {
            if locked || exclusive {
                return Err(conflict(Some(*hash), prior, change));
            }
        } else {
            first.insert(*hash, (change, exclusive));
        }
        let row = prop
            .values
            .binary_search_by_key(hash, |p| p.hash)
            .map_err(|_| invalid())?;
        let Kind::Scalar(value) = &mut prop.values[row].kind else {
            return Err(invalid());
        };
        *value = apply(value, edit).ok_or_else(invalid)?;
        sources
            .entry(Some(*hash))
            .or_default()
            .push(change.owner.clone());
    }

    let bytes = prop.encode_canonical()?;
    if PropertyFile::parse(&bytes)? != prop {
        return Err(NonCanonical(id));
    }
    Ok(ResourceView {
        entry: OverlayEntry::new(id, bytes),
        sources,
    })
}

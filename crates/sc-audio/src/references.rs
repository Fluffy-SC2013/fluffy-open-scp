use crate::{Result, invalid};
use sc_properties::{Kind, PropertyFile, Value};
use serde::{Deserialize, Serialize};

pub fn role(hash: u32) -> Option<&'static str> {
    Some(match hash {
        0x0BFF56D5 => "queryStart",
        0x0BFF56DF => "queryStop",
        0x0C17194F => "simEntered",
        0x0C171954 => "simExited",
        0x0C17195C => "saleMade",
        0x0C3422FF => "shopperCarEntered",
        0x0C342303 => "shopperSimEntered",
        0x0C342306 => "workerCarEntered",
        0x0C34230A => "workerSimEntered",
        0x0C34230D => "residentCarEntered",
        0x0C342311 => "residentSimEntered",
        0x0C342314 => "shopperCarExited",
        0x0C342318 => "shopperSimExited",
        0x0C34231B => "workerCarExited",
        0x0C34231E => "workerSimExited",
        0x0C342321 => "residentCarExited",
        0x0C342324 => "residentSimExited",
        0x0A8E881C => "bank",
        0x0A8E881D => "modelStart",
        0x0A8E881E => "modelStop",
        0x0E7A6FDE => "plop",
        0x825EAEF6 => "travelStart",
        0x9FBAEB70 => "travelStop",
        0x69D716BE => "leaveIntersection",
        0x0D9BD95C => "hornHeavy",
        0x0D9BD96A => "hornLight",
        0x0CE4A3E2 => "simulationAudioEvent",
        0x0E334C55 => "binAudioEvent",
        0x0DCA0D6A => "vignetteAudio",
        0x0D8D2FE4 => "vignetteStart",
        0x0D8D39B6 => "vignetteStop",
        0x0A8E93B2 | 0x0CC622E2 => "parameter",
        _ => return None,
    })
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub property: u32,
    pub row: usize,
    pub id: u32,
    pub role: String,
}
pub fn bindings(props: &PropertyFile) -> Vec<Binding> {
    let mut out = Vec::new();
    for p in &props.values {
        let Some(role) = role(p.hash) else {
            continue;
        };
        let values = match &p.kind {
            Kind::Scalar(v) => std::slice::from_ref(v),
            Kind::Array(v) => v.as_slice(),
            Kind::Empty => continue,
        };
        for (row, v) in values.iter().enumerate() {
            if let Value::Key(k) = v {
                if k.instance != 0 && k.instance != 0x2CA33BDB {
                    out.push(Binding {
                        property: p.hash,
                        row,
                        id: k.instance,
                        role: role.into(),
                    });
                }
            }
        }
    }
    out
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BindingEdit {
    pub property: u32,
    pub row: usize,
    pub expected_id: u32,
    pub event_id: u32,
}
/// Change only existing event Key values. Pairing, flags, scalar/array and other properties survive.
pub fn patch(props: &PropertyFile, edits: &[BindingEdit]) -> Result<PropertyFile> {
    let mut out = props.clone();
    let mut seen = std::collections::HashSet::new();
    for e in edits {
        if e.event_id == 0 || e.event_id == 0x2CA33BDB || !seen.insert((e.property, e.row)) {
            return Err(invalid("empty event or duplicate binding edit"));
        }
        match role(e.property) {
            Some("bank" | "parameter") | None => {
                return Err(invalid("property is not an event binding"));
            }
            _ => {}
        }
        let p = out
            .values
            .iter_mut()
            .find(|p| p.hash == e.property)
            .ok_or_else(|| invalid("binding property missing"))?;
        let v = match &mut p.kind {
            Kind::Scalar(v) if e.row == 0 => Some(v),
            Kind::Array(v) => v.get_mut(e.row),
            _ => None,
        }
        .ok_or_else(|| invalid("binding row missing"))?;
        let Value::Key(k) = v else {
            return Err(invalid("binding is not a Key"));
        };
        if k.instance != e.expected_id {
            return Err(invalid("binding changed since inspection"));
        }
        k.instance = e.event_id;
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    use sc_properties::{Key, PropType, Property, PropertyEncoding};
    #[test]
    fn patch_preserves_pairing_and_checks_old_value() {
        let p = PropertyFile {
            claimed_count: 1,
            values: vec![Property {
                hash: 0x0E334C55,
                prop_type: PropType::Key,
                kind: Kind::Array(vec![Value::Key(Key {
                    type_id: 0,
                    group: 0,
                    instance: 5,
                })]),
                encoding: PropertyEncoding {
                    flags: 0x809c,
                    array_item_size: Some(12),
                },
            }],
        };
        let edit = BindingEdit {
            property: 0x0E334C55,
            row: 0,
            expected_id: 5,
            event_id: 9,
        };
        let out = patch(&p, &[edit]).unwrap();
        assert_eq!(bindings(&out)[0].id, 9);
        assert_eq!(out.values[0].encoding, p.values[0].encoding);
        assert!(
            patch(
                &out,
                &[BindingEdit {
                    property: 0x0E334C55,
                    row: 0,
                    expected_id: 5,
                    event_id: 9
                }]
            )
            .is_err()
        );
        let bytes = out.encode_canonical().unwrap();
        assert_eq!(PropertyFile::parse(&bytes).unwrap().values, out.values);
    }
}

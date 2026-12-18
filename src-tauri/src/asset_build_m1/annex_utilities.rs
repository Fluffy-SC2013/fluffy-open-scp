//! University 4250AE35 owns both road sinks. Business School 426F38E2
//! inherits demand registration from 48E0C000:C34674D9, without either sink.
//! Apply only at final annex linkage, after the standalone child was validated.
use super::super::{
    behavior_templates::{ENABLE, EXCLUDED, array, key},
    menu::HASH_PARENT,
    property_edit::set_array_with_flags,
};
use sc_properties::{Kind, PropType, PropertyFile, Value};

const ROAD: [u32; 2] = [0x4893_9D96, 0x825B_4CA4];
const ALTERNATE: [u32; 2] = [0x19E5_DB54, 0xD606_8BEA];
const MODULE: [u32; 2] = [0xEA2B_32BB, 0x4922_A3A5];

fn matches_id(v: &Value, id: u32) -> bool {
    matches!(v, Value::Key(k) if k.instance == id)
}

fn count(unit: &PropertyFile, id: u32) -> Result<usize, String> {
    ENABLE.into_iter().try_fold(0, |n, h| {
        Ok(n + array(unit, h)?.iter().filter(|v| matches_id(v, id)).count())
    })
}

// Keep the first native declaration, including its original position and
// encoding. Never rewrite demand, capacity, payroll or activation fields.
pub(super) fn link(unit: &mut PropertyFile, module: bool) -> Result<(), String> {
    let mut seen = [false; 2];
    for hash in ENABLE {
        let Some(p) = unit.values.iter_mut().find(|p| p.hash == hash) else {
            continue;
        };
        let Kind::Array(values) = &mut p.kind else {
            return Err(format!("ANNEX invalid bundle array {hash:08X}"));
        };
        values.retain_mut(|v| {
            for i in 0..2 {
                if matches_id(v, ROAD[i]) || matches_id(v, ALTERNATE[i]) || matches_id(v, MODULE[i])
                {
                    if seen[i] {
                        return false;
                    }
                    seen[i] = true;
                    *v = key(if module { MODULE[i] } else { ROAD[i] });
                    break;
                }
            }
            true
        });
    }
    // A non-flattened authored child can inherit road services from its
    // standalone template. Mask those without replacing the business parent.
    if module && unit.get(HASH_PARENT).is_some() {
        let mut excluded = array(unit, EXCLUDED)?.to_vec();
        let mut enabled = array(unit, ENABLE[3])?.to_vec();
        for id in ROAD.into_iter().chain(ALTERNATE) {
            if !excluded.iter().any(|v| matches_id(v, id)) {
                excluded.push(key(id))
            }
        }
        for i in 0..2 {
            if !seen[i] {
                enabled.push(key(MODULE[i]))
            }
        }
        set_array_with_flags(unit, EXCLUDED, PropType::Key, excluded, 0x809C);
        set_array_with_flags(unit, ENABLE[3], PropType::Key, enabled, 0x809C);
    }
    verify(unit, module)
}

pub(super) fn verify(unit: &PropertyFile, module: bool) -> Result<(), String> {
    let excluded = array(unit, EXCLUDED)?;
    let masked = |id| excluded.iter().any(|v| matches_id(v, id));
    for i in 0..2 {
        let (required, forbidden) = if module {
            (MODULE[i], ROAD[i])
        } else {
            (ROAD[i], MODULE[i])
        };
        if count(unit, required)? != 1
            || masked(required)
            || count(unit, forbidden)? != 0
            || count(unit, ALTERNATE[i])? != 0
            || (module
                && unit.get(HASH_PARENT).is_some()
                && (!masked(ROAD[i]) || !masked(ALTERNATE[i])))
        {
            return Err(format!(
                "ANNEX utility ownership: expected one {required:08X}, no competing consumer"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> PropertyFile {
        let mut unit = PropertyFile::default();
        for h in [ENABLE[1], ENABLE[3]] {
            set_array_with_flags(
                &mut unit,
                h,
                PropType::Key,
                vec![key(ROAD[0]), key(0x30645625), key(ROAD[1])],
                0x809C,
            );
        }
        unit
    }
    #[test]
    fn campus_separates_road_consumers_from_demand_and_preserves_other_entries() {
        for module in [true, false] {
            let mut u = fixture();
            assert!(verify(&u, module).is_err());
            link(&mut u, module).unwrap();
            let bytes = super::super::encode(&u).unwrap();
            let mut written = PropertyFile::parse(&bytes).unwrap();
            verify(&written, module).unwrap();
            assert!(verify(&written, !module).is_err());
            assert_eq!(count(&written, 0x30645625).unwrap(), 2);
            link(&mut written, module).unwrap();
            assert_eq!(super::super::encode(&written).unwrap(), bytes);
            set_array_with_flags(
                &mut written,
                ENABLE[3],
                PropType::Key,
                vec![key(ALTERNATE[0])],
                0x809C,
            );
            assert!(verify(&written, module).is_err());
        }
    }
    #[test]
    fn inherited_road_consumers_are_excluded_and_missing_or_masked_demand_fails() {
        let mut u = PropertyFile::default();
        assert!(link(&mut u, true).is_err());
        super::super::set_scalar(&mut u, HASH_PARENT, PropType::Key, key(0x2A25CF66));
        link(&mut u, true).unwrap();
        let mut bad = array(&u, EXCLUDED).unwrap().to_vec();
        bad.push(key(MODULE[1]));
        set_array_with_flags(&mut u, EXCLUDED, PropType::Key, bad, 0x809C);
        assert!(verify(&u, true).is_err());
    }
}

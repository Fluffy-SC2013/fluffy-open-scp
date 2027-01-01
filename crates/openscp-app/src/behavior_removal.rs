//! Individual viewport deletes refer to the original revision, never to a
//! shifting display ordinal. Only the affected families enter writeback.
use super::{BehaviorSource, Value, json, scene_family};
use std::collections::BTreeSet;

impl BehaviorSource {
    /// Record the original slot even after earlier deletions or a bulk prop pass.
    pub fn remove_scene_unit(&self, data: &mut Value, lights: bool, index: usize) -> bool {
        let key = if lights { "lightUnits" } else { "savedUnits" };
        let Some(current) = data[key].get(index) else {
            return false;
        };
        let Some(rows) = self.authored[key].as_array() else {
            return false;
        };
        let missing = &data["removedSceneRows"][key];
        let Some((slot, source)) = rows
            .iter()
            .enumerate()
            .filter(|(i, row)| {
                !(data["replaceSavedProps"] == true && row["kind"] == "prop")
                    && !missing.as_array().is_some_and(|a| a.contains(&json!(i)))
            })
            .nth(index)
        else {
            return false;
        };
        if current["kind"] != source["kind"] || current["id"] != source["id"] {
            return false;
        }
        let deleted = &mut data["removedSceneRows"][key];
        if deleted.is_null() {
            *deleted = json!([]);
        }
        let Some(slots) = deleted.as_array_mut() else {
            return false;
        };
        slots.push(json!(slot));
        data[key].as_array_mut().unwrap().remove(index);
        true
    }
}

pub(super) fn apply(
    scene: &mut Value,
    before: &Value,
    after: &Value,
    removed: &Value,
) -> Result<(), String> {
    let invalid = "behavior.invalid";
    let groups = removed.as_object().ok_or(invalid)?;
    if groups
        .keys()
        .any(|k| !matches!(k.as_str(), "lightUnits" | "savedUnits"))
    {
        return Err(invalid.into());
    }
    for (key, ids) in groups {
        let original = before[key].as_array().ok_or(invalid)?;
        let ids = ids.as_array().ok_or(invalid)?;
        let mut slots = BTreeSet::new();
        let mut families = BTreeSet::new();
        for id in ids {
            let slot = id
                .as_u64()
                .and_then(|i| usize::try_from(i).ok())
                .ok_or(invalid)?;
            let unit = original.get(slot).ok_or(invalid)?;
            if !slots.insert(slot) {
                return Err(invalid.into());
            }
            families.insert(if key == "lightUnits" {
                "lights".to_owned()
            } else {
                scene_family(unit).ok_or(invalid)?
            });
        }
        let keep = original
            .iter()
            .enumerate()
            .filter(|(i, u)| {
                !slots.contains(i) && !(after["replaceSavedProps"] == true && u["kind"] == "prop")
            })
            .count();
        if after[key].as_array().ok_or(invalid)?.len() != keep {
            return Err(invalid.into());
        }
        let mut ordinal = 0;
        scene["units"].as_array_mut().ok_or(invalid)?.retain(|row| {
            let belongs = if key == "lightUnits" {
                row["kind"] == "light"
            } else {
                scene_family(row).is_some()
            };
            if !belongs {
                return true;
            }
            let delete = slots.contains(&ordinal);
            ordinal += 1;
            !delete
        });
        let writes = &mut scene["editor"]["workbench"]["writes"];
        if writes.is_null() {
            *writes = json!([]);
        }
        let writes = writes.as_array_mut().ok_or(invalid)?;
        for family in families {
            let name = Value::String(family);
            if !writes.contains(&name) {
                writes.push(name);
            }
        }
    }
    Ok(())
}

//! Read-only evidence for the selected resource. Raw columns are not edit grants.
use super::*;
pub(super) fn describe(root: &Path, asset: &Asset) -> Result<Value, String> {
    let Some(package) = snapshot(root, asset)? else {
        return Ok(Value::Null);
    };
    let selected = source::tgi(&asset.input)?;
    // Older menu snapshots may contain only the confirmed simulation chain.
    let selected = if package.entries().iter().any(|e| e.id == selected) {
        selected
    } else {
        source::tgi(asset.core.as_deref().ok_or("numericStudio.errors.schema")?)?
    };
    let chain = source::chain(selected, |id| {
        let entry = package
            .entries()
            .iter()
            .find(|e| e.id == id)
            .ok_or("numericStudio.errors.inheritance")?;
        package.read(entry).map_err(error)
    })?;
    let mut properties = BTreeMap::new();
    for (owner, file) in &chain {
        for property in &file.values {
            properties.entry(property.hash).or_insert_with(||json!({"hash":format!("{:08X}",property.hash),"type":property.prop_type.name(),"value":raw_number(property),"owner":owner.to_string()}));
        }
    }
    let values = properties
        .values()
        .filter(|p| p["value"].is_number() || p["value"].is_array())
        .cloned()
        .collect::<Vec<_>>();
    Ok(json!({"propertyCount":properties.len(),"numericCount":values.len(),"properties":values}))
}

fn raw_number(property: &sc_properties::Property) -> Value {
    fn number(value: &PropValue) -> Option<f64> {
        match value {
            PropValue::Float(v) if v.is_finite() => Some(*v as f64),
            PropValue::Int32(v) => Some(*v as f64),
            PropValue::UInt32(v) => Some(*v as f64),
            _ => None,
        }
    }
    match &property.kind {
        sc_properties::Kind::Scalar(v) => number(v).map_or(Value::Null, |n| json!(n)),
        sc_properties::Kind::Array(v) if !v.is_empty() => v
            .iter()
            .map(number)
            .collect::<Option<Vec<_>>>()
            .map_or(Value::Null, |v| json!(v)),
        _ => Value::Null,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numeric_raw_capacity_arrays_preserve_all_slots_without_granting_edits() {
        let mut p = sc_properties::Property {
            hash: 0x07E0AD24,
            prop_type: sc_properties::PropType::Int32,
            kind: sc_properties::Kind::Array(vec![PropValue::Int32(20), PropValue::Int32(1000)]),
            encoding: Default::default(),
        };
        assert_eq!(raw_number(&p), json!([20.0, 1000.0]));
        p.kind = sc_properties::Kind::Scalar(PropValue::Float(f32::NAN));
        assert!(raw_number(&p).is_null());
    }
}

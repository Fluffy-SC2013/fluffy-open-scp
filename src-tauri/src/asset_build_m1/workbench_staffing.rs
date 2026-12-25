//! Opening thresholds for authored buildings, before validation and schema overlay.
//! Native references: docs/re/workers-needed-alert-20261219.md.
use serde_json::{Value, json};

pub(super) fn building(labor: &mut Value) -> Result<(), String> {
    // Use the same tier precedence as the production compiler.
    let spec =
        super::behavior_nodes::parse_labor(Some(labor))?.ok_or("missing building workforce")?;
    let total = i64::from(spec.w1) + i64::from(spec.w2) + i64::from(spec.w3);
    if total > 100_000 {
        return Err("semantics.labor: totalJobs exceeds 100000".into());
    }
    // The base and an allocated office may be separate employers.
    labor["minWorkers"] = json!(i32::from(total > 0));
    Ok(())
}

pub(super) fn leaf(params: &mut Value, commercial: bool) -> Result<(), String> {
    let Some(fields) = params.as_object_mut() else {
        return Ok(());
    };
    fields.remove("minWorkers");
    fields.remove("retailMinWorkers");
    if !commercial {
        return Ok(());
    }
    let mut jobs = 0;
    let mut explicit = false;
    for key in ["jobsW1", "jobsW2", "jobsW3"] {
        if let Some(value) = fields.get(key).filter(|v| !v.is_null()) {
            explicit = true;
            jobs += value
                .as_i64()
                .filter(|n| (0..=100_000).contains(n))
                .ok_or_else(|| format!("COMMERCIAL_PARAMETER: {key}"))?;
        }
    }
    if jobs > 100_000 {
        return Err("COMMERCIAL_PARAMETER: combined totalJobs".into());
    }
    // No explicit jobs means the native donor must supply both jobs and minimum.
    if explicit {
        let (capacity, minimum) = if fields
            .get("shoppersW3")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            > 0
            && ["shoppersW1", "shoppersW2"]
                .iter()
                .all(|key| fields.get(*key).and_then(Value::as_i64) == Some(0))
        {
            (150, 10)
        } else {
            (250, 20)
        };
        let threshold = if jobs == 0 {
            0
        } else {
            (jobs * minimum / capacity).clamp(1, minimum)
        };
        fields.insert("retailMinWorkers".into(), json!(threshold));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_office_and_small_retail_keep_staffed_units_openable() {
        let mut value = json!({"workers": 12, "minWorkers": 900});
        building(&mut value).unwrap();
        let labor = super::super::behavior_nodes::parse_labor(Some(&value)).unwrap();
        let mut nodes = [json!({"type":"office","params":{"allocation":{"w1":11}}})];
        let split = super::super::office_budget::allocate(labor, &mut nodes)
            .unwrap()
            .unwrap();
        assert_eq!(split.host.unwrap().min_workers, 1);
        assert_eq!(nodes[0]["params"]["minWorkers"], 1);
        let tiers =
            super::super::behavior_commercial_mixed::split_staffing([1, 1, 1], labor.unwrap());
        assert_eq!(tiers.map(|s| (s.w1, s.min_workers)), [(4, 1); 3]);
    }

    #[test]
    fn ignores_legacy_thresholds_and_checks_the_final_payroll() {
        for (jobs, expected) in [(0, 0), (1, 1), (850, 1)] {
            let mut labor = json!({"workers":25,"w1":jobs,"w2":0,"w3":0,"minWorkers":999});
            building(&mut labor).unwrap();
            assert_eq!(labor["minWorkers"], expected);
        }
        assert!(building(&mut json!({"workers":100001})).is_err());
        let mut params = json!({"retailMinWorkers":55,"minWorkers":99});
        leaf(&mut params, true).unwrap();
        assert_eq!(params, json!({}));
        for (jobs, expected) in [(0, 0), (1, 1), (70, 5), (250, 20)] {
            params["jobsW1"] = json!(jobs);
            leaf(&mut params, true).unwrap();
            assert_eq!(params["retailMinWorkers"], expected);
        }
        params["jobsW2"] = json!(100000);
        assert!(leaf(&mut params, true).is_err());
    }
}

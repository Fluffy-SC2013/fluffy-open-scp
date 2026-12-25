//! Menu office components draw from the building's existing payroll.
use super::behavior_nodes::{LaborSpec, ResolvedBehavior};
use serde_json::{Value, json};

pub(super) struct Split {
    pub host: Option<LaborSpec>,
    office: [i32; 3],
    schedule: Option<[i32; 8]>,
}

pub(super) fn allocate(
    labor: Option<LaborSpec>,
    nodes: &mut [Value],
) -> Result<Option<Split>, String> {
    let mut offices = nodes.iter_mut().filter(|n| n["type"] == "office");
    let Some(node) = offices.next() else {
        return Ok(None);
    };
    if offices.next().is_some() {
        return Err("OFFICE_CONFLICT".into());
    }
    let params = &mut node["params"];
    // Raw legacy schemas without a building workforce keep the donor recipe.
    let Some(mut base) = labor else {
        if params.get("allocation").is_some() {
            return Err("OFFICE_PARAMETER: missing workforce".into());
        }
        return Ok(None);
    };
    if node_has_invalid_params(params) {
        return Err("OFFICE_PARAMETER: allocation".into());
    }
    if params.is_null() {
        *params = json!({});
    }
    let totals = [base.w1, base.w2, base.w3];
    let mut office = totals;
    for (i, key) in ["w1", "w2", "w3"].into_iter().enumerate() {
        if let Some(value) = params["allocation"].get(key) {
            office[i] = value
                .as_i64()
                .filter(|v| (0..=i64::from(totals[i])).contains(v))
                .ok_or_else(|| format!("OFFICE_PARAMETER: {key} exceeds building allocation"))?
                as i32;
        }
        params[key] = json!(office[i]);
    }
    let total: i64 = totals.map(i64::from).into_iter().sum();
    let count: i64 = office.map(i64::from).into_iter().sum();
    if !(1..=100_000).contains(&count) || i64::from(base.min_workers) > total {
        return Err("OFFICE_PARAMETER: allocation/totalJobs".into());
    }
    // Keep the aggregate opening threshold, subject to the office minimum of one.
    let minimum = ((i64::from(base.min_workers) * count + total - 1) / total).max(1) as i32;
    params["minWorkers"] = json!(minimum);
    // An independently staffed remainder must not inherit the zero-job
    // container threshold after the office takes the last opening slot.
    base.min_workers = (base.min_workers - minimum).max(i32::from(count < total));
    base.w1 -= office[0];
    base.w2 -= office[1];
    base.w3 -= office[2];
    Ok(Some(Split {
        host: (count < total).then_some(base),
        office,
        schedule: base.schedule,
    }))
}

fn node_has_invalid_params(params: &Value) -> bool {
    (!params.is_null() && !params.is_object())
        || params.get("allocation").is_some_and(|a| {
            !a.is_object()
                || a.as_object()
                    .is_some_and(|v| v.keys().any(|k| !matches!(k.as_str(), "w1" | "w2" | "w3")))
        })
}

impl Split {
    pub fn apply(&self, components: &mut ResolvedBehavior) -> Result<(), String> {
        let office = &mut components
            .units
            .iter_mut()
            .find(|u| u.program.office.is_some())
            .ok_or("OFFICE_PARAMETER: missing office unit")?
            .program;
        for (i, jobs) in self.office.iter().enumerate() {
            if office.set_float_fields.get(&(0x0A79_17C5 + i as u32)) != Some(&f64::from(*jobs)) {
                return Err("OFFICE_PARAMETER: workforce mismatch".into());
            }
        }
        if let Some(schedule) = self.schedule {
            for (i, value) in schedule.into_iter().enumerate() {
                let hash = 0x0D00_853A + i as u32;
                office.set_int_fields.insert(hash, value);
                if !office.declared_unit_columns.contains(&hash) {
                    office.declared_unit_columns.push(hash);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{behavior_copan_base, behavior_nodes::parse_labor};
    use super::*;
    fn compile(params: Value) -> Result<ResolvedBehavior, String> {
        let labor = parse_labor(Some(
            &json!({"w1":100,"w2":50,"w3":5,"minWorkers":7,"schedule":[0,0,7,7,6,6,0,0]}),
        ))?;
        behavior_copan_base::compile_building(
            labor,
            &[
                json!({"id":"green","type":"tree","params":{}}),
                json!({"id":"value","type":"landvalue","params":{}}),
                json!({"id":"work","type":"office","params":params}),
            ],
        )
    }
    #[test]
    fn office_budget_conserves_each_tier() {
        for (params, expected) in [
            (json!({}), [100, 50, 5]),
            (json!({"allocation":{"w1":40,"w2":10,"w3":0}}), [40, 10, 0]),
            (json!({"allocation":{"w1":100,"w2":0,"w3":0}}), [100, 0, 0]),
        ] {
            let program = compile(params).unwrap();
            let child = &program
                .units
                .iter()
                .find(|u| u.program.office.is_some())
                .unwrap()
                .program;
            for (i, total) in [100, 50, 5].into_iter().enumerate() {
                let hash = 0x0A79_17C5 + i as u32;
                assert_eq!(child.set_float_fields[&hash], f64::from(expected[i]));
                assert_eq!(
                    program
                        .set_float_fields
                        .get(&hash)
                        .copied()
                        .unwrap_or_default()
                        + child.set_float_fields[&hash],
                    f64::from(total)
                );
            }
            assert_eq!(child.set_int_fields[&0x0D00_853A], 0);
            assert_eq!(child.set_int_fields[&0x0D00_853C], 7);
        }
    }
    #[test]
    fn office_budget_rejects_invalid_counts() {
        for allocation in [
            json!({"w1":101}),
            json!({"w2":-1}),
            json!({"w3":1.5}),
            json!({"w1":0,"w2":0,"w3":0}),
        ] {
            assert!(
                compile(json!({"allocation":allocation}))
                    .unwrap_err()
                    .contains("OFFICE_PARAMETER")
            );
        }
    }
}

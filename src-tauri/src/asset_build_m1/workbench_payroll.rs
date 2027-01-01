//! Partition a single authored workforce before native component recipes expand.
//! Without an authored payroll, retain the native per-recipe defaults.
use super::behavior_nodes::LaborSpec;
use serde_json::{Value, json};

const TIERS: [&str; 3] = ["w1", "w2", "w3"];
const JOBS: [&str; 3] = ["jobsW1", "jobsW2", "jobsW3"];

fn counts(staff: LaborSpec) -> [i32; 3] {
    [staff.w1, staff.w2, staff.w3]
}

fn input(v: &Value, max: i32, tier: usize) -> Result<Option<i32>, String> {
    if v.is_null() {
        return Ok(None);
    }
    v.as_i64()
        .filter(|n| (0..=i64::from(max)).contains(n))
        .map(|n| Some(n as i32))
        .ok_or_else(|| {
            format!(
                "BUILDING_WORKFORCE: {} exceeds building allocation",
                TIERS[tier]
            )
        })
}

// The office allocator takes its share from what remains after this component.
// A tier can be manual for either employer and automatic for the other.
fn share(staff: LaborSpec, component: &Value, office: Option<&Value>) -> Result<[i32; 3], String> {
    let mut jobs = [0; 3];
    for (i, total) in counts(staff).into_iter().enumerate() {
        let fixed = input(&component["params"]["allocation"][TIERS[i]], total, i)?;
        let other = match office {
            Some(node) => input(&node["params"]["allocation"][TIERS[i]], total, i)?,
            None => Some(0),
        };
        if fixed.unwrap_or_default() + other.unwrap_or_default() > total {
            return Err(format!(
                "BUILDING_WORKFORCE: {} exceeds building allocation",
                TIERS[i]
            ));
        }
        jobs[i] = fixed.unwrap_or_else(|| other.map_or(total / 2, |n| total - n));
    }
    Ok(jobs)
}

fn reserve(mut staff: LaborSpec, node: &mut Value, jobs: [i32; 3]) -> Option<LaborSpec> {
    let total: i64 = counts(staff).map(i64::from).into_iter().sum();
    let count: i64 = jobs.map(i64::from).into_iter().sum();
    let min = if count == 0 {
        0
    } else {
        ((i64::from(staff.min_workers) * count + total - 1) / total).clamp(1, count) as i32
    };
    node["labor"] =
        json!({"w1":jobs[0],"w2":jobs[1],"w3":jobs[2],"minWorkers":min,"schedule":staff.schedule});
    staff.w1 -= jobs[0];
    staff.w2 -= jobs[1];
    staff.w3 -= jobs[2];
    staff.min_workers = (staff.min_workers - min).max(i32::from(count < total));
    (count < total).then_some(staff)
}

pub(super) fn reserve_retail(
    staff: Option<LaborSpec>,
    nodes: &mut [Value],
) -> Result<Option<LaborSpec>, String> {
    let Some(index) = nodes.iter().position(|n| n["type"] == "commercial") else {
        return Ok(staff);
    };
    let Some(base) = staff else {
        return if nodes[index]["params"]["allocation"]
            .as_object()
            .is_some_and(|a| !a.is_empty())
        {
            Err("BUILDING_WORKFORCE: missing building workforce".into())
        } else {
            Ok(None)
        };
    };
    let office = nodes.iter().find(|n| n["type"] == "office");
    let jobs = share(base, &nodes[index], office)?;
    if office.is_some() && jobs == counts(base) {
        return Err("OFFICE_PARAMETER: allocation/totalJobs".into());
    }
    let node = &mut nodes[index];
    // Legacy graphs carry unrelated additive jobsW* defaults. Only the explicit
    // allocation object participates in the building budget, as it does for offices.
    if let Some(p) = node["params"].as_object_mut() {
        for key in JOBS.into_iter().chain(["retailMinWorkers"]) {
            p.remove(key);
        }
    }
    Ok(reserve(base, node, jobs))
}

pub(super) fn reserve_hotel(
    staff: Option<LaborSpec>,
    host: &[Value],
    components: &mut [Value],
) -> Result<Option<LaborSpec>, String> {
    let Some(base) = staff else { return Ok(None) };
    let Some(hotel) = components.iter_mut().find(|n| n["type"] == "hotel") else {
        return Ok(staff);
    };
    // In the shared retail + office recipe both activities use one payroll.
    let employer = host
        .iter()
        .find(|n| matches!(n["type"].as_str(), Some("office" | "commercial")));
    let jobs = share(base, hotel, employer)?;
    Ok(reserve(base, hotel, jobs))
}

pub(super) fn controlnet(staff: LaborSpec, nodes: &mut [Value]) -> Result<(), String> {
    let Some(node) = nodes.iter_mut().find(|n| n["type"] == "controlnet") else {
        return Ok(());
    };
    // The control network is the sole employer. Its production weights refer to
    // these same three counts, so a partially staffed second pool is impossible.
    for (i, total) in counts(staff).into_iter().enumerate() {
        let jobs = &mut node["params"][JOBS[i]];
        if input(jobs, total, i)?.is_some_and(|n| n != total) {
            return Err(format!(
                "BUILDING_WORKFORCE: controlnet {} differs",
                TIERS[i]
            ));
        }
        *jobs = json!(total);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{behavior_nodes::parse_labor, plan::plan_from_schema};
    use super::*;
    #[test]
    fn production_plan_preserves_every_tier_through_mixed_mall_and_office() {
        for (allocation, jobs, expected_office) in [
            (json!({}), Value::Null, [101, 25, 0]),
            (json!({"w1":120}), json!(81), [120, 25, 0]),
            (json!({"w2":40}), json!(15), [186, 40, 0]),
            (json!({"w1":105,"w2":22}), json!(24), [105, 22, 0]),
        ] {
            let schema=json!({"$schema":"openscp.asset","schema_version":2,"id":"budget-test","kind":"building-asset",
                "reference":{"package":"source.package"},"scene":{"document":"asset.lot.json","authoredGround":true},
                "semantics":{"menu":{"title":"Building"},"labor":{"w1":201,"w2":50,"w3":0,"minWorkers":10},
                "behaviors":[{"id":"store","type":"commercial","params":{"commercialProfile":"ground-mall-mixed-v1",
                    "shoppersW1":60,"shoppersW2":60,"shoppersW3":60,"goods":750,"allocation":{"w1":jobs}}},
                    {"id":"work","type":"office","params":{"allocation":allocation}}]},
                "outputs":{"package":"test.package","mode":"full"}}).to_string();
            let p = plan_from_schema(&schema).unwrap().behavior_program.unwrap();
            let tier_jobs = |p: &super::super::behavior_nodes::ResolvedBehavior| {
                [0x0A79_17C5, 0x0A79_17C6, 0x0A79_17C7]
                    .map(|k| p.set_float_fields.get(&k).copied().unwrap_or_default() as i32)
            };
            let mut total = tier_jobs(&p);
            assert_eq!(p.units.len(), 4);
            for u in &p.units {
                let jobs = tier_jobs(&u.program);
                if u.id == "work" {
                    assert_eq!(jobs, expected_office);
                }
                for i in 0..3 {
                    total[i] += jobs[i];
                }
            }
            assert_eq!(total, [201, 50, 0]);
        }
    }

    #[test]
    fn rejects_overcommit_and_counts_hotel_and_network_jobs_only_once() {
        let base = parse_labor(Some(&json!({"w1":101,"w2":50,"w3":0,"minWorkers":21})))
            .unwrap()
            .unwrap();
        let mut nodes = [
            json!({"type":"commercial","params":{"allocation":{"w1":70}}}),
            json!({"type":"office","params":{"allocation":{"w1":32}}}),
        ];
        assert!(
            reserve_retail(Some(base), &mut nodes)
                .err()
                .unwrap()
                .contains("w1 exceeds")
        );
        let mut hotel = [json!({"type":"hotel","params":{}})];
        let host = reserve_hotel(Some(base), &nodes[1..], &mut hotel)
            .unwrap()
            .unwrap();
        let rooms = parse_labor(hotel[0].get("labor")).unwrap().unwrap();
        assert_eq!(counts(host), [32, 25, 0]);
        assert_eq!(counts(rooms), [69, 25, 0]);
        assert_eq!(host.min_workers + rooms.min_workers, 21);
        let mut network = [json!({"type":"controlnet","params":{}})];
        controlnet(base, &mut network).unwrap();
        assert_eq!(
            network[0]["params"],
            json!({"jobsW1":101,"jobsW2":50,"jobsW3":0})
        );
        network[0]["params"]["jobsW2"] = json!(55);
        assert!(controlnet(base, &mut network).is_err());
    }
}

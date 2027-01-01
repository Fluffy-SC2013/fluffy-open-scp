//! Defaults shown in the former LogicNodeCard / BehaviorLeafSheet.
//! Derive values for display only; overrides are written on explicit edits.
use super::{Locale, Value, json};

pub(super) const MIXED: &str = "ground-mall-mixed-v1";
const W2: &str = "ground-megatower-mall-w2-v1";
const SHOPPERS: [&str; 3] = ["shoppersW1", "shoppersW2", "shoppersW3"];
const GOODS: [&str; 3] = ["goodsW1", "goodsW2", "goodsW3"];
const SLOTS: [&str; 5] = [
    "residentWorkers",
    "residentShoppers",
    "residentChildren",
    "happinessInitial",
    "happinessCapacity",
];

fn retail(v: &Value) -> Value {
    let legacy = !v["shoppers"].is_null() && SHOPPERS.iter().all(|k| v[*k].is_null());
    let profile = v["commercialProfile"]
        .as_str()
        .unwrap_or(if legacy { W2 } else { MIXED });
    let (tier, quota, units) = match profile {
        MIXED => (None, 60, 750),
        W2 => (Some(1), 180, 750),
        "ground-commercial-w1-v1" => (Some(0), 10, 21),
        "ground-commercial-w2-v1" => (Some(1), 8, 18),
        "ground-commercial-w3-v1" => (Some(2), 7, 15),
        _ => return json!({}),
    };
    let medium = v["goods"].as_i64().unwrap_or(units);
    let mut out = json!({});
    for (i, key) in SHOPPERS.iter().enumerate() {
        out[*key] = json!(match tier {
            Some(t) if t == i => v["shoppers"].as_i64().unwrap_or(quota),
            Some(_) => 0,
            None => v[*key].as_i64().unwrap_or(quota),
        });
        let fallback = [
            medium.saturating_mul(2).min(100_000),
            medium,
            (medium / 2).max(1),
        ][i];
        out[GOODS[i]] = json!(v[GOODS[i]].as_i64().unwrap_or(fallback));
    }
    out
}
fn residential(v: &Value) -> Value {
    let (population, workers, children) = match v["residenceProfile"].as_str() {
        Some("ground-residence-w1-v1") => (60, 40, 15),
        Some("ground-residence-w1-d3-v1") => (600, 400, 100),
        Some("ground-residence-w2-v1") => (30, 20, 10),
        Some("ground-residence-w3-v1") => (10, 7, 4),
        _ => return json!({"population":1100}),
    };
    let size = v["population"]
        .as_i64()
        .unwrap_or(population)
        .clamp(1, 100_000);
    let scaled = |n| (n * size + population / 2) / population;
    let workers = scaled(workers);
    json!({"population":population,
        "residentWorkers":size.saturating_sub(v["residentShoppers"].as_i64().unwrap_or(size-workers)),
        "residentShoppers":size.saturating_sub(v["residentWorkers"].as_i64().unwrap_or(workers)),
        "residentChildren":scaled(children),
        "happinessInitial":size.min(v["happinessCapacity"].as_i64().unwrap_or(size*11)),
        "happinessCapacity":size*11})
}
pub(super) fn fallback(k: &str, v: &Value, info: &Value) -> Value {
    match k {
        "building-info" => {
            let jobs = super::tier_total(v).or_else(|| v["workers"].as_i64()).unwrap_or(0);
            json!({"openingMinimum":i32::from(jobs > 0),"schedule":[6,6,7,7,6,6,7,6]})
        }
        "education" => json!({"capacity":250}),
        "park" => json!({"residentCapacity":90,"childrenCapacity":80,"visitBudget":960}),
        "tourism" => {
            json!({"attraction":400,"shoppers":175,"quotaW1":100,"quotaW2":50,"quotaW3":25,"incomeW1":10,"incomeW2":10,"incomeW3":10})
        }
        "commercial" => retail(v),
        "residence" => residential(v),
        "office" => {
            let split = ["w1", "w2", "w3"].iter().all(|key| !info[*key].is_null());
            let amount = |key: &str| {
                if split {
                    info[key].as_i64().unwrap_or(0)
                } else if key == "w1" {
                    info["workers"].as_i64().unwrap_or(0)
                } else {
                    0
                }
            };
            json!({"allocation":{"w1":amount("w1"),"w2":amount("w2"),"w3":amount("w3")}})
        }
        "hotel" => {
            json!({"rooms":match v["wealth"].as_u64(){Some(1)=>76,Some(3)=>60,_=>68},"wealth":2})
        }
        "landvalue" if !v["landValueProfile"].is_null() => json!({"value":500,"value2":500}),
        "controlnet" => {
            json!({"jobsW1":25,"jobsW2":50,"jobsW3":100,"weightW1":1,"weightW2":2,"weightW3":4})
        }
        "casino" => {
            json!({"capacityW1":0,"capacityW2":100,"capacityW3":300,"incomeW1":14,"incomeW2":28,"incomeW3":56})
        }
        "fusion-power" => json!({"chargeCapacity":400000,"generationAmount":13334}),
        _ => json!({}),
    }
}
pub(super) fn patch(v: &mut Value, key: &str, value: &mut Value) {
    match v["type"].as_str() {
        Some("residence") => {
            if key == "residenceProfile" && *value != v[key] {
                for k in SLOTS {
                    if !v[k].is_null() {
                        v[k] = Value::Null
                    }
                }
            } else if key == "residentWorkers" {
                v["residentShoppers"] = Value::Null
            } else if key == "residentShoppers" {
                v["residentWorkers"] = Value::Null
            }
        }
        Some("commercial") if SHOPPERS.contains(&key) || GOODS.contains(&key) => {
            let derived = retail(v);
            if value.is_null() {
                *value = if GOODS.contains(&key) {
                    let mut base = v.clone();
                    base[key] = Value::Null;
                    retail(&base)[key].clone()
                } else {
                    json!(0)
                }
            }
            if let Some(m) = v.as_object_mut() {
                m.remove("shoppers");
                if let Value::Object(fields) = derived {
                    m.extend(fields)
                }
            }
            v["commercialProfile"] = json!(MIXED);
        }
        Some("tourism") if key != "templateInstance" && key != "tourismProfile" => {
            v["tourismProfile"] = json!("native-tourism-v1")
        }
        Some("park") if value.is_null() => *value = fallback("park", v, &Value::Null)[key].clone(),
        _ => {}
    }
}
pub(super) fn total(v: &Value, defaults: &Value, keys: &[&str]) -> i64 {
    keys.iter()
        .map(|k| {
            v[*k]
                .as_i64()
                .or_else(|| defaults[*k].as_i64())
                .unwrap_or(0)
        })
        .fold(0, i64::saturating_add)
}
pub(super) fn issue(k: &str, v: &Value, default: &Value, l: Locale) -> Option<&'static str> {
    let active = |key: &str| {
        v[key]
            .as_i64()
            .or_else(|| default[key].as_i64())
            .unwrap_or(0)
    };
    let issue = match k {
        "office" => {
            let mut sum = 0i64;
            for tier in ["w1", "w2", "w3"] {
                let budget = default["allocation"][tier].as_i64().unwrap_or(0);
                let jobs = v["allocation"][tier].as_i64().unwrap_or(budget);
                if jobs > budget || jobs < 0 {
                    return Some(l.t(
                        "岗位超过该收入档的用工预算。",
                        "Office jobs exceed the budget for this wealth tier.",
                    ));
                }
                sum = sum.saturating_add(jobs);
            }
            if (1..=100_000).contains(&sum) {
                return None;
            }
            l.t(
                "请在建筑信息中配置劳工。办公岗位总数须为 1 至 100,000。",
                "Set labor in building information. Total office jobs must be 1 to 100,000.",
            )
        }
        "commercial" if !(1..=100_000).contains(&total(default, default, &SHOPPERS)) => l.t(
            "购物者总数须为 1 至 100,000。",
            "Total shoppers must be 1 to 100,000.",
        ),
        "tourism" if total(v, default, &["quotaW1", "quotaW2", "quotaW3"]) == 0 => l.t(
            "至少保留一档观光名额。",
            "At least one tourism quota must be positive.",
        ),
        "casino" if total(v, default, &["capacityW1", "capacityW2", "capacityW3"]) == 0 => l.t(
            "至少保留一档博彩容量。",
            "At least one casino capacity must be positive.",
        ),
        "controlnet"
            if !(1..=3).any(|i| {
                active(&format!("jobsW{i}")) > 0 && active(&format!("weightW{i}")) > 0
            }) =>
        {
            l.t(
                "至少一档岗位和对应权重须同时为正数。",
                "At least one tier needs both a positive job count and weight.",
            )
        }
        "residence" if !default["residentWorkers"].is_null() => {
            let cap = active("population");
            if SLOTS[..3].iter().any(|k| !(0..=cap).contains(&active(k)))
                || active("residentWorkers").saturating_add(active("residentShoppers")) != cap
            {
                l.t(
                    "劳工与购物者总数须等于人口，儿童数不得超过人口。",
                    "Workers and shoppers must total the population. Children cannot exceed it.",
                )
            } else if active("happinessInitial") > active("happinessCapacity") {
                l.t(
                    "初始幸福度超过容量。",
                    "Initial happiness exceeds capacity.",
                )
            } else {
                return None;
            }
        }
        _ => return None,
    };
    Some(issue)
}

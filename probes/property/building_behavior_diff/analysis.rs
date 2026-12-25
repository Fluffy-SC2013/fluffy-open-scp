//! Candidate assembly and continuation analysis, with unresolved evidence retained.
use super::{aeb::Rule, store::*};
use sc_properties::{Kind, PropType, Value};
use serde::Serialize;
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Serialize)]
pub struct Request {
    pub id: u32,
    pub column: u32,
    pub excluded: bool,
    pub records: Vec<String>,
}
#[derive(Clone, Serialize)]
pub struct Building {
    pub tgi: String,
    pub owner: String,
    pub name: String,
    pub registry_name: String,
    pub menu_names: Vec<String>,
    pub roles: BTreeSet<String>,
    pub active_owners: BTreeSet<String>,
    pub dependency_reasons: Vec<Json>,
    pub payload_sha256: String,
    pub bundle_requests: Vec<Request>,
    pub excluded: BTreeSet<u32>,
    pub roots: BTreeSet<u32>,
    pub events: BTreeMap<u32, Vec<u32>>,
    pub sinks: Vec<Json>,
    pub reached: BTreeSet<u32>,
    pub rules_by_owner: BTreeMap<String, usize>,
    pub missing_rules: BTreeSet<u32>,
    pub missing_bundles: BTreeSet<u32>,
    pub table_diagnostics: Vec<Json>,
    pub declared_resources: BTreeSet<u32>,
    pub operation_resources: BTreeSet<u32>,
    pub property_resource_overrides: BTreeSet<u32>,
    pub handlers: BTreeSet<u32>,
    pub operation_signatures: BTreeSet<String>,
    pub parameter_bindings: Vec<Json>,
    pub protocol_entries: Vec<Json>,
    pub routes: Vec<Json>,
    pub behavior_classes: Vec<String>,
    pub new_family_evidence: Vec<String>,
    #[serde(skip)]
    pub fields: Fields,
}
fn active_groups(
    store: &Store,
    active: &BTreeSet<String>,
    hash: u32,
) -> Result<BTreeSet<u32>, String> {
    let mut groups = BTreeSet::new();
    for (&k, r) in &store.records {
        if active.contains(&r.owner) && matches!(k.1 & 0xffff, 0x0200 | 0x0201) {
            groups.extend(keys(&store.effective(k)?, hash).iter().map(|v| v.group));
        }
    }
    Ok(groups)
}
fn bundle_map(store: &Store, active: &BTreeSet<String>) -> Result<BTreeMap<u32, Vec<Tgi>>, String> {
    let groups = active_groups(store, active, 0x0A30A559)?;
    let mut out: BTreeMap<u32, Vec<Tgi>> = BTreeMap::new();
    for (&k, r) in &store.records {
        if active.contains(&r.owner) && groups.contains(&k.1) {
            out.entry(k.2).or_default().push(k);
        }
    }
    Ok(out)
}
/// GetPropertiesAsTable: anchor at first column's owner; no cross-owner zipping.
pub fn table(
    store: &Store,
    key: Tgi,
    spec: &[(u32, PropType, bool)],
) -> Result<Option<Vec<Vec<Option<Value>>>>, String> {
    let fields = store.effective(key)?;
    if !spec.iter().any(|(h, _, _)| fields.contains_key(h)) {
        return Ok(None);
    }
    let mut owner = None;
    let mut count = None;
    let mut cols = Vec::new();
    for &(h, ty, optional) in spec {
        let search = if let Some(k) = owner {
            store.effective(k)?
        } else {
            fields.clone()
        };
        let col = search
            .get(&h)
            .filter(|(_, o)| owner.is_none_or(|start| start == *o));
        let Some((p, origin)) = col else {
            if optional {
                cols.push(None);
                continue;
            }
            return Err(format!("TABLE_REQUIRED_OWNER:{h:08X}"));
        };
        if owner.is_none() {
            owner = Some(*origin)
        }
        if p.prop_type != ty {
            return Err(format!("TABLE_TYPE:{h:08X}"));
        }
        let Kind::Array(vs) = &p.kind else {
            return Err(format!("TABLE_ARRAY:{h:08X}"));
        };
        if count.is_some_and(|n| n != vs.len()) {
            return Err(format!("TABLE_LENGTH:{h:08X}"));
        }
        count = Some(vs.len());
        cols.push(Some(vs.clone()));
    }
    Ok(Some(
        (0..count.unwrap_or(0))
            .map(|i| {
                cols.iter()
                    .map(|c| c.as_ref().map(|v| v[i].clone()))
                    .collect()
            })
            .collect(),
    ))
}
pub fn analyze(
    store: &Store,
    key: Tgi,
    name: String,
    registry_name: String,
    menus: Vec<String>,
    roles: BTreeSet<String>,
) -> Result<Building, String> {
    let fields = store.effective(key)?;
    let record = &store.records[&key];
    let mut active = BTreeSet::from(["SimCity".into(), record.owner.clone()]);
    let mut dependency_reasons = Vec::new();
    let excluded: BTreeSet<_> = keys(&fields, 0x0A0209B2)
        .iter()
        .map(|k| k.instance)
        .collect();
    let requested: Vec<_> = [0x0A0209A2, 0x0A0209A3, 0x0A0209A4, 0x0A0209A5]
        .into_iter()
        .flat_map(|h| keys(&fields, h).into_iter().map(move |k| (h, k.instance)))
        .collect();
    // Only add a uniquely identified provider of an explicitly requested bundle.
    loop {
        let before = active.len();
        let map = bundle_map(store, &active)?;
        for &(_, id) in &requested {
            if excluded.contains(&id) || map.contains_key(&id) {
                continue;
            }
            let providers: BTreeSet<_> = store
                .records
                .iter()
                .filter(|(k, _)| k.1 & 0xffff == 0xC700 && k.2 == id)
                .map(|(_, r)| r.owner.clone())
                .collect();
            if providers.len() == 1 {
                let owner = providers.first().unwrap().clone();
                if active.insert(owner.clone()) {
                    dependency_reasons.push(json!({"bundle":id,"provider":owner}));
                }
            }
        }
        if active.len() == before {
            break;
        }
    }
    let map = bundle_map(store, &active)?;
    let mut requests = Vec::new();
    let mut missing_bundles = BTreeSet::new();
    let mut ordered = vec![key];
    for (column, id) in requested {
        let disabled = excluded.contains(&id);
        let candidates = if disabled {
            vec![]
        } else {
            map.get(&id).cloned().unwrap_or_default()
        };
        if !disabled && candidates.is_empty() {
            missing_bundles.insert(id);
        }
        ordered.extend(candidates.iter());
        requests.push(Request {
            id,
            column,
            excluded: disabled,
            records: candidates.into_iter().map(tgi).collect(),
        });
    }
    let mut roots = BTreeSet::new();
    let mut events: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut sinks = Vec::new();
    let mut declared_resources = BTreeSet::new();
    let mut table_diagnostics = Vec::new();
    for k in ordered {
        let f = store.effective(k)?;
        for h in [0x08080D58, 0x08080D59, 0x08080D5A] {
            roots.extend(keys(&f, h).iter().map(|r| r.instance));
        }
        for h in 0x08327D48..=0x08327D5C {
            let ids: Vec<_> = keys(&f, h).iter().map(|r| r.instance).collect();
            roots.extend(&ids);
            events.entry(h).or_default().extend(ids);
        }
        declared_resources.extend(keys(&f, 0x07E0AD23).iter().map(|r| r.instance));
        let spec = [
            (0x0A2725CE, PropType::Key, false),
            (0x0A2725CF, PropType::Key, true),
            (0x0AF38802, PropType::Key, true),
        ];
        match table(store, k, &spec) {
            Ok(Some(rows)) => {
                for row in rows {
                    let key_id = |i: usize| match row[i] {
                        Some(Value::Key(k)) => Some(k.instance),
                        _ => None,
                    };
                    if let Some(id) = key_id(1) {
                        if id != 0 {
                            roots.insert(id);
                        }
                    }
                    sinks.push(json!({"bundle":tgi(k),"sink":key_id(0),"rule":key_id(1),"key_resource":key_id(2)}));
                }
            }
            Ok(None) => {}
            Err(error) => {
                table_diagnostics.push(json!({"bundle":tgi(k),"table":"sinks","error":error}))
            }
        }
        for (name, spec) in [
            (
                "bins",
                vec![
                    (0x07E0AD23, PropType::Key, false),
                    (0x07E0AD24, PropType::Int32, false),
                    (0x08635E12, PropType::Int32, true),
                ],
            ),
            (
                "capacity",
                vec![
                    (0x0A6FE749, PropType::Key, false),
                    (0x0A6FE74A, PropType::UInt32, false),
                    (0x0A6FE74D, PropType::Float, true),
                ],
            ),
            (
                "amount",
                vec![
                    (0x0A6FE74B, PropType::Key, false),
                    (0x0A6FE74C, PropType::UInt32, false),
                    (0x0A6FE74E, PropType::Float, true),
                    (0x0AE26420, PropType::Bool, true),
                ],
            ),
        ] {
            if let Err(error) = table(store, k, &spec) {
                table_diagnostics.push(json!({"bundle":tgi(k),"table":name,"error":error}));
            }
        }
    }
    roots.remove(&0);
    let mut todo: Vec<_> = roots.iter().copied().collect();
    let mut reached = BTreeSet::new();
    let mut missing_rules = BTreeSet::new();
    let mut rules_by_owner = BTreeMap::new();
    let mut resources = BTreeSet::new();
    let mut overrides = BTreeSet::new();
    let mut handlers = BTreeSet::new();
    let mut signatures = BTreeSet::new();
    let mut bindings = Vec::new();
    let mut transports = BTreeSet::new();
    let mut destinations = BTreeSet::new();
    let mut routes = Vec::new();
    while let Some(id) = todo.pop() {
        if !reached.insert(id) {
            continue;
        }
        let Some((owner, r)) = store.rule(id, &active)? else {
            missing_rules.insert(id);
            continue;
        };
        *rules_by_owner.entry(owner.to_string()).or_insert(0) += 1;
        for next in [r.raw[19], r.raw[23]] {
            if next != 0 {
                todo.push(next)
            }
        }
        resources.extend(r.operations.iter().map(|o| o.resource));
        resources.extend(&r.from_bin_resources);
        if r.raw[35] != 0 {
            handlers.insert(r.raw[35]);
        }
        signatures.insert(r.operation_signature.clone());
        if r.raw[34] != 0 {
            transports.insert(r.raw[34]);
        }
        let plan = super::routing::destination_plan(&r.transport_ops);
        destinations.extend(
            plan.iter()
                .filter(|p| p.action == "sink_candidate" && p.id != 0)
                .map(|p| p.id),
        );
        if !plan.is_empty() {
            routes.push(json!({"rule":id,"owner":owner,"transport":r.raw[34],"handler":r.raw[35],"raw_destination_plan":plan,"specialized":false}));
        }
        for op in &r.properties {
            let prop = fields.get(&op.property);
            if matches!(op.operation, 11..=14) {
                if let Some((p, _)) = prop {
                    overrides.extend(p.keys().map(|k| k.instance));
                }
            }
            if op.operation == 27 {
                if let Some((p, _)) = prop {
                    destinations.extend(p.keys().map(|k| k.instance));
                }
            }
            if op.operation == 29 {
                if let Some((p, _)) = prop {
                    transports.extend(p.keys().map(|k| k.instance));
                }
            }
            bindings.push(json!({"rule":id,"rule_owner":owner,"op":op,"property_name":registry_name_for(op.property),
                "value":prop.map(|(p,_)|p),"owner":prop.map(|(_,k)|tgi(*k)),"missing_preserves_default":prop.is_none()}));
        }
    }
    let mut sink_ids: BTreeSet<_> = sinks
        .iter()
        .filter_map(|s| s["sink"].as_u64().map(|v| v as u32))
        .collect();
    sink_ids.extend(destinations);
    let mut protocol_entries = Vec::new();
    let sink_groups = active_groups(store, &active, 0x0A30A557)?;
    let transport_groups = active_groups(store, &active, 0x0A30A558)?;
    for (kind, groups, ids) in [
        ("sink", &sink_groups, &sink_ids),
        ("transport", &transport_groups, &transports),
    ] {
        for &id in ids {
            let entries: Vec<_> = store
                .records
                .iter()
                .filter(|(k, r)| groups.contains(&k.1) && k.2 == id && active.contains(&r.owner))
                .collect();
            let ambiguous = entries.len() > 1;
            if entries.is_empty() {
                protocol_entries.push(json!({"kind":kind,"id":id,"unresolved":true}));
            }
            for (&k, rec) in entries {
                let f = store.effective(k)?;
                let hs: Vec<_> = keys(
                    &f,
                    if kind == "sink" {
                        0x0C7CB094
                    } else {
                        0x0A31A734
                    },
                )
                .iter()
                .map(|k| k.instance)
                .collect();
                handlers.extend(&hs);
                protocol_entries.push(json!({"kind":kind,"id":id,"tgi":tgi(k),"owner":rec.owner,"sha256":rec.sha256,"handlers":hs,
                    "key_resources":keys(&f,0x0A810F28).iter().map(|k|k.instance).collect::<Vec<_>>(),"auto_deliver":f.get(&0x0ADDB13F).map(|(p,_)|p),"ambiguous":ambiguous}));
            }
        }
    }
    Ok(Building {
        tgi: tgi(key),
        owner: record.owner.clone(),
        name,
        registry_name,
        menu_names: menus,
        roles,
        active_owners: active,
        dependency_reasons,
        payload_sha256: record.sha256.clone(),
        bundle_requests: requests,
        excluded,
        roots,
        events,
        sinks,
        reached,
        rules_by_owner,
        missing_rules,
        missing_bundles,
        table_diagnostics,
        declared_resources,
        operation_resources: resources,
        property_resource_overrides: overrides,
        handlers,
        operation_signatures: signatures,
        parameter_bindings: bindings,
        protocol_entries,
        routes,
        behavior_classes: vec![],
        new_family_evidence: vec![],
        fields,
    })
}
fn registry_name_for(id: u32) -> String {
    format!("{id:08X}")
}
pub fn classify(b: &mut Building) {
    b.behavior_classes = vec!["existing_behavior_reuse".into()];
    let text = format!("{} {} {}", b.name, b.registry_name, b.menu_names.join(" ")).to_lowercase();
    // User-defined mechanism families, NOT a DLC/date-based classifier.
    if text.contains("controlnet") || text.contains("academy") || text.contains("omega") {
        b.new_family_evidence
            .push("localized_or_registry_name_matches_user_defined_new_family".into());
    }
    if b.operation_resources.contains(&0x5737C2E4)
        || b.operation_resources.contains(&0xFCAB1E3F)
        || b.property_resource_overrides.contains(&0x5737C2E4)
    {
        b.new_family_evidence
            .push("AcademySkill_or_AcademySkillGenerated_rule_resource".into());
    }
    if b.tgi.ends_with(":071D31E5") {
        b.new_family_evidence
            .push("documented_OmegaCo_unit_anchor".into());
    }
    if !b.new_family_evidence.is_empty() {
        b.behavior_classes.push("new_behavior_extension".into());
    }
}
pub fn active_bundles(b: &Building) -> BTreeSet<u32> {
    b.bundle_requests
        .iter()
        .filter(|r| !r.excluded)
        .map(|r| r.id)
        .collect()
}
pub fn overlap(a: &BTreeSet<u32>, b: &BTreeSet<u32>) -> f64 {
    let union = a.union(b).count();
    if union == 0 {
        0.0
    } else {
        a.intersection(b).count() as f64 / union as f64
    }
}
pub fn difference(a: &Building, b: &Building, registry: &sc_registry::Registry) -> Json {
    let ab = active_bundles(a);
    let bb = active_bundles(b);
    let ids: BTreeSet<_> = a.fields.keys().chain(b.fields.keys()).copied().collect();
    let changes:Vec<_>=ids.into_iter().filter_map(|h|{
        let left=a.fields.get(&h);let right=b.fields.get(&h);
        if left.map(|(p,_)|p)==right.map(|(p,_)|p){return None}
        Some(json!({"property":format!("{h:08X}"),"name":registry.property_name(h),"left":left.map(|(p,_)|p),"right":right.map(|(p,_)|p),"left_owner":left.map(|(_,k)|tgi(*k)),"right_owner":right.map(|(_,k)|tgi(*k))}))
    }).collect();
    json!({"left":a.tgi,"left_name":a.name,"right":b.tgi,"right_name":b.name,
        "bundle_jaccard":overlap(&ab,&bb),"shared_bundles":ab.intersection(&bb).collect::<Vec<_>>(),"removed_bundles":ab.difference(&bb).collect::<Vec<_>>(),"added_bundles":bb.difference(&ab).collect::<Vec<_>>(),
        "shared_rules":a.reached.intersection(&b.reached).collect::<Vec<_>>(),"removed_rules":a.reached.difference(&b.reached).collect::<Vec<_>>(),"added_rules":b.reached.difference(&a.reached).collect::<Vec<_>>(),
        "shared_resource_operations_signatures":a.operation_signatures.intersection(&b.operation_signatures).count(),
        "added_operation_resources":b.operation_resources.difference(&a.operation_resources).collect::<Vec<_>>(),"removed_operation_resources":a.operation_resources.difference(&b.operation_resources).collect::<Vec<_>>(),
        "added_handlers":b.handlers.difference(&a.handlers).collect::<Vec<_>>(),"removed_handlers":a.handlers.difference(&b.handlers).collect::<Vec<_>>(),
        "event_sequences_equal":a.events==b.events,"sinks_equal":a.sinks==b.sinks,"property_changes":changes})
}
pub fn base_vocabulary(
    rules: &BTreeMap<u32, Rule>,
) -> (BTreeSet<u32>, BTreeSet<u32>, BTreeSet<String>) {
    let resources = rules
        .values()
        .flat_map(|r| {
            r.operations
                .iter()
                .map(|o| o.resource)
                .chain(r.from_bin_resources.iter().copied())
        })
        .collect();
    let handlers = rules
        .values()
        .filter_map(|r| (r.raw[35] != 0).then_some(r.raw[35]))
        .collect();
    (
        resources,
        handlers,
        rules
            .values()
            .map(|r| r.operation_signature.clone())
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_and_empty_sets_do_not_look_identical() {
        assert_eq!(overlap(&BTreeSet::new(), &BTreeSet::new()), 0.0);
        assert_eq!(
            overlap(&BTreeSet::from([1, 2]), &BTreeSet::from([2, 3])),
            1.0 / 3.0
        )
    }
}

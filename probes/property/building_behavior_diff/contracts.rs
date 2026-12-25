//! Structural addon-route-to-mounted-receiver candidates; no runtime reachability claim.
use super::{aeb, analysis::Building, store::*};
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::Path,
};

fn route_origins(store: &Store, b: &Building) -> Result<BTreeMap<u32, Vec<Json>>, String> {
    let parse = |s: &str| -> Result<Tgi, String> {
        let v: Vec<_> = s
            .split(':')
            .map(|v| u32::from_str_radix(v, 16))
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        if v.len() != 3 {
            return Err("ORIGIN_TGI".into());
        }
        Ok((v[0], v[1], v[2]))
    };
    let mut bundles = BTreeSet::from([parse(&b.tgi)?]);
    for r in &b.bundle_requests {
        for key in &r.records {
            bundles.insert(parse(key)?);
        }
    }
    let wanted: BTreeSet<u32> = b
        .routes
        .iter()
        .filter_map(|r| r["rule"].as_u64().map(|v| v as u32))
        .collect();
    let mut out: BTreeMap<u32, Vec<Json>> = BTreeMap::new();
    for bundle in bundles {
        let f = store.effective(bundle)?;
        let mut seeds: BTreeMap<u32, (u32, String)> = BTreeMap::new();
        for column in [0x08080D58, 0x08080D59, 0x08080D5A]
            .into_iter()
            .chain(0x08327D48..=0x08327D5C)
        {
            for k in keys(&f, column) {
                if k.instance != 0 {
                    seeds
                        .entry(k.instance)
                        .or_insert((column, tgi(f[&column].1)));
                }
            }
        }
        let spec = [
            (0x0A2725CE, sc_properties::PropType::Key, false),
            (0x0A2725CF, sc_properties::PropType::Key, true),
            (0x0AF38802, sc_properties::PropType::Key, true),
        ];
        if let Ok(Some(rows)) = super::analysis::table(store, bundle, &spec) {
            for row in rows {
                if let Some(sc_properties::Value::Key(k)) = row[1] {
                    if k.instance != 0 {
                        seeds
                            .entry(k.instance)
                            .or_insert((0x0A2725CF, tgi(f[&0x0A2725CF].1)));
                    }
                }
            }
        }
        let mut previous: BTreeMap<u32, Option<u32>> = seeds.keys().map(|id| (*id, None)).collect();
        let mut todo: VecDeque<_> = seeds.keys().copied().collect();
        while let Some(id) = todo.pop_front() {
            let Some((_, r)) = store.rule(id, &b.active_owners)? else {
                continue;
            };
            for next in [r.raw[19], r.raw[23]] {
                if next != 0 && !previous.contains_key(&next) {
                    previous.insert(next, Some(id));
                    todo.push_back(next);
                }
            }
        }
        for &id in wanted.intersection(&previous.keys().copied().collect()) {
            let mut path = vec![id];
            let mut cursor = id;
            while let Some(Some(parent)) = previous.get(&cursor) {
                cursor = *parent;
                path.push(cursor);
            }
            path.reverse();
            let (column, owner) = &seeds[&cursor];
            out.entry(id).or_default().push(json!({"bundle":tgi(bundle),"entry_column":column,"property_owner":owner,"entry_rule":cursor,"success_fail_path":path}));
        }
    }
    Ok(out)
}

pub fn delivery_candidates(
    store: &Store,
    rows: &[Building],
    selected: &BTreeSet<String>,
) -> Result<Json, String> {
    let mut receivers: BTreeMap<u32, Vec<(&Building, &Json)>> = BTreeMap::new();
    for b in rows {
        for s in &b.sinks {
            if let Some(id) = s["sink"].as_u64() {
                receivers.entry(id as u32).or_default().push((b, s));
            }
        }
    }
    let mut sources = Vec::new();
    for b in rows
        .iter()
        .filter(|b| !b.new_family_evidence.is_empty() || selected.contains(&b.tgi))
    {
        let origins = route_origins(store, b)?;
        let mut links = Vec::new();
        let mut omitted_base_routes = 0;
        for route in &b.routes {
            let id = route["rule"].as_u64().unwrap() as u32;
            let Some((owner, rule)) = store.rule(id, &b.active_owners)? else {
                continue;
            };
            if owner == "SimCity" {
                omitted_base_routes += 1;
                continue;
            }
            let mut source_handlers = BTreeSet::new();
            if rule.raw[35] != 0 {
                source_handlers.insert(rule.raw[35]);
            }
            for e in b.protocol_entries.iter().filter(|_| rule.raw[35] == 0) {
                if e["kind"] == "transport" && e["id"] == rule.raw[34] {
                    if let Some(hs) = e["handlers"].as_array() {
                        source_handlers
                            .extend(hs.iter().filter_map(|h| h.as_u64().map(|v| v as u32)));
                    }
                }
            }
            let mut destinations = Vec::new();
            for op in route["raw_destination_plan"].as_array().unwrap() {
                if op["action"] != "sink_candidate" {
                    continue;
                }
                let sink = op["id"].as_u64().unwrap() as u32;
                let mut targets = Vec::new();
                for &(receiver, mount) in receivers.get(&sink).map(Vec::as_slice).unwrap_or(&[]) {
                    if !b.active_owners.contains(&receiver.owner) {
                        continue;
                    }
                    let root = mount["rule"].as_u64().map(|n| n as u32);
                    let receive_rule=match root{Some(id)=>store.rule(id,&receiver.active_owners)?.map(|(o,r)|json!({"id":id,"owner":o,"resource_operations":r.operations,"from_bin_ops":r.from_bin_ops,"property_ops":r.properties})),None=>None};
                    let defs: Vec<_> = receiver
                        .protocol_entries
                        .iter()
                        .filter(|e| e["kind"] == "sink" && e["id"] == sink)
                        .collect();
                    let allowed: BTreeSet<u32> = defs
                        .iter()
                        .flat_map(|e| e["handlers"].as_array().into_iter().flatten())
                        .filter_map(|v| v.as_u64().map(|n| n as u32))
                        .collect();
                    targets.push(json!({"unit":receiver.tgi,"name":receiver.name,"mount":mount,"sink_definitions":defs,"receiver_rule":receive_rule,
                        "handler_intersection":source_handlers.intersection(&allowed).collect::<Vec<_>>(),
                        "handler_check":if source_handlers.is_empty()||allowed.is_empty(){"unknown"}else if source_handlers.is_disjoint(&allowed){"no_overlap"}else{"overlap_only_not_runtime_eligibility"}}));
                }
                destinations.push(json!({"operation":op,"mounted_receiver_candidates":targets}));
            }
            links.push(json!({"route":route,"mount_origins":origins.get(&id),"sender_resource_operations":rule.operations,"sender_from_bin_ops":rule.from_bin_ops,"sender_property_ops":rule.properties,"source_handler_candidates":source_handlers,"destinations":destinations}));
        }
        sources.push(json!({"unit":b.tgi,"name":b.name,"active_owners":b.active_owners,"omitted_base_library_routes":omitted_base_routes,"addon_route_candidates":links}));
    }
    Ok(
        json!({"schema":"openscp.delivery-candidates/1","scope":"addon rule routes for new-family or selected units; full mounted receiver inventory",
        "limits":["Raw destination plans and raw resource ops; property specialization is not fully evaluated.","Base-library routes are counted but omitted; this is not a full transaction graph.","Handler overlap does not prove flags, capacity, coverage, activation, target choice or successful delivery.","Destination lifetime values retain engine units, not wall-clock seconds.","Receiver discovery is bounded by the probe cohort and static base+owner/dependency scenario."],"sources":sources}),
    )
}

pub fn historical_gaps(
    dir: &Path,
    rule_ids: &BTreeSet<u32>,
    sink_ids: &BTreeSet<u32>,
) -> Result<Json, String> {
    if rule_ids.is_empty() && sink_ids.is_empty() {
        return Ok(json!({"status":"no_gaps"}));
    }
    let mut paths = Vec::new();
    for e in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let p = e.map_err(|e| e.to_string())?.path();
        if p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.contains("-Scripts_") && n.ends_with(".package"))
        {
            paths.push(p);
        }
    }
    paths.sort();
    let mut examined = Vec::new();
    let mut matches = Vec::new();
    let mut errors = Vec::new();
    for path in paths {
        let pkg = match dbpf::Package::open(&path) {
            Ok(p) => p,
            Err(e) => {
                errors.push(json!({"path":path,"error":e.to_string()}));
                continue;
            }
        };
        let mut aebs = Vec::new();
        for e in pkg.entries() {
            if e.id.type_id == 0x08068AEB {
                let bytes = match pkg.read(e) {
                    Ok(v) => v,
                    Err(err) => {
                        errors.push(
                            json!({"path":path,"tgi":e.id.to_string(),"error":err.to_string()}),
                        );
                        continue;
                    }
                };
                match aeb::parse(&bytes) {
                    Ok(lib) => {
                        let found: Vec<_> = rule_ids
                            .iter()
                            .filter(|id| lib.rules.contains_key(id))
                            .copied()
                            .collect();
                        if !found.is_empty() {
                            matches.push(json!({"path":path,"tgi":e.id.to_string(),"domain":"UnitRule","rule_ids":found}));
                        }
                        aebs.push(json!({"tgi":e.id.to_string(),"sha256":sha(&bytes),"unit_count":lib.unit_count,"exact":true}));
                    }
                    Err(error) => match aeb::legacy_unit_ids(&bytes){
                        Ok((ids,end))=>{
                            let found:Vec<_>=rule_ids.intersection(&ids).copied().collect();
                            if !found.is_empty(){matches.push(json!({"path":path,"tgi":e.id.to_string(),"domain":"legacy_UnitRule_prefix","rule_ids":found}));}
                            aebs.push(json!({"tgi":e.id.to_string(),"sha256":sha(&bytes),"unit_count":ids.len(),"unit_prefix_end":end,"exact":false,"mode":"legacy_4_2_13_unit_prefix_only"}));
                        }
                        Err(legacy_error)=>errors.push(json!({"path":path,"tgi":e.id.to_string(),"error":error,"legacy_error":legacy_error})),
                    },
                }
            } else if e.id.type_id == PROP && sink_ids.contains(&e.id.instance) {
                matches.push(json!({"path":path,"tgi":e.id.to_string(),"domain":"property_instance_candidate_not_yet_registered_sink"}));
            }
        }
        examined.push(json!({"path":path,"sha256":file_sha(&path)?,"aebs":aebs}));
    }
    Ok(
        json!({"target_rule_ids":rule_ids,"target_sink_ids":sink_ids,"examined":examined,"matches":matches,"errors":errors,
        "limit":"Historical presence does not prove it belongs in the selected version or is active; unsupported versions remain explicit errors."}),
    )
}

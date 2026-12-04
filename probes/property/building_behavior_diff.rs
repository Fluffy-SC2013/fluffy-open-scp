//! Read-only automatic building behavior census and pairwise diff from DBPF/AEB.
//! cargo run -p probes --example building_behavior_diff -- --data-dir <SimCityData>
//!   --scripts-dir <EcoGame> --out <tmp/output> [--left <T:G:I>] [--right <T:G:I>]
//! --package OWNER=PATH (repeat) replaces automatic package discovery for fixtures.
//! --locale <Data.package> --registry <s3db> --lang zh-CN|en-US
//! --pair LEFT=RIGHT (repeat) writes requested-comparisons.json in one scan.
//! Does not deploy, launch SimCity, modify packages, or claim runtime acceptance.
#[path = "building_behavior_diff/aeb.rs"]
mod aeb;
#[path = "building_behavior_diff/analysis.rs"]
mod analysis;
#[path = "building_behavior_diff/contracts.rs"]
mod contracts;
#[path = "building_behavior_diff/routing.rs"]
mod routing;
#[path = "building_behavior_diff/store.rs"]
mod store;
#[cfg(test)]
#[path = "building_behavior_diff/tests.rs"]
mod tests;
use analysis::*;
use sc_properties::Locale;
use sc_registry::Registry;
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};
use store::*;

fn tr<'a>(zh: bool, cn: &'a str, en: &'a str) -> &'a str {
    if zh { cn } else { en }
}
struct Args {
    data: PathBuf,
    scripts: PathBuf,
    out: PathBuf,
    registry: PathBuf,
    locale: Option<PathBuf>,
    packages: Vec<(String, PathBuf)>,
    left: Option<String>,
    right: Option<String>,
    pairs: Vec<(String, String)>,
    zh: bool,
}
fn args() -> Result<Args, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let install = PathBuf::from("D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow");
    let mut a = Args {
        data: install.join("SimCityData"),
        scripts: install.join("SimCityUserData/EcoGame"),
        out: root.join("tmp/building-behavior-diff"),
        registry: root.join("src-tauri/resources/database_main.s3db"),
        locale: None,
        packages: vec![],
        left: None,
        right: None,
        pairs: vec![],
        zh: true,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        if flag == "--help" {
            println!(
                "建筑行为差分 / Building behavior diff\n--data-dir DIR --scripts-dir DIR --out DIR\n--package OWNER=PATH (repeat; explicit inputs)\n--locale FILE --registry FILE --left T:G:I --right T:G:I\n--pair LEFT=RIGHT (repeat) --lang zh-CN|en-US\n只读，输出静态候选证据 / Read only; static candidate evidence"
            );
            std::process::exit(0)
        }
        let v = it
            .next()
            .ok_or_else(|| format!("CLI_MISSING_VALUE:{flag}"))?;
        match flag.as_str() {
            "--data-dir" => a.data = v.into(),
            "--scripts-dir" => a.scripts = v.into(),
            "--out" => a.out = v.into(),
            "--registry" => a.registry = v.into(),
            "--locale" => a.locale = Some(v.into()),
            "--left" => a.left = Some(v),
            "--right" => a.right = Some(v),
            "--pair" => {
                let (l, r) = v.split_once('=').ok_or("CLI_PAIR_LEFT_RIGHT")?;
                a.pairs.push((l.into(), r.into()));
            }
            "--lang" => match v.as_str() {
                "zh-CN" => a.zh = true,
                "en-US" => a.zh = false,
                _ => return Err("CLI_LANGUAGE".into()),
            },
            "--package" => {
                let (owner, path) = v.split_once('=').ok_or("CLI_PACKAGE_OWNER_PATH")?;
                a.packages.push((owner.into(), path.into()));
            }
            _ => return Err(format!("CLI_UNKNOWN_FLAG:{flag}")),
        }
    }
    if a.left.is_some() != a.right.is_some() {
        return Err("CLI_BOTH_LEFT_AND_RIGHT_REQUIRED".into());
    }
    Ok(a)
}
fn write(path: &Path, value: &impl serde::Serialize) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    serde_json::to_writer(std::io::BufWriter::new(f), value).map_err(|e| e.to_string())
}
fn load_locale(path: &Path) -> Result<Locale, String> {
    let pkg = dbpf::Package::open(path).map_err(|e| e.to_string())?;
    let mut resources = vec![];
    for e in pkg.entries() {
        if e.id.type_id == 0x0A98EAF0 {
            resources.push((
                e.id.instance,
                pkg.read(e).map_err(|e| e.to_string())?.to_vec(),
            ));
        }
    }
    Locale::from_resources(resources)
}
fn unit_groups(store: &Store) -> Result<BTreeSet<u32>, String> {
    let mut groups = BTreeSet::new();
    for (&k, _) in &store.records {
        if matches!(k.1 & 0xffff, 0x0200 | 0x0201) {
            groups.extend(
                keys(&store.effective(k)?, 0x07E0AC00)
                    .iter()
                    .map(|k| k.group),
            );
        }
    }
    Ok(groups)
}
fn resolve_unit(
    store: &Store,
    groups: &BTreeSet<u32>,
    id: u32,
    owner: &str,
) -> Result<Tgi, String> {
    let all: Vec<_> = store
        .records
        .keys()
        .copied()
        .filter(|k| groups.contains(&k.1) && k.2 == id)
        .collect();
    let own: Vec<_> = all
        .iter()
        .copied()
        .filter(|k| store.records[k].owner == owner)
        .collect();
    if own.len() == 1 {
        return Ok(own[0]);
    }
    if all.len() == 1 {
        return Ok(all[0]);
    }
    Err(format!("UNIT_ID_UNRESOLVED_OR_AMBIGUOUS:{id:08X}:{all:?}"))
}
type Roles = BTreeMap<Tgi, BTreeSet<String>>;
fn discover(
    store: &Store,
    reg: &Registry,
    locale: &Locale,
) -> Result<(Roles, BTreeMap<Tgi, Vec<String>>, Vec<Json>, Vec<Json>), String> {
    let groups = unit_groups(store)?;
    let mut roles: Roles = BTreeMap::new();
    let mut menus: BTreeMap<Tgi, Vec<String>> = BTreeMap::new();
    let mut graphics = Vec::new();
    let mut errors = Vec::new();
    for (&k, r) in &store.records {
        if groups.contains(&k.1) {
            match store.effective(k) {
                Ok(f) => {
                    if keys(&f, 0x08E17ED7).iter().any(|k| k.instance != 0) {
                        roles
                            .entry(k)
                            .or_default()
                            .insert("registered_unit_with_lot".into());
                    }
                }
                Err(e) => errors.push(json!({"phase":"unit_inheritance","tgi":tgi(k),"error":e})),
            }
        }
        if k.1 == 0x09878A01 || k.1 & 0xffff == 0xC900 {
            let f = match store.effective(k) {
                Ok(f) => f,
                Err(e) => {
                    errors.push(json!({"phase":"menu_inheritance","tgi":tgi(k),"error":e}));
                    continue;
                }
            };
            for reference in keys(&f, 0x0975695F) {
                if reference.instance == 0 {
                    continue;
                }
                match resolve_unit(store, &groups, reference.instance, &r.owner) {
                    Ok(unit) => {
                        roles
                            .entry(unit)
                            .or_default()
                            .insert("menu_linked_unit".into());
                        menus
                            .entry(unit)
                            .or_default()
                            .push(store.label(k, &f, reg, locale));
                    }
                    Err(error) => {
                        errors.push(json!({"phase":"menu_unit","menu":tgi(k),"error":error}))
                    }
                }
            }
        }
        let name = reg.instance_name(k.2);
        let upper = name.to_uppercase();
        if matches!(k.1, 0x41E1C000 | 0x42E1C000 | 0x43E1C000)
            && upper.contains("_GEN_W")
            && upper.ends_with("_N")
        {
            let mut cursor = k;
            let mut chain = Vec::new();
            let mut matched = None;
            let mut seen = BTreeSet::new();
            while seen.insert(cursor) {
                chain.push(tgi(cursor));
                let parallel = (PROP, 0x48E0C000, cursor.2);
                if cursor.1 == 0x40E1C000 && store.records.contains_key(&parallel) {
                    matched = Some(parallel);
                    break;
                }
                let Some(next) = store
                    .records
                    .get(&cursor)
                    .and_then(|r| r.file.get(0x00B2CCCB))
                    .and_then(|p| p.keys().next())
                else {
                    break;
                };
                cursor = reference(next, cursor.1);
            }
            if let Some(unit) = matched {
                let f = store.effective(unit)?;
                let lot = keys(&f, 0x08E17ED7)
                    .first()
                    .map(|k| reference(k, 0x40E1C000));
                let valid = lot.is_some_and(|k| chain.contains(&tgi(k)));
                roles
                    .entry(unit)
                    .or_default()
                    .insert("normal_rci_template".into());
                graphics.push(json!({"graphics":tgi(k),"name":name,"template":tgi(unit),"lot_in_graphics_chain":valid}));
            } else {
                errors.push(json!({"phase":"graphics_template","graphics":tgi(k),"name":name}));
            }
        }
    }
    // Preserve internal units explicitly named by the native secondary-unit column.
    loop {
        let before = roles.len();
        let units: Vec<_> = roles.keys().copied().collect();
        for k in units {
            let f = match store.effective(k) {
                Ok(f) => f,
                Err(_) => continue,
            };
            for secondary in keys(&f, 0x07E0AD0A) {
                if secondary.instance == 0 {
                    continue;
                }
                match resolve_unit(store, &groups, secondary.instance, &store.records[&k].owner) {
                    Ok(child) => {
                        roles
                            .entry(child)
                            .or_default()
                            .insert("secondary_unit".into());
                    }
                    Err(error) => {
                        errors.push(json!({"phase":"secondary_unit","host":tgi(k),"error":error}))
                    }
                }
            }
        }
        if roles.len() == before {
            break;
        }
    }
    Ok((roles, menus, graphics, errors))
}
fn select<'a>(rows: &'a [Building], query: &str) -> Result<&'a Building, String> {
    let q = query.trim_start_matches("0x").to_uppercase();
    let found: Vec<_> = rows
        .iter()
        .filter(|b| b.tgi == q || b.tgi.ends_with(&format!(":{q}")))
        .collect();
    if found.len() != 1 {
        return Err(format!(
            "SELECTOR_EXPECTS_ONE_MATCH:{query}:{}",
            found.len()
        ));
    }
    Ok(found[0])
}
fn focus(b: &Building) -> bool {
    b.roles.iter().any(|r| {
        matches!(
            r.as_str(),
            "menu_linked_unit" | "normal_rci_template" | "secondary_unit"
        )
    })
}
fn report(a: &Args) -> Result<(), String> {
    let mut store = Store::default();
    let reg = Registry::open(&a.registry).map_err(|e| e.to_string())?;
    let packages = if a.packages.is_empty() {
        let mut p = vec![];
        for name in [
            "SimCity_Game.package",
            "SimCity_Graphics.package",
            "SimCity_DLC0.package",
            "SimCityDataEP1.package",
        ] {
            p.push(("AssetPackage".into(), a.data.join(name)));
        }
        p.extend(latest_scripts(&a.scripts)?);
        p
    } else {
        a.packages.clone()
    };
    for (owner, path) in packages {
        eprintln!("{} {}", tr(a.zh, "读取", "Reading"), path.display());
        store.load(&owner, &path)?;
    }
    if !store.rules.contains_key("SimCity") {
        return Err("BASE_SCRIPTS_REQUIRED_OWNER_SimCity".into());
    }
    let locale_path = a.locale.clone().or_else(|| {
        a.packages
            .is_empty()
            .then(|| a.data.join("Locale/en-us/Data.package"))
    });
    let locale = match &locale_path {
        Some(p) => load_locale(p)?,
        None => Locale::default(),
    };
    let (roles, menus, graphics, mut errors) = discover(&store, &reg, &locale)?;
    let mut buildings = vec![];
    for (k, roles) in roles {
        let f = match store.effective(k) {
            Ok(f) => f,
            Err(error) => {
                errors.push(json!({"phase":"building","tgi":tgi(k),"error":error}));
                continue;
            }
        };
        let menu_names = menus.get(&k).cloned().unwrap_or_default();
        let mut name = store.label(k, &f, &reg, &locale);
        if name.starts_with("0x") || name.eq_ignore_ascii_case(&format!("{:08X}", k.2)) {
            if let Some(n) = menu_names.first() {
                name = n.clone()
            }
        }
        match analyze(&store, k, name, reg.instance_name(k.2), menu_names, roles) {
            Ok(mut b) => {
                classify(&mut b);
                buildings.push(b)
            }
            Err(error) => errors.push(json!({"phase":"assembly","tgi":tgi(k),"error":error})),
        }
    }
    let base_rows: Vec<_> = buildings
        .iter()
        .filter(|b| b.owner == "SimCity" && focus(b))
        .collect();
    let base_bundles: Vec<_> = base_rows.iter().map(|r| active_bundles(r)).collect();
    let (base_resources, mut base_handlers, base_shapes) = base_vocabulary(&store.rules["SimCity"]);
    for (&k, r) in &store.records {
        if r.owner == "SimCity" && matches!(k.1 & 0xffff, 0xC500 | 0xC600) {
            let f = store.effective(k)?;
            for h in [0x0C7CB094, 0x0A31A734] {
                base_handlers.extend(keys(&f, h).iter().map(|k| k.instance));
            }
        }
    }
    let mut comparisons = Vec::new();
    let mut novelty = Vec::new();
    for b in &buildings {
        let bundles = active_bundles(b);
        let mut nearest: Vec<_> = base_rows
            .iter()
            .zip(&base_bundles)
            .filter(|(other, _)| focus(b) && other.tgi != b.tgi)
            .map(|(other, other_bundles)| {
                let score = 0.7 * overlap(other_bundles, &bundles)
                    + 0.3 * overlap(&other.operation_resources, &b.operation_resources);
                (*other, score)
            })
            .collect();
        nearest.sort_by(|(ar, ascore), (br, bscore)| {
            bscore.total_cmp(ascore).then_with(|| ar.tgi.cmp(&br.tgi))
        });
        // Three reference candidates per addon or normal RCI template; summaries
        // never assert they are functionally interchangeable.
        let peers:Vec<_>=nearest.into_iter().take(3).map(|(r,score)|json!({"tgi":r.tgi,"name":r.name,"candidate_similarity":score,"bundle_overlap":active_bundles(r).intersection(&active_bundles(b)).count(),"rule_id_overlap":r.reached.intersection(&b.reached).count()})).collect();
        let novel_resources: Vec<_> = b
            .operation_resources
            .difference(&base_resources)
            .copied()
            .collect();
        novelty.push(json!({"tgi":b.tgi,"name":b.name,"owner":b.owner,"behavior_classes":b.behavior_classes,"new_family_evidence":b.new_family_evidence,
            "rules_by_owner":b.rules_by_owner,"resources_not_in_base_unit_operations":novel_resources,
            "handlers_not_in_base_rules_or_protocol_entries":b.handlers.difference(&base_handlers).collect::<Vec<_>>(),
            "operation_signatures_seen_in_base":b.operation_signatures.intersection(&base_shapes).count(),"operation_signature_count":b.operation_signatures.len(),
            "baseline_candidates":peers}));
        if b.owner != "SimCity" && focus(b) {
            if let Some(peer) = peers.first() {
                if let Some(other) = base_rows
                    .iter()
                    .find(|r| r.tgi == peer["tgi"].as_str().unwrap_or(""))
                {
                    comparisons.push(difference(other, b, &reg));
                }
            }
        }
    }
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut signatures = BTreeSet::new();
    for b in &buildings {
        *counts.entry(b.owner.clone()).or_default() += 1;
        signatures.insert(
            serde_json::to_string(
                &b.bundle_requests
                    .iter()
                    .filter(|r| !r.excluded)
                    .map(|r| (&r.id, &r.records))
                    .collect::<Vec<_>>(),
            )
            .unwrap(),
        );
    }
    let roots_missing: usize = buildings.iter().map(|b| b.missing_rules.len()).sum();
    let compiled_sources = json!({"main":sha(include_str!("building_behavior_diff.rs").as_bytes()),"aeb":sha(include_str!("building_behavior_diff/aeb.rs").as_bytes()),"store":sha(include_str!("building_behavior_diff/store.rs").as_bytes()),"analysis":sha(include_str!("building_behavior_diff/analysis.rs").as_bytes()),"routing":sha(include_str!("building_behavior_diff/routing.rs").as_bytes()),"contracts":sha(include_str!("building_behavior_diff/contracts.rs").as_bytes())});
    let summary = json!({"schema":"openscp.building-behavior-diff/1","compiled_probe_sources_sha256":compiled_sources,"scope":"offline disk scenarios; no live loading or gameplay acceptance","inputs":store.inputs,
        "registry":{"path":a.registry,"sha256":file_sha(&a.registry)?},"locale":locale_path.as_ref().map(|p|json!({"path":p,"sha256":file_sha(p).ok()})),
        "simulation_units":buildings.len(),"building_and_component_cohort":buildings.iter().filter(|b|focus(b)).count(),"menu_linked_units":buildings.iter().filter(|b|b.roles.contains("menu_linked_unit")).count(),"units_by_owner":counts,"graphics_normal_rci":graphics.len(),"normal_rci_templates":buildings.iter().filter(|b|b.roles.contains("normal_rci_template")).count(),
        "ordered_bundle_record_signatures":signatures.len(),"new_extension_candidates":buildings.iter().filter(|b|b.behavior_classes.iter().any(|c|c=="new_behavior_extension")).count(),
        "missing_rule_references_per_building_sum":roots_missing,"units_with_missing_bundles":buildings.iter().filter(|b|!b.missing_bundles.is_empty()).count(),
        "units_with_table_diagnostics":buildings.iter().filter(|b|!b.table_diagnostics.is_empty()).count(),"discovery_errors":errors.len(),"property_errors":store.errors.len(),
        "unresolved_protocol_references_sum":buildings.iter().flat_map(|b|&b.protocol_entries).filter(|p|p["unresolved"]==true).count(),
        "baseline_rule_operation_resources":base_resources,"baseline_rule_and_protocol_handlers":base_handlers,
        "limits":["Highest numeric disk script version is not proof of active DLC loading.","Building selection uses registered unit+Lot/menu, RCI Graphics-linked templates and explicit secondary Units; internal objects may be included.","Existing/new are user-defined mechanism-family hypotheses; new families retain existing foundations.","Rule closure follows success/fail only, excluding external event/transaction/transport/handler reachability.","Property bindings are recorded, not a fully evaluated specialized ruleset. Missing optional override preserves native default.","Operation signatures omit scheduling, control payload and other instructions; overlap is not behavior equivalence.","Bundle order and event duplicates are retained; bin final capacities and player-specific events are not emulated.","Unresolved references and table rejections remain in the output; no automatic safe-composition claim."]});
    // Explicit comparison is validated before creating output, so an ambiguous
    // selector cannot accidentally produce a success-looking comparison.
    let selected = match (&a.left, &a.right) {
        (Some(l), Some(r)) => {
            let l = select(&buildings, l)?;
            let r = select(&buildings, r)?;
            Some(json!({"diff":difference(l,r,&reg),"left_snapshot":l,"right_snapshot":r}))
        }
        _ => None,
    };
    let requested: Vec<_> = a
        .pairs
        .iter()
        .map(|(l, r)| {
            Ok(difference(
                select(&buildings, l)?,
                select(&buildings, r)?,
                &reg,
            ))
        })
        .collect::<Result<_, String>>()?;
    let mut selected_units = BTreeSet::new();
    for query in a
        .left
        .iter()
        .chain(a.right.iter())
        .chain(a.pairs.iter().flat_map(|(l, r)| [l, r]))
    {
        selected_units.insert(select(&buildings, query)?.tgi.clone());
    }
    let delivery = contracts::delivery_candidates(&store, &buildings, &selected_units)?;
    let missing_rules = buildings
        .iter()
        .flat_map(|b| b.missing_rules.iter().copied())
        .collect();
    let missing_sinks = buildings
        .iter()
        .flat_map(|b| &b.protocol_entries)
        .filter(|e| e["kind"] == "sink" && e["unresolved"] == true)
        .filter_map(|e| e["id"].as_u64().map(|v| v as u32))
        .collect();
    let history = if a.packages.is_empty() {
        contracts::historical_gaps(&a.scripts, &missing_rules, &missing_sinks)?
    } else {
        json!({"status":"disabled_for_explicit_package_scenario"})
    };
    std::fs::create_dir_all(&a.out).map_err(|e| e.to_string())?;
    write(&a.out.join("summary.json"), &summary)?;
    write(&a.out.join("buildings.json"), &buildings)?;
    write(&a.out.join("novelty.json"), &novelty)?;
    write(&a.out.join("automatic-comparisons.json"), &comparisons)?;
    write(&a.out.join("graphics.json"), &graphics)?;
    write(
        &a.out.join("diagnostics.json"),
        &json!({"discovery":errors,"properties":store.errors,"overrides":store.overrides}),
    )?;
    write(&a.out.join("rules.json"), &store.rules)?;
    write(&a.out.join("comparison.json"), &selected)?;
    write(&a.out.join("requested-comparisons.json"), &requested)?;
    write(&a.out.join("delivery-candidates.json"), &delivery)?;
    write(&a.out.join("historical-gap-audit.json"), &history)?;
    println!(
        "{}: {} Units; {} RCI Graphics; {} {}",
        tr(a.zh, "完成静态差分", "Static diff completed"),
        buildings.len(),
        graphics.len(),
        tr(a.zh, "输出", "output"),
        a.out.display()
    );
    Ok(())
}
fn main() {
    if let Err(error) = args().and_then(|a| report(&a)) {
        eprintln!(
            "{{\"status\":\"error\",\"diagnostic\":{}}}",
            serde_json::to_string(&error).unwrap()
        );
        std::process::exit(1)
    }
}

//! package.json registration for the existing map schema workflow.
//! Schemas remain versioned inputs; package.json is their atomic commit point.
use super::{Diagnostic, Schema, digest, file_digest, read_json, safe_path, save_json};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

/// Deterministic registry derived from schema revisions, never from UI state.
fn registry(schemas: &[Schema]) -> (Value, Value) {
    let mut ordered: Vec<_> = schemas.iter().collect();
    ordered.sort_by(|a, b| a.id.cmp(&b.id));
    let mut generation = Vec::new();
    let mut entries = Vec::new();
    let mut assets = Vec::new();
    let mut dependencies = Vec::new();
    for s in ordered {
        match s.kind.as_str() {
            "map-recipe" => {
                generation.push(json!({"node":s.id,"config":s.config}));
                entries.push(json!({"node":s.id,"labels":s.config["labels"]}));
                assets.push(json!({"node":s.id,"generated":s.config["artwork"]}));
                if let Some(sources)=s.config["shared_sources"].as_object() {
                    for (field,path) in sources {dependencies.push(json!({"node":s.id,"kind":format!("recipe-source-shared-{field}"),"path":path}));}
                }
                if let Some(sources)=s.config["sources"].as_object() {
                    for (field,path) in sources {dependencies.push(json!({"node":s.id,"kind":format!("recipe-source-{field}"),"path":path}));}
                }
            }
            "map-source" => dependencies.push(json!({"node":s.id,"kind":"source-package","path":s.config["package"],"group":s.config["group"]})),
            "noise-height" => {
                generation.push(json!({"node":s.id,"config":s.config}));
                if s.config["input_mode"] == "grayscale" {
                    dependencies.push(json!({"node":s.id,"kind":"grayscale","path":s.config["grayscale_asset"]}));
                }
            }
            "map-metadata" => {
                entries.push(json!({"node":s.id,"config":s.config}));
                for field in ["selection_image", "loading_image", "thumbnail_image"] {
                    if let Some(path) = s.config[field].as_str().filter(|p| !p.is_empty()) {
                        dependencies.push(json!({"node":s.id,"kind":field,"path":path}));
                    }
                }
            }
            "static-resource" => {
                assets.push(json!({"node":s.id,"path":s.config["asset"],"tgi":s.config["tgi"]}));
                dependencies.push(json!({"node":s.id,"kind":"static-resource","path":s.config["asset"]}));
            }
            "resources" => {
                if let Some(path) = s.config["brush_asset"].as_str().filter(|p| !p.is_empty()) {
                    dependencies.push(json!({"node":s.id,"kind":"ecology-brush","path":path}));
                }
            }
            _ => {}
        }
    }
    (
        json!({"version":1,"generation":generation,"entries":entries,"assets":assets}),
        json!(dependencies),
    )
}

fn project_registry(manifest: &Value, schemas: &[Schema]) -> (Value, Value) {
    let (mut map, mut deps) = registry(schemas);
    if let Some(editor) = manifest.get("map_editor") {
        map["editor"] = editor.clone();
        if let Some(path) = editor["grayscale"].as_str() {
            deps.as_array_mut()
                .unwrap()
                .push(json!({"node":"map-editor","kind":"grayscale","path":path}));
        }
    }
    (map, deps)
}

pub(super) fn register(manifest: &mut Value, schemas: &[Schema]) {
    if manifest["mod_type"] != "map" {
        return;
    }
    let (map, dependencies) = project_registry(manifest, schemas);
    manifest["map"] = map;
    manifest["dependencies"] = dependencies;
    manifest["outer_dependencies"] = json!(schemas.iter().filter_map(|s| {
        if s.kind == "map-source" {Some(json!({"node":s.id,"source_package":s.config["package"],"group":s.config["group"],"type":"03E421F0"}))}
        else if s.kind == "static-resource" {Some(json!({"node":s.id,"source_package":s.config["source_package"],"tgi":s.config["tgi"]}))} else {None}
    }).collect::<Vec<_>>());
}

pub(super) fn validate(
    root: &Path,
    manifest: &Value,
    schemas: &[Schema],
    diagnostics: &mut Vec<Diagnostic>,
) -> BTreeMap<String, String> {
    let mut inputs = BTreeMap::new();
    if manifest["mod_type"] != "map" {
        return inputs;
    }
    // Legacy maps without a registry are still supported; their next save registers it.
    if manifest.get("map").is_none() {
        if schemas.iter().any(|s| s.kind == "map-recipe") {
            diagnostics.push(Diagnostic {
                node: None,
                code: "map_registry".into(),
                detail: "Map recipe requires package registration".into(),
            });
        }
        return inputs;
    }
    let (map, deps) = project_registry(manifest, schemas);
    if manifest["map"] != map || manifest["dependencies"] != deps {
        diagnostics.push(Diagnostic {node:None,code:"map_registry".into(),detail:"Map package registry differs from saved schema revisions; save the map project again".into()});
        return inputs;
    }
    if let Some(node) = schemas.iter().find(|s| s.kind == "map-recipe" ||
        (s.kind == "noise-height" && manifest["workflow"] == "generated")) {
        let recipe = super::map_8k::recipe(node, schemas);
        let is_8k = if manifest.get("map_editor").is_some() {
            let seed = recipe.config["seed"].as_u64().unwrap_or(523) as u32;
            super::map_editor::load(root, manifest, seed)
                .map(|d| super::map_editor::is_expanded_8k(&d))
                .unwrap_or(true)
        } else {
            true
        };
        let resolved = (|| -> Result<(), String> {
            let mut paths = super::map_recipe::input_paths(&recipe.config)?;
            if is_8k {
                paths.insert("scripts".into(), super::map_8k::scripts_path(&recipe.config)?);
            }
            for (key, path) in paths {
                inputs.insert(format!("map:native8k:{key}"), file_digest(&path)?);
            }
            inputs.insert("map:city-zoom".into(), digest(b"city-zoom-v1"));
            inputs.insert("map:isometric".into(), digest(sc_map::isometric::CONTRACT.as_bytes()));
            inputs.insert("map:transport-boundary".into(), digest(b"single-rail-and-water-portal-v1"));
            inputs.insert("map:automatic-shore".into(), digest(b"water-right-degree4-v2"));
            if is_8k {
                inputs.insert("map:native8k:release".into(), digest(sc_map::native_8k::release::CONTRACT.as_bytes()));
                inputs.insert("map:native8k:contract".into(), digest(sc_map::native_8k::CONTRACT.as_bytes()));
                inputs.insert("map:native8k:runtime".into(), sc_map::native_8k::ACCEPTED_RUNTIME_SHA256.into());
            } else {
                inputs.insert(
                    "map:retail-region:contract".into(),
                    digest(sc_map::multi_city::CONTRACT.as_bytes()),
                );
            }
            Ok(())
        })();
        if let Err(detail) = resolved {
            diagnostics.push(Diagnostic { node: Some(node.id.clone()), code: "map_dependency".into(), detail });
        }
    }
    for dep in deps.as_array().unwrap() {
        let node = dep["node"].as_str().unwrap();
        let kind = dep["kind"].as_str().unwrap();
        let relative = dep["path"].as_str().unwrap_or("");
        // Source packages already have the existing flow's external-path checks.
        if kind == "source-package" {
            continue;
        }
        if kind.starts_with("recipe-source-") { continue; }
        let result = safe_path(root, relative).and_then(|p| file_digest(&p));
        match result {
            Ok(hash) => {
                inputs.insert(format!("map:{node}:{kind}"), hash);
            }
            Err(error) => diagnostics.push(Diagnostic {
                node: Some(node.into()),
                code: "map_dependency".into(),
                detail: format!("{kind}: {error}"),
            }),
        }
    }
    inputs
}

/// Editor save accepts the complete existing schema set, keeping one atomic
/// package.json commit for generation, translations and static resource links.
pub(super) fn save(root: &Path, revision: &str, schemas: Vec<Schema>) -> Result<Value, String> {
    let state = super::inspect(root)?;
    if state.revision != revision {
        return Err("Project changed; refresh before saving".into());
    }
    if state.manifest["mod_type"] != "map" {
        return Err("Expected a map project".into());
    }
    if schemas.len() != state.nodes.len() {
        return Err("Map schema identities must be preserved".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut manifest = state.manifest;
    for schema in &schemas {
        if schema.schema_version != 1
            || !seen.insert(&schema.id)
            || !state
                .nodes
                .iter()
                .any(|n| n.id == schema.id && n.kind == schema.kind)
        {
            return Err("Map schema identities must be preserved".into());
        }
    }
    for schema in &schemas {
        let value = json!(schema);
        let hash = digest(&serde_json::to_vec(&value).map_err(|e| e.to_string())?);
        let relative = format!("schemas/map/{}-{}.json", schema.kind, &hash[..16]);
        let target = safe_path(root, &relative)?;
        if target.exists() {
            if read_json(&target)? != value {
                return Err("Schema revision content differs".into());
            }
        } else {
            save_json(root, &relative, &value, false)?;
        }
        for node in manifest["nodes"].as_array_mut().ok_or("Missing nodes")? {
            if node["id"] == schema.id {
                node["schema"] = json!(relative);
            }
        }
    }
    register(&mut manifest, &schemas);
    save_json(root, "package.json", &manifest, true)?;
    serde_json::to_value(super::inspect(root)?).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };
    static SEQ: AtomicU64 = AtomicU64::new(0);
    struct Fixture(std::path::PathBuf);
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "openscp-map-registry-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&root).unwrap();
            Self(root)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn schema(id: &str, kind: &str, config: Value) -> Schema {
        Schema {
            schema_version: 1,
            id: id.into(),
            kind: kind.into(),
            config,
        }
    }
    #[test]
    fn registry_tracks_grayscale_seed_text_and_assets() {
        let f = Fixture::new();
        fs::write(f.0.join("height.png"), b"height").unwrap();
        fs::write(f.0.join("entry.png"), b"image").unwrap();
        let mut schemas = vec![
            schema(
                "height",
                "noise-height",
                json!({"input_mode":"grayscale","grayscale_asset":"height.png","seed":523}),
            ),
            schema(
                "entry",
                "map-metadata",
                json!({"region_name_zh_cn":"半水湾","region_name_en_us":"Half Coast","selection_image":"entry.png"}),
            ),
            schema(
                "image",
                "static-resource",
                json!({"asset":"entry.png","tgi":"2F7D0004:00000000:12345678"}),
            ),
        ];
        let mut manifest = json!({"mod_type":"map"});
        register(&mut manifest, &schemas);
        assert_eq!(manifest["dependencies"].as_array().unwrap().len(), 3);
        let mut diagnostics = vec![];
        let before = validate(&f.0, &manifest, &schemas, &mut diagnostics);
        assert!(diagnostics.is_empty());
        fs::write(f.0.join("height.png"), b"new height").unwrap();
        assert_ne!(
            before,
            validate(&f.0, &manifest, &schemas, &mut diagnostics)
        );
        schemas[0].config["input_mode"] = json!("noise");
        schemas[0].config["seed"] = json!(42);
        register(&mut manifest, &schemas);
        assert!(
            !manifest["dependencies"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["kind"] == "grayscale")
        );
        assert_eq!(manifest["map"]["generation"][0]["config"]["seed"], 42);
        manifest["map"]["generation"][0]["config"]["seed"] = json!(43);
        diagnostics.clear();
        validate(&f.0, &manifest, &schemas, &mut diagnostics);
        assert_eq!(diagnostics[0].code, "map_registry");
    }
    #[test]
    fn initialization_and_atomic_editor_save_roundtrip() {
        let f = Fixture::new();
        let state =
            super::super::initialize_workflow(&f.0, "Map", "Author", "Description", "map", "generated", None)
                .unwrap();
        assert_eq!(state.manifest["mod_type"], "map");
        assert_eq!(state.manifest["map"]["generation"][0]["config"]["seed"], 1);
        let mut schemas = state.schemas.clone();
        schemas
            .iter_mut()
            .find(|s| s.kind == "noise-height")
            .unwrap()
            .config["seed"] = json!(523);
        schemas
            .iter_mut()
            .find(|s| s.kind == "map-metadata")
            .unwrap()
            .config["region_name_zh_cn"] = json!("半水湾");
        let result = save(&f.0, &state.revision, schemas.clone()).unwrap();
        assert_eq!(
            result["manifest"]["map"]["generation"][0]["config"]["seed"],
            523
        );
        assert_eq!(
            result["manifest"]["map"]["entries"][0]["config"]["region_name_zh_cn"],
            "半水湾"
        );
        assert!(
            save(&f.0, &state.revision, schemas)
                .unwrap_err()
                .contains("changed")
        );
        let reopened = super::super::inspect(&f.0).unwrap();
        assert_eq!(reopened.manifest, result["manifest"]);
    }
    #[test]
    fn dependencies_reject_escaping_and_missing_assets_legacy_maps_still_open() {
        let f = Fixture::new();
        let schemas = vec![schema(
            "height",
            "noise-height",
            json!({"input_mode":"grayscale","grayscale_asset":"../escape.png"}),
        )];
        let mut manifest = json!({"mod_type":"map"});
        let mut diagnostics = vec![];
        validate(&f.0, &manifest, &schemas, &mut diagnostics);
        assert!(diagnostics.is_empty());
        register(&mut manifest, &schemas);
        validate(&f.0, &manifest, &schemas, &mut diagnostics);
        assert_eq!(diagnostics[0].code, "map_dependency");
    }
}

pub(crate) fn project_schema(root: &Path) -> Result<Option<String>, String> {
    let path = safe_path(root, "package.json")?;
    if !path.exists() {
        return Ok(None);
    }
    let manifest = read_json(&path)?;
    if manifest["mod_type"] != "map" || !super::engine_manifest(&manifest) {
        return Ok(None);
    }
    if manifest.get("map_editor").is_some() {
        super::map_editor::ensure_buildable(&super::map_editor::draft(root)?)?;
    }
    let state = super::inspect(root)?;
    Ok(Some(
        json!({"$schema":"openscp.map-flow","revision":state.revision,"inputs":state.im.as_ref().map(|im| &im.inputs)}).to_string(),
    ))
}
pub(crate) fn is_schema(raw: &str) -> bool {
    serde_json::from_str::<Value>(raw).is_ok_and(|v| v["$schema"] == "openscp.map-flow")
}
/// Actions consumes a saved-project revision ticket, never authored raw schemas.
pub(crate) fn build_saved(
    root: &Path,
    raw: &str,
    tx: std::sync::mpsc::Sender<crate::asset_build_m1::events::StageEvent>,
) -> Result<crate::asset_build_m1::M1BuildResult, String> {
    use crate::asset_build_m1::{M1BuildResult, events};
    let start = events::now_ms();
    let stage = "map::saved_project";
    let mut log = Vec::new();
    let mut emit = |event: events::StageEvent| {
        let _ = tx.send(event.clone());
        log.push(event);
    };
    emit(events::started(stage, Value::Null));
    let result = (|| {
        let ticket: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        if read_json(&root.join("package.json"))?.get("map_editor").is_some() {
            super::map_editor::ensure_buildable(&super::map_editor::draft(root)?)?;
        }
        let state = super::inspect(root)?;
        if !is_schema(raw)
            || state.manifest["mod_type"] != "map"
            || ticket["revision"] != state.revision
        {
            return Err("Saved map project changed; enqueue again".into());
        }
        let im = state.im.ok_or_else(|| {
            state
                .diagnostics
                .iter()
                .map(|d| format!("{}: {}", d.code, d.detail))
                .collect::<Vec<_>>()
                .join("\n")
        })?;
        if ticket["inputs"] != json!(im.inputs) {
            return Err("Map input changed after enqueue; enqueue again".into());
        }
        super::build(root, &im)
    })();
    let finished = events::now_ms();
    let value = match result {
        Ok(value) => {
            emit(events::finished(
                stage,
                value.clone(),
                finished.saturating_sub(start),
            ));
            value
        }
        Err(error) => {
            emit(events::failed(
                stage,
                &error,
                finished.saturating_sub(start),
            ));
            return Err(error);
        }
    };
    let hash = value["sha256"]
        .as_str()
        .ok_or("Missing map build hash")?
        .to_string();
    let count = value["resourceCount"]
        .as_u64()
        .ok_or("Missing map resource count")? as usize;
    Ok(M1BuildResult {
        requires_panel_runtime: false,
        path: value["path"]
            .as_str()
            .ok_or("Missing map artifact path")?
            .into(),
        schema_hash: digest(raw.as_bytes()),
        source_hash: digest(raw.as_bytes()),
        build_hash: hash.clone(),
        sha256: hash,
        resource_count: count,
        delta_mode: true,
        menu_instance: None,
        patched_resources: count,
        scope: "map",
        scene: Default::default(),
        events: log,
        started_at_ms: start,
        finished_at_ms: finished,
        duration_ms: finished.saturating_sub(start),
    })
}

#[cfg(test)]
mod queue_tests {
    use super::*;
    #[test]
    fn actions_builds_saved_map_static_asset_and_records_raw_validation_failure() {
        let root = std::env::temp_dir().join(format!("openscp-map-actions-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let state =
            super::super::initialize(&root, "Map", "Author", "Description", "gameplay", "assets")
                .unwrap();
        std::fs::write(root.join("entry.png"), b"static entry payload").unwrap();
        let mut asset = state.schemas[0].clone();
        asset.config =
            json!({"asset":"entry.png","tgi":"2F7D0004:00000000:12345678","source_package":""});
        let state = super::super::save_node(&root, &state.revision, asset).unwrap();
        let mut manifest = state.manifest;
        manifest["mod_type"] = json!("map");
        manifest["description"] = json!("");
        register(&mut manifest, &state.schemas);
        save_json(&root, "package.json", &manifest, true).unwrap();
        let ticket = project_schema(&root).unwrap().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let result = build_saved(&root, &ticket, tx).unwrap();
        assert_eq!(result.scope, "map");
        assert_eq!(result.resource_count, 1);
        let package = dbpf::Package::open(&result.path).unwrap();
        assert_eq!(
            package.read(&package.entries()[0]).unwrap(),
            b"static entry payload"
        );
        assert_eq!(rx.iter().count(), 2);
        std::fs::write(root.join("entry.png"), b"updated entry").unwrap();
        // Ticket references schema revision; fresh plan reads fresh asset digests.
        let state = super::super::inspect(&root).unwrap();
        let old_im = state.im.unwrap();
        std::fs::write(root.join("entry.png"), b"updated again").unwrap();
        assert!(
            super::super::build(&root, &old_im)
                .unwrap_err()
                .contains("stale")
        );
        manifest["map"]["assets"][0]["path"] = json!("missing.png");
        save_json(&root, "package.json", &manifest, true).unwrap();
        let ticket = project_schema(&root).unwrap().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let error = build_saved(&root, &ticket, tx).unwrap_err();
        assert!(error.contains("map_registry"));
        let events: Vec<_> = rx.iter().collect();
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].stage, "map::saved_project");
        assert_eq!(events[1].detail, Value::String(error));
        std::fs::remove_dir_all(root).unwrap();
    }
}

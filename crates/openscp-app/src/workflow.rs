//! GPUI workflow documents. Share discovery, schema registration and the
//! package.json commit point with the project compiler.
use super::*;
pub use super::{Diagnostic, Node, Schema};
use crate::Application;
#[path = "behavior.rs"]
mod behavior;
pub use behavior::{BehaviorReport, BehaviorSource, asset_draft, model_footprint, project_model, WorkbenchModel, check_behavior, load_behavior, merge_behavior};

#[derive(Clone)]
pub struct Graph {
    pub project: String,
    pub revision: String,
    pub nodes: Vec<Node>,
    pub schemas: Vec<Schema>,
    pub dependencies: BTreeMap<String, Vec<String>>,
}
pub struct Snapshot {
    pub graph: Graph,
    pub metadata: Value,
    pub diagnostics: Vec<Diagnostic>,
    pub ready: bool,
}
impl Snapshot {
    fn from_flow(project: String, state: FlowState) -> Result<Self, String> {
        let dependencies = match state.manifest.get("internal_dependencies") {
            Some(v) if !v.is_null() => {
                serde_json::from_value(v.clone()).map_err(|e| e.to_string())?
            }
            _ => BTreeMap::new(),
        };
        Ok(Self {
            metadata: state.manifest,
            diagnostics: state.diagnostics,
            ready: state.im.is_some(),
            graph: Graph {
                project,
                revision: state.revision,
                nodes: state.nodes,
                schemas: state.schemas,
                dependencies,
            },
        })
    }
}
impl Graph {
    pub fn schema(&self, id: &str) -> Option<&Schema> {
        self.schemas.iter().find(|s| s.id == id)
    }
    pub fn update_config(&mut self, id: &str, config: Value) -> Result<(), String> {
        let schema = self
            .schemas
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or("flow.schemaMissing")?;
        if !config.is_object() {
            return Err("flow.invalidConfig".into());
        }
        if schema.kind == "building-asset" {
            let mut seen = BTreeSet::new();
            let mut parents = Vec::new();
            for slot in 0..6 {
                if let Some(source) = config[format!("slot{slot}")]
                    .as_str()
                    .filter(|s| !s.is_empty())
                {
                    if !self
                        .nodes
                        .iter()
                        .any(|n| n.id == source && n.kind == "texture-input")
                    {
                        return Err("flow.invalidSlot".into());
                    }
                    if seen.insert(source) {
                        parents.push(source.to_owned())
                    }
                }
            }
            self.dependencies.insert(id.to_owned(), parents);
        }
        schema.config = config;
        Ok(())
    }
    pub fn connect(
        &mut self,
        source: &str,
        target: &str,
        slot: Option<u8>,
        connected: bool,
    ) -> Result<(), String> {
        let from = self
            .nodes
            .iter()
            .find(|n| n.id == source)
            .ok_or("flow.nodeMissing")?;
        let to = self
            .nodes
            .iter()
            .find(|n| n.id == target)
            .ok_or("flow.nodeMissing")?;
        if connected
            && (from.kind == "output"
                || matches!(
                    to.kind.as_str(),
                    "map-source" | "static-resource" | "texture-input"
                ))
        {
            return Err("flow.invalidLink".into());
        }
        if connected {
            let mut stack = vec![source];
            let mut seen = BTreeSet::new();
            while let Some(id) = stack.pop() {
                if id == target {
                    return Err("flow.cycle".into());
                }
                if seen.insert(id)
                    && let Some(inputs) = self.dependencies.get(id)
                {
                    stack.extend(inputs.iter().map(String::as_str))
                }
            }
        }
        if to.kind == "building-asset" {
            let slot = slot.filter(|i| *i < 6).ok_or("flow.invalidSlot")?;
            if from.kind != "texture-input" {
                return Err("flow.invalidSlot".into());
            }
            let mut config = self
                .schema(target)
                .ok_or("flow.schemaMissing")?
                .config
                .clone();
            let key = format!("slot{slot}");
            if !connected && config[&key] != source {
                return Err("flow.invalidSlot".into());
            }
            config[key] = json!(if connected { source } else { "" });
            return self.update_config(target, config);
        }
        let inputs = self.dependencies.entry(target.into()).or_default();
        if !connected {
            inputs.retain(|s| s != source)
        } else if !inputs.iter().any(|id| id == source) {
            inputs.push(source.into())
        }
        Ok(())
    }
}
fn in_project<T>(
    a: &Application,
    project: &str,
    f: impl FnOnce(&Path) -> Result<T, String>,
) -> Result<T, String> {
    let store = &a.state.store;
    let root = crate::workspace::code_root(store, project).map_err(|e| e.to_string())?;
    let game = store
        .app_settings()
        .map_err(|e| e.to_string())?
        .and_then(|s| s.game_data_path)
        .map(PathBuf::from);
    map_sources::with_installation(game.as_deref(), || f(&root))
}
/// Open an existing editor document without entering the build queue.
/// Uninitialized projects must still use the serialized creation command.
pub fn map_layout(a: &Application, project: &str) -> Result<Option<Value>, String> {
    in_project(a, project, |root| {
        let state = inspect_for(root, Inspection::MapLayout)?;
        if !engine_manifest(&state.manifest) {
            return Ok(None);
        }
        map_editor::from_state(root, state).map(Some)
    })
}
/// Persist an already-open map without inspecting the installed build inputs.
/// A replaced manifest must never trigger initialization from the save path.
pub fn save_map_layout(
    a: &Application,
    project: &str,
    old: &Value,
    payload: Value,
) -> Result<Value, String> {
    in_project(a, project, |root| {
        let _guard = FLOW_LOCK.lock().map_err(|_| "Workflow lock failed")?;
        let current = || -> Result<FlowState, String> {
            let state = inspect_for(root, Inspection::MapLayout)?;
            if !engine_manifest(&state.manifest)
                || state.manifest["mod_type"] != "map"
                || state.revision != old["revision"]
                || state.revision != payload["revision"]
            {
                return Err("flow.stale".into());
            }
            // The revision covers the manifest and recipes, but not edits
            // made directly to the referenced editor-*.json document.
            let seed = state
                .schemas
                .iter()
                .find(|s| s.kind == "map-recipe")
                .and_then(|s| s.config["seed"].as_u64())
                .unwrap_or(523) as u32;
            let fresh = map_editor::load(root, &state.manifest, seed)?;
            if json!(fresh) != old["draft"] {
                return Err("flow.stale".into());
            }
            Ok(state)
        };
        let state = current()?;
        // The writer mirrors nonempty city names into the third district
        // label. Reject short arrays before indexing the supplied recipe.
        if let Some([city]) = payload["draft"]["cities"].as_array().map(Vec::as_slice)
            && let Some(schema) = state.schemas.iter().find(|s| s.kind == "map-recipe")
        {
            let recipe = if payload["recipe"].is_object() {
                &payload["recipe"]
            } else {
                &schema.config
            };
            for (language, field) in [("zh-CN", "nameZh"), ("en-US", "nameEn")] {
                if city[field].as_str().is_some_and(|s| !s.trim().is_empty())
                    && recipe["labels"][language].get(2).is_none()
                {
                    return Err("mapEditor.invalidDraft".into());
                }
            }
        }
        let manifest = map_editor::prepare_save(root, &payload, state)?;
        // A terrain bake may take time. Recheck changes made by other
        // programs before replacing the only mutable project pointer.
        current()?;
        save_json(root, "package.json", &manifest, true)?;
        let saved = inspect_for(root, Inspection::MapLayout)?;
        if !engine_manifest(&saved.manifest) || saved.manifest != manifest {
            return Err("flow.contentMismatch".into());
        }
        map_editor::from_state(root, saved)
    })
}

pub fn load(a: &Application, project: &str) -> Result<Snapshot, String> {
    in_project(a, project, |root| {
        Snapshot::from_flow(project.into(), inspect(root)?)
    })
}
pub fn save(a: &Application, graph: Graph) -> Result<Snapshot, String> {
    let project = graph.project.clone();
    in_project(a, &project, move |root| {
        let state = inspect(root)?;
        if state.revision != graph.revision {
            return Err("flow.stale".into());
        }
        let ids = graph
            .nodes
            .iter()
            .map(|n| n.id.as_str())
            .collect::<BTreeSet<_>>();
        if !engine_manifest(&state.manifest)
            || ids.len() != state.nodes.len()
            || graph.nodes.len() != state.nodes.len()
            || state.nodes.iter().zip(&graph.nodes).any(|(a, b)| {
                a.id != b.id
                    || a.kind != b.kind
                    || a.schema != b.schema
                    || !b.position.iter().all(|v| v.is_finite())
            })
            || graph.schemas.len() != state.schemas.len()
            || state.schemas.len() != state.nodes.len()
            || state
                .nodes
                .iter()
                .zip(&state.schemas)
                .any(|(node, schema)| node.kind != schema.kind || node.id != schema.id)
            || state
                .schemas
                .iter()
                .zip(&graph.schemas)
                .any(|(a, b)| a.kind != b.kind || a.id != b.id || b.schema_version != 1)
        {
            return Err("flow.identity".into());
        }
        for (to, parents) in &graph.dependencies {
            if !ids.contains(to.as_str())
                || parents
                    .iter()
                    .any(|id| !ids.contains(id.as_str()) || id == to)
            {
                return Err("flow.invalidLink".into());
            }
        }
        let mut manifest = state.manifest;
        let mut config_changed = false;
        let mode = manifest["mod_type"]
            .as_str()
            .ok_or("flow.typeMissing")?
            .to_owned();
        for (index, node) in graph.nodes.iter().enumerate() {
            // Preserve extension fields from older and future manifests.
            manifest["nodes"][index]["position"] = json!(node.position);
            let Some(schema) = graph.schema(&node.id) else {
                continue;
            };
            if state
                .schemas
                .iter()
                .any(|s| s.id == schema.id && s.config == schema.config)
            {
                continue;
            }
            if schema.kind != node.kind || !schema.config.is_object() {
                return Err("flow.invalidConfig".into());
            }
            let mut value = read_json(&safe_path(root, &node.schema)?)?;
            value["config"] = schema.config.clone();
            let hash = digest(&serde_json::to_vec(&value).map_err(|e| e.to_string())?);
            let layout = ensure_project_layout(root, &mode)?;
            let file = format!(
                "{}/{}-{}.json",
                layout["schemas"].as_str().ok_or("flow.schemaMissing")?,
                node.kind,
                &hash[..16]
            );
            let path = safe_path(root, &file)?;
            if !path.exists() {
                save_json(root, &file, &value, false)?
            }
            if read_json(&path)? != value {
                return Err("flow.contentMismatch".into());
            }
            manifest["nodes"][index]["schema"] = json!(file);
            manifest["resource_layout"] = layout;
            config_changed = true;
        }
        manifest["internal_dependencies"] = json!(graph.dependencies);
        if config_changed {
            manifest["outer_dependencies"]=json!(graph.schemas.iter().filter_map(|s|match s.kind.as_str(){
                "map-source"=>Some(json!({"node":s.id,"source_package":s.config["package"],"group":s.config["group"],"type":"03E421F0"})),
                "static-resource"=>Some(json!({"node":s.id,"source_package":s.config["source_package"],"tgi":s.config["tgi"]})),
                _=>None
            }).collect::<Vec<_>>());
            map_project::register(&mut manifest, &graph.schemas);
        }
        if inspect(root)?.revision != graph.revision {
            return Err("flow.stale".into());
        }
        if serde_json::to_vec_pretty(&manifest)
            .map_err(|e| e.to_string())?
            .len()
            > 4 * 1024 * 1024
        {
            return Err("flow.tooLarge".into());
        }
        save_json(root, "package.json", &manifest, true)?;
        Snapshot::from_flow(graph.project, inspect(root)?)
    })
}

pub fn artwork(a: &Application, project: &str, relative: &str) -> Result<Vec<u8>, String> {
    in_project(a, project, |root| {
        let path = safe_path(root, relative)?;
        if fs::metadata(&path).map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024 {
            return Err("image.tooLarge".into());
        }
        fs::read(path).map_err(|e| e.to_string())
    })
}
pub fn import_artwork(
    a: &Application,
    project: &str,
    kind: &str,
    png: &[u8],
) -> Result<String, String> {
    in_project(a, project, |root| {
        let (relative, data) = asset_inputs::map_image_bytes(kind, png)?;
        let path = safe_path(root, &relative)?;
        fs::create_dir_all(path.parent().ok_or("image.path")?).map_err(|e| e.to_string())?;
        if !path.exists() {
            crate::atomic_fs::write_atomic(&path, &data, false).map_err(|e| e.to_string())?
        }
        if fs::read(&path).map_err(|e| e.to_string())? != data {
            return Err("flow.contentMismatch".into());
        }
        Ok(relative)
    })
}

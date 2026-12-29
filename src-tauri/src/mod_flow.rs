//! Versioned project manifest -> validated intermediate model -> DBPF overlay.
//! The engine reads schema files itself; UI validation never authorizes a build.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[path = "mod_flow_assets.rs"]
mod asset_inputs;
#[path = "mod_flow_lod.rs"]
mod lod;
#[path = "mod_flow_map.rs"]
pub(crate) mod map_project;
#[path = "mod_flow_map_recipe.rs"]
mod map_recipe;
#[path = "mod_flow_map_boundary.rs"]
mod map_boundary;
#[path = "mod_flow_native_8k.rs"]
mod map_8k;
#[path = "mod_flow_map_editor.rs"]
mod map_editor;
#[path = "mod_flow_map_editor_generation.rs"]
mod map_editor_generation;
#[path = "mod_flow_map_exits.rs"]
mod map_exits;
#[path = "mod_flow_map_editor_assets.rs"]
mod map_editor_assets;
#[path = "mod_flow_map_editor_terrain.rs"]
mod map_editor_terrain;
#[path = "mod_flow_map_gray.rs"]
mod map_gray;
#[path = "mod_flow_map_ground_routes.rs"]
mod map_ground_routes;
#[path = "mod_flow_map_shore.rs"]
mod map_shore;
#[path = "mod_flow_map_sources.rs"]
pub(crate) mod map_sources;
#[path = "mod_flow_map_discovery.rs"]
mod map_discovery;
#[path = "mod_flow_map_route_smoothing.rs"]
mod map_route_smoothing;
#[cfg(test)]
#[path = "mod_flow_map_native_tests.rs"]
mod map_native_tests;

pub const FORMAT: &str = "openscp.mod";
/// Stable resource locations shared by project creation, existing projects and schemas.
pub fn ensure_project_layout(root: &Path, mod_type: &str) -> Result<Value, String> {
    let assets = match mod_type {
        "map" => vec![
            "assets/maps/heightmaps",
            "assets/maps/resources",
            "assets/maps/roads",
            "assets/maps/vegetation",
            "assets/maps/water",
            "assets/maps/metadata",
            "assets/maps/images",
        ],
        "code" => vec!["scripts", "assets/config"],
        "assets" => vec![
            "assets/models",
            "assets/textures",
            "assets/materials",
            "assets/audio",
        ],
        "road" => vec!["assets/roads", "assets/images"],
        "camera" => vec!["assets/camera"],
        "numeric_tuning" => vec!["assets/numeric_tuning"],
        "picture_filter" => vec!["assets/picture_filter"],
        "map_resources" => vec![],
        "vanilla_variant" => vec!["assets/properties", "assets/textures"],
        "gameplay" => vec!["assets/properties", "assets/tuning", "assets/localization"],
        _ => return Err("Unknown mod type".into()),
    };
    let schemas = format!("schemas/{mod_type}");
    for relative in assets.iter().copied().chain([schemas.as_str(), "build"]) {
        fs::create_dir_all(safe_path(root, relative)?).map_err(|e| e.to_string())?;
    }
    Ok(json!({"schemas":schemas,"assets":assets,"output":"build"}))
}
pub(crate) static FLOW_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub fn dispatch(
    root: &Path,
    name: &str,
    action: &str,
    payload: Value,
    blend_atlas: Option<&Path>,
) -> Result<Value, String> {
    let _guard = FLOW_LOCK.lock().map_err(|_| "Workflow lock failed")?;
    let string = |key: &str| payload[key].as_str().unwrap_or("");
    match action {
        "numeric-project-read" => crate::numeric_mod::read(root),
        "numeric-project-save" => crate::numeric_mod::save(root, &payload),
        "numeric-asset-add" => crate::numeric_mod::add(root, &payload),
        "numeric-asset-refresh" => crate::numeric_mod::refresh(root, &payload),
        "filter-project-read" => crate::picture_filter::read(root),
        "filter-project-discover" => crate::picture_filter::discover(root, map_sources::resolve(None, "SimCity_App.package").ok().as_deref(), &payload),
        "filter-project-configure" => crate::picture_filter::configure(root, &payload),
        "filter-project-import" => crate::picture_filter::import(root, &payload),
        "filter-project-save" => crate::picture_filter::save(root, &payload),
        "filter-preview-import" => crate::picture_filter::import_preview(root, &payload),
        "camera-project-read" => crate::city_camera::project::read(root),
        "camera-project-save" => crate::city_camera::project::save(root, &payload),
        "road-project-read" => crate::road_asset::read_project(root),
        "road-project-save" => crate::road_asset::save_project(root, &payload),
        "map-editor-open" => map_editor::open(root),
        // Never call discover_or_adapt here: it can install build/reference.package.
        "asset-editor-check-ground" => {
            match crate::asset_build_m1::schema_discovery::discover(root) {
                Ok(_) => Ok(json!({"required": false})),
                Err(error) if error.starts_with("no asset schema found") => {
                    let doc = read_json(&safe_path(root, "asset.lot.json")?)?;
                    let wb = &doc["editor"]["workbench"];
                    let style = &wb["lotStyle"];
                    Ok(json!({
                        "required": wb["modelRemoved"] != true && wb["source"] != "native"
                            && wb.get("assetPath").or_else(|| wb.get("nativeLotm"))
                                .and_then(Value::as_str).is_some_and(|path| !path.trim().is_empty()),
                        "configured": style["authored"] == true || !style["sourceLot"].is_null()
                    }))
                }
                Err(error) => Err(error),
            }
        }
        "map-editor-check-saved" => map_discovery::check_saved(root),
        "map-editor-discover-sources" => map_discovery::discover(&payload),
        "map-editor-save" => map_editor::save(root,&payload),
        "map-editor-preview" => map_editor::preview(root,&payload),
        "map-editor-assets" => map_editor_assets::load(&payload),
        "map-editor-import" => map_editor::import_height(root,&payload),
        "map-project-read" => serde_json::to_value(inspect(root)?).map_err(|e| e.to_string()),
        "map-project-save" => map_project::save(root, string("revision"), serde_json::from_value(payload["schemas"].clone()).map_err(|e| e.to_string())?),
        "map-resource-preview" => crate::map_resources::preview(&payload),
        "map-resource-save" => crate::map_resources::save(root, &payload),
        "create-annex" => asset_inputs::create_annex(root, &payload),
        "import-asset" => asset_inputs::import(root, &payload, blend_atlas),
        "import-menu-image" => asset_inputs::import_menu_image(root, &payload),
        "import-map-image" => asset_inputs::import_map_image(root, &payload),
        "import-mod-image" => crate::distribution::presentation::import(root, &payload),
        "read-mod-image" => crate::distribution::presentation::read(root, &payload),
        "read-map-image" => asset_inputs::read_map_image(root, &payload),
        "read-menu-image" => asset_inputs::read_menu_image(root, &payload),
        "save-generated-lod" => lod::save(root, &payload),
        "read-asset" => asset_inputs::describe(root, string("asset")),
        "write-asset" => asset_inputs::write_asset(root, &payload),
        "inspect" => serde_json::to_value(inspect(root)?).map_err(|e| e.to_string()),
        "initialize" => serde_json::to_value(initialize(
            root,
            name,
            string("author"),
            string("description"),
            string("mod_type"),
            string("workflow"),
        )?)
        .map_err(|e| e.to_string()),
        "save-node" => serde_json::to_value(save_node(
            root,
            string("revision"),
            serde_json::from_value(payload["schema"].clone()).map_err(|e| e.to_string())?,
        )?)
        .map_err(|e| e.to_string()),
        "build" => build(
            root,
            &serde_json::from_value(payload["im"].clone()).map_err(|e| e.to_string())?,
        ),
        "save-graph" => {
            let state = inspect(root)?;
            if state.revision != string("revision") {
                return Err("Project changed; refresh first".into());
            }
            let nodes: Vec<Node> =
                serde_json::from_value(payload["nodes"].clone()).map_err(|e| e.to_string())?;
            if nodes.len() != state.nodes.len()
                || nodes.iter().map(|n| &n.id).collect::<BTreeSet<_>>().len() != nodes.len()
                || nodes.iter().any(|n| {
                    !n.position.iter().all(|v| v.is_finite())
                        || !state
                            .nodes
                            .iter()
                            .any(|o| o.id == n.id && o.kind == n.kind && o.schema == n.schema)
                })
            {
                return Err("Graph cannot change node identities".into());
            }
            let deps: BTreeMap<String, Vec<String>> =
                serde_json::from_value(payload["internal_dependencies"].clone())
                    .map_err(|e| e.to_string())?;
            let mut manifest = state.manifest;
            manifest["nodes"] = json!(nodes);
            manifest["internal_dependencies"] = json!(deps);
            save_json(root, "package.json", &manifest, true)?;
            serde_json::to_value(inspect(root)?).map_err(|e| e.to_string())
        }
        _ => Err("Unknown workflow action".into()),
    }
}

/// Index package headers, not decompressed payloads. Unknown source coverage is
/// reported explicitly; a TGI in a community package alone is not an override.
pub fn detect_overrides(root: &Path, game: Option<&Path>) -> Value {
    fn packages(root: &Path, depth: usize, out: &mut Vec<PathBuf>, incomplete: &mut bool) {
        if depth > 8 || out.len() >= 10000 {
            *incomplete = true;
            return;
        }
        let Ok(entries) = fs::read_dir(root) else {
            *incomplete = true;
            return;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                *incomplete = true;
                continue;
            };
            let path = entry.path();
            let Ok(m) = fs::symlink_metadata(&path) else {
                *incomplete = true;
                continue;
            };
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if m.file_attributes() & 0x400 != 0 {
                    continue;
                }
            }
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_dir() {
                if !["build", ".git", "node_modules"]
                    .contains(&entry.file_name().to_string_lossy().as_ref())
                {
                    packages(&path, depth + 1, out, incomplete);
                }
            } else if path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("package"))
            {
                out.push(path);
            }
        }
    }
    let Some(game) = game.filter(|g| g.is_dir()) else {
        return json!({"status":"unavailable","mappings":[]});
    };
    let mut incomplete = false;
    let mut mods = vec![];
    packages(root, 0, &mut mods, &mut incomplete);
    let mut mod_entries = vec![];
    let mut wanted = BTreeSet::new();
    for path in mods {
        match dbpf::Package::open(&path) {
            Ok(p) => {
                for e in p.entries() {
                    let tgi = format!(
                        "{:08X}:{:08X}:{:08X}",
                        e.id.type_id, e.id.group, e.id.instance
                    );
                    wanted.insert(tgi.clone());
                    mod_entries.push((path.clone(), tgi));
                }
            }
            Err(_) => incomplete = true,
        }
    }
    let mut sources = vec![];
    packages(game, 0, &mut sources, &mut incomplete);
    let mut index: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in sources {
        match dbpf::Package::open(&path) {
            Ok(p) => {
                for e in p.entries() {
                    if !wanted.contains(&format!(
                        "{:08X}:{:08X}:{:08X}",
                        e.id.type_id, e.id.group, e.id.instance
                    )) {
                        continue;
                    }
                    index
                        .entry(format!(
                            "{:08X}:{:08X}:{:08X}",
                            e.id.type_id, e.id.group, e.id.instance
                        ))
                        .or_default()
                        .push(path.to_string_lossy().into_owned());
                }
            }
            Err(_) => incomplete = true,
        }
    }
    let mut mappings = vec![];
    for (path, tgi) in mod_entries {
        if let Some(source) = index.get(&tgi) {
            mappings.push(json!({"package":path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\',"/"),"tgi":tgi,"source_packages":source}));
        }
    }
    json!({"status":if incomplete{"partial"}else{"complete"},"mappings":mappings})
}
pub fn engine_manifest(v: &Value) -> bool {
    v["format"] == FORMAT
        && v["manifest_version"] == 2
        && v["origin"] == "openscp"
        && v["engine"]["enabled"] == true
        && v["engine"]["version"] == 1
}
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn file_digest(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
pub fn safe_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    if relative.is_empty() || relative.contains(['\\', ':', '\0']) {
        return Err("Invalid project path".into());
    }
    let mut path = root.to_path_buf();
    for part in relative.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err("Path escapes project".into());
        }
        path.push(part);
        if let Ok(m) = fs::symlink_metadata(&path) {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if m.file_attributes() & 0x400 != 0 {
                    return Err("Reparse point is not allowed".into());
                }
            }
            if m.file_type().is_symlink() {
                return Err("Symbolic link is not allowed".into());
            }
        }
    }
    Ok(path)
}
fn read_json(path: &Path) -> Result<Value, String> {
    if fs::metadata(path).map_err(|e| e.to_string())?.len() > 4 * 1024 * 1024 {
        return Err("JSON exceeds 4 MiB".into());
    }
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
fn save_json(root: &Path, relative: &str, v: &Value, replace: bool) -> Result<(), String> {
    let path = safe_path(root, relative)?;
    let bytes = serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?;
    crate::atomic_fs::write_atomic(&path, &bytes, replace).map_err(|e| e.to_string())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub schema: String,
    pub kind: String,
    pub position: [f64; 2],
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Schema {
    pub schema_version: u32,
    pub id: String,
    pub kind: String,
    pub config: Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IntermediateModel {
    pub version: u32,
    pub manifest_hash: String,
    pub order: Vec<String>,
    pub schemas: Vec<Schema>,
    pub inputs: BTreeMap<String, String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Diagnostic {
    pub node: Option<String>,
    pub code: String,
    pub detail: String,
}
#[derive(Serialize)]
pub struct FlowState {
    pub manifest: Value,
    pub revision: String,
    pub nodes: Vec<Node>,
    pub schemas: Vec<Schema>,
    pub diagnostics: Vec<Diagnostic>,
    pub im: Option<IntermediateModel>,
}

pub fn initialize(
    root: &Path,
    name: &str,
    author: &str,
    description: &str,
    mod_type: &str,
    mode: &str,
) -> Result<FlowState, String> {
    if !["map", "code", "assets", "gameplay"].contains(&mod_type) {
        return Err("Unknown mod type".into());
    }
    if !["original", "whole-region", "generated", "half-coast", "assets"].contains(&mode) {
        return Err("Unknown workflow".into());
    }
    if (mod_type == "map") == (mode == "assets") {
        return Err("Workflow does not match mod type".into());
    }
    if author.trim().is_empty() || description.trim().is_empty() {
        return Err("Author and description are required".into());
    }
    let manifest_path = safe_path(root, "package.json")?;
    let previous = if manifest_path.exists() {
        read_json(&manifest_path)?
    } else {
        json!({})
    };
    if !previous.is_object() {
        return Err("Manifest must be an object".into());
    }
    if engine_manifest(&previous) {
        return Err("Project already has an engine workflow".into());
    }
    // Old callers may still request "generated". New projects always open the
    // current editor. Only existing saved graphs need the noise-height importer.
    if mod_type == "map" && mode == "generated" {
        let state = initialize_workflow(root, name, author, description, mod_type, "half-coast", Some(previous))?;
        let mut manifest = state.manifest;
        manifest["map_identity"] = map_recipe::new_identity(&manifest);
        save_json(root, "package.json", &manifest, true)?;
        let state = inspect(root)?;
        let mut draft = map_editor::defaults(1);
        draft.generation.mode = "noise".into();
        draft.generation.base = -850.;
        draft.generation.amplitude = 80.;
        draft.routes.retain(|r| r.kind == "highway");
        map_editor::save(root, &json!({"revision":state.revision,"draft":draft}))?;
        return inspect(root);
    }
    initialize_workflow(root, name, author, description, mod_type, mode, Some(previous))
}

/// Fresh asset projects already carry their metadata from the creation form.
pub(crate) fn initialize_new_asset_project(
    root: &Path,
    name: &str,
    author: &str,
    description: &str,
) -> Result<FlowState, String> {
    initialize_workflow(root, name, author, description, "assets", "assets", None)
}

fn initialize_workflow(
    root: &Path,
    name: &str,
    author: &str,
    description: &str,
    mod_type: &str,
    mode: &str,
    previous: Option<Value>,
) -> Result<FlowState, String> {
    let kinds: Vec<&str> = match mode {
        "half-coast" => vec!["map-recipe", "output"],
        "original" => vec![
            "map-source",
            "height-edit",
            "city-slots",
            "resources",
            "roads",
            "map-metadata",
            "output",
        ],
        "whole-region" => vec![
            "map-source",
            "city-slots",
            "coordinate-alignment",
            "resources",
            "map-metadata",
            "output",
        ],
        #[cfg(test)] // Reproduce a pre-migration saved graph.
        "generated" => vec![
            "map-source",
            "noise-height",
            "city-slots",
            "resources",
            "roads",
            "map-metadata",
            "output",
        ],
        _ if mod_type == "assets" => vec![
            "texture-input",
            "texture-input",
            "texture-input",
            "texture-input",
            "texture-input",
            "texture-input",
            "building-asset",
            "output",
        ],
        _ => vec!["static-resource", "output"],
    };
    let layout = ensure_project_layout(root, mod_type)?;
    let schema_dir = layout["schemas"].as_str().unwrap();
    for (i, kind) in kinds.iter().enumerate() {
        if safe_path(root, &format!("{schema_dir}/{kind}-{}.json", i + 1))?.exists() {
            return Err("Schema file already exists; initialization did not replace it".into());
        }
    }
    let mut nodes = vec![];
    let mut deps = BTreeMap::new();
    let mut schema_files = Vec::new();
    for (i, kind) in kinds.iter().enumerate() {
        let id = format!("{kind}-{}", i + 1);
        let schema = format!("{schema_dir}/{id}.json");
        let config = match *kind {
            "map-recipe" => map_recipe::default_config(),
            "map-source" => json!({"package":"","group":""}),
            "height-edit" => json!({"delta_meters":0}),
            #[cfg(test)]
            "noise-height" => {
                json!({"seed":1,"algorithm":"fbm-v1","input_mode":"noise","grayscale_asset":"","amplitude_meters":80,"wavelength_meters":2048,"octaves":5,"lacunarity":2.0,"persistence":0.5,"base_meters":-850,"water_level_meters":0})
            }
            "texture-input" => json!({"asset":"","slot":i}),
            "building-asset" => {
                json!({"asset":"","document":"","property":"","slot0":"texture-input-1","slot1":"texture-input-2","slot2":"texture-input-3","slot3":"texture-input-4","slot4":"texture-input-5","slot5":"texture-input-6"})
            }
            "static-resource" => json!({"asset":"","tgi":"","source_package":""}),
            "output" => json!({"file":"mod.package"}),
            "coordinate-alignment" => json!({"action":"configure"}),
            "map-metadata" => {
                json!({"action":if mode=="original"{"preserve"}else{"configure"},"region_name_zh_cn":"","region_name_en_us":"","region_description_zh_cn":"","region_description_en_us":"","selection_image":""})
            }
            "city-slots" => {
                json!({"action":if mode=="original"{"preserve"}else{"configure"},"enabled_city_ids":"","enabled_great_work_ids":""})
            }
            "resources" => {
                json!({"action":if mode=="original"{"preserve"}else{"configure"},"brush_asset":"","target":"coal","blend":"replace","strength":1.0})
            }
            _ => json!({"action":if mode=="original"{"preserve"}else{"configure"}}),
        };
        schema_files.push((
            schema.clone(),
            json!(Schema {
                schema_version: 1,
                id: id.clone(),
                kind: kind.to_string(),
                config
            }),
        ));
        deps.insert(
            id.clone(),
            if *kind == "building-asset" {
                (1..=6).map(|n| format!("texture-input-{n}")).collect()
            } else if i == 0 || *kind == "texture-input" {
                vec![]
            } else {
                vec![nodes.last().map(|n: &Node| n.id.clone()).unwrap()]
            },
        );
        nodes.push(Node {
            id,
            schema,
            kind: kind.to_string(),
            position: if *kind == "texture-input" {
                [40., i as f64 * 280. + 60.]
            } else if *kind == "building-asset" {
                [570., 400.]
            } else if mod_type == "assets" && mode == "assets" {
                [1120., 400.]
            } else {
                [(i % 3) as f64 * 290. + 40., (i / 3) as f64 * 210. + 60.]
            },
        });
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let replace_manifest = previous.is_some();
    let mut manifest = json!({"format":FORMAT,"manifest_version":2,"name":name,"version":"0.1.0","description":description,"author":author,"mod_type":mod_type,"origin":"openscp","created_at":now,"engine":{"enabled":true,"version":1},"workflow":mode,"nodes":nodes,"internal_dependencies":deps,"outer_dependencies":[],"resource_layout":layout});
    map_project::register(&mut manifest, &schema_files.iter().map(|(_, value)| serde_json::from_value::<Schema>(value.clone()).unwrap()).collect::<Vec<_>>());
    if let Some(previous) = previous {
        manifest["legacy_metadata"] = previous;
    }
    let mut created = Vec::new();
    let result = (|| {
        for (file, value) in &schema_files {
            save_json(root, file, value, false)?;
            created.push(safe_path(root, file)?);
        }
        save_json(root, "package.json", &manifest, replace_manifest)
    })();
    if let Err(error) = result {
        for path in created {
            let _ = fs::remove_file(path);
        }
        return Err(error);
    }
    let state = inspect(root);
    if !replace_manifest && state.is_err() {
        let _ = fs::remove_file(root.join("package.json"));
        for path in created {
            let _ = fs::remove_file(path);
        }
    }
    state
}

fn diagnostic(
    out: &mut Vec<Diagnostic>,
    node: Option<&str>,
    code: &str,
    detail: impl Into<String>,
) {
    out.push(Diagnostic {
        node: node.map(str::to_string),
        code: code.into(),
        detail: detail.into(),
    });
}
pub fn inspect(root: &Path) -> Result<FlowState, String> {
    let manifest = read_json(&safe_path(root, "package.json")?)?;
    let bytes = serde_json::to_vec(&manifest).unwrap();
    let mut revision = digest(&bytes);
    if !engine_manifest(&manifest) {
        return Ok(FlowState {
            manifest,
            revision,
            nodes: vec![],
            schemas: vec![],
            diagnostics: vec![],
            im: None,
        });
    }
    let nodes: Vec<Node> =
        serde_json::from_value(manifest["nodes"].clone()).map_err(|e| e.to_string())?;
    let deps: BTreeMap<String, Vec<String>> =
        serde_json::from_value(manifest["internal_dependencies"].clone())
            .map_err(|e| e.to_string())?;
    let mut diagnostics = vec![];
    let mut schemas = vec![];
    let mut ids = BTreeSet::new();
    let mut paths = BTreeSet::new();
    if nodes.len() > 128 {
        return Err("Workflow exceeds 128 nodes".into());
    }
    for field in ["name", "version", "description", "author"] {
        // Map projects may start with an empty optional description in the UI.
        if field == "description" && manifest["mod_type"] == "map" { continue; }
        if manifest[field].as_str().is_none_or(|x| x.trim().is_empty()) {
            diagnostic(
                &mut diagnostics,
                None,
                "metadata",
                format!("Missing {field}"),
            );
        }
    }
    for n in &nodes {
        if !ids.insert(n.id.clone()) || !paths.insert(n.schema.clone()) {
            diagnostic(
                &mut diagnostics,
                Some(&n.id),
                "duplicate",
                "Duplicate node or schema",
            );
        }
        match safe_path(root, &n.schema)
            .and_then(|p| read_json(&p))
            .and_then(|v| serde_json::from_value::<Schema>(v).map_err(|e| e.to_string()))
        {
            Ok(s) => {
                if s.id != n.id || s.kind != n.kind || s.schema_version != 1 {
                    diagnostic(
                        &mut diagnostics,
                        Some(&n.id),
                        "schema",
                        "Schema identity/version mismatch",
                    );
                }
                if manifest["mod_type"] == "map" && manifest["workflow"] == "generated"
                    && matches!(s.kind.as_str(), "map-source" | "city-slots" | "resources" | "roads" | "map-metadata") {
                    if let Err(detail) = map_8k::validate_import(&s) {
                        diagnostic(&mut diagnostics, Some(&s.id), "map_recipe", detail);
                    }
                } else {
                    validate_schema(root, &s, &mut diagnostics);
                }
                schemas.push(s);
            }
            Err(e) => diagnostic(&mut diagnostics, Some(&n.id), "schema", e),
        }
    }
    revision =
        digest(&serde_json::to_vec(&json!({"manifest":manifest,"schemas":schemas})).unwrap());
    for (id, parents) in &deps {
        if nodes.iter().any(|n| {
            &n.id == id
                && matches!(
                    n.kind.as_str(),
                    "map-source" | "static-resource" | "texture-input"
                )
        }) && !parents.is_empty()
            || parents
                .iter()
                .any(|parent| nodes.iter().any(|n| &n.id == parent && n.kind == "output"))
        {
            diagnostic(
                &mut diagnostics,
                Some(id),
                "dependency",
                "Source nodes cannot have inputs; output nodes cannot have consumers",
            );
        }
        if !ids.contains(id)
            || parents.iter().any(|p| !ids.contains(p) || p == id)
            || parents.iter().collect::<BTreeSet<_>>().len() != parents.len()
        {
            diagnostic(
                &mut diagnostics,
                Some(id),
                "dependency",
                "Unknown, duplicate or self dependency",
            );
        }
    }
    if deps.len() != ids.len() {
        diagnostic(
            &mut diagnostics,
            None,
            "dependency",
            "Every node must declare dependencies",
        );
    }
    let mut order = vec![];
    let mut done = BTreeSet::new();
    loop {
        let next = nodes.iter().find(|n| {
            !done.contains(&n.id)
                && deps
                    .get(&n.id)
                    .is_some_and(|p| p.iter().all(|p| done.contains(p)))
        });
        match next {
            Some(n) => {
                done.insert(n.id.clone());
                order.push(n.id.clone());
            }
            None => break,
        }
    }
    if done.len() != nodes.len() {
        diagnostic(
            &mut diagnostics,
            None,
            "cycle",
            "Dependencies contain a cycle or missing node",
        );
    }
    let outputs: Vec<_> = nodes.iter().filter(|n| n.kind == "output").collect();
    if outputs.len() != 1 {
        diagnostic(
            &mut diagnostics,
            None,
            "output",
            "Exactly one output is required",
        );
    } else {
        let mut reachable = BTreeSet::new();
        let mut pending = vec![outputs[0].id.clone()];
        while let Some(id) = pending.pop() {
            if reachable.insert(id.clone()) {
                pending.extend(deps.get(&id).cloned().unwrap_or_default());
            }
        }
        if reachable.len() != nodes.len() {
            diagnostic(
                &mut diagnostics,
                None,
                "disconnected",
                "Every node must reach the output",
            );
        }
    }
    if schemas.iter().filter(|s| s.kind == "map-source").count() > 1 {
        diagnostic(
            &mut diagnostics,
            None,
            "source",
            "Only one map source is supported per package",
        );
    }
    let height = schemas
        .iter()
        .filter(|s| matches!(s.kind.as_str(), "height-edit" | "noise-height"))
        .count();
    if height > 1 {
        diagnostic(
            &mut diagnostics,
            None,
            "conflict",
            "Multiple height writers conflict",
        );
    }
    if height > 0 && !schemas.iter().any(|s| s.kind == "map-source") {
        diagnostic(
            &mut diagnostics,
            None,
            "source",
            "Height node requires map source",
        );
    }
    for s in schemas
        .iter()
        .filter(|s| matches!(s.kind.as_str(), "height-edit" | "noise-height"))
    {
        let mut ancestors = BTreeSet::new();
        let mut pending = deps.get(&s.id).cloned().unwrap_or_default();
        while let Some(id) = pending.pop() {
            if ancestors.insert(id.clone()) {
                pending.extend(deps.get(&id).cloned().unwrap_or_default());
            }
        }
        if !schemas
            .iter()
            .any(|n| n.kind == "map-source" && ancestors.contains(&n.id))
        {
            diagnostic(
                &mut diagnostics,
                Some(&s.id),
                "source",
                "Map source must precede the height operation",
            );
        }
    }
    asset_inputs::validate_links(&schemas, &deps, &mut diagnostics);
    let recipes = schemas.iter().filter(|s| s.kind == "map-recipe").count();
    if recipes > 1 || (recipes > 0 && (manifest["mod_type"] != "map" || schemas.iter().any(|s| matches!(s.kind.as_str(), "height-edit" | "noise-height" | "map-source" | "resources" | "roads" | "city-slots" | "map-metadata")))) {
        diagnostic(&mut diagnostics,None,"map_recipe","A complete map recipe cannot be mixed with legacy map writers");
    }
    if height == 0
        && !schemas
            .iter()
            .any(|s| matches!(s.kind.as_str(), "static-resource" | "building-asset" | "map-recipe"))
    {
        diagnostic(
            &mut diagnostics,
            None,
            "empty",
            "No resource-producing node",
        );
    }
    let generated = manifest["mod_type"] == "map" && manifest["workflow"] == "generated";
    if generated && !schemas.iter().any(|s| s.kind == "noise-height") {
        diagnostic(&mut diagnostics, None, "map_recipe", "Missing saved generation settings");
    }
    let mut inputs = map_project::validate(root, &manifest, &schemas, &mut diagnostics);
    inputs.extend(map_editor::inspect_inputs(root,&manifest,&schemas,&mut diagnostics));
    if diagnostics.is_empty() {
        for s in &schemas {
            let path = match s.kind.as_str() {
                "map-source" if !generated => Some(PathBuf::from(s.config["package"].as_str().unwrap())),
                "static-resource" | "building-asset" => {
                    Some(safe_path(root, s.config["asset"].as_str().unwrap())?)
                }
                "noise-height" if s.config["input_mode"] == "grayscale" => Some(safe_path(
                    root,
                    s.config["grayscale_asset"].as_str().unwrap(),
                )?),
                _ => None,
            };
            if let Some(path) = path {
                match file_digest(&path) {
                    Ok(hash) => {
                        inputs.insert(s.id.clone(), hash);
                    }
                    Err(e) => diagnostic(&mut diagnostics, Some(&s.id), "input", e),
                }
            }
        }
    }
    let im = diagnostics.is_empty().then(|| IntermediateModel {
        version: 1,
        manifest_hash: revision.clone(),
        order,
        schemas: schemas.clone(),
        inputs,
    });
    Ok(FlowState {
        manifest,
        revision,
        nodes,
        schemas,
        diagnostics,
        im,
    })
}
fn validate_schema(root: &Path, s: &Schema, out: &mut Vec<Diagnostic>) {
    let error = match s.kind.as_str() {
        "map-recipe" => {
            if let Err(error) = map_recipe::validate(&s.config) {diagnostic(out,Some(&s.id),"map_recipe",error);}
            None
        }
        "texture-input" | "building-asset" => asset_inputs::validate(root, s),
        "map-source" => {
            let p = s.config["package"].as_str().unwrap_or("");
            let group = s.config["group"].as_str().unwrap_or("");
            if !Path::new(p).is_file()
                || u32::from_str_radix(group.trim_start_matches("0x"), 16).is_err()
            {
                Some("Select a source package and region group")
            } else {
                let group = u32::from_str_radix(group.trim_start_matches("0x"), 16).unwrap();
                match dbpf::Package::open(p) {
                    Ok(package)
                        if package
                            .entries()
                            .iter()
                            .filter(|e| {
                                e.id.type_id == sc_properties::region_write::F0_TYPE_ID
                                    && e.id.group == group
                            })
                            .count()
                            == sc_properties::region_write::TILES_PER_REGION =>
                    {
                        None
                    }
                    _ => Some("Source must contain all 341 height tiles for the selected region"),
                }
            }
        }
        "height-edit" => {
            if s.config["delta_meters"]
                .as_f64()
                .is_some_and(|v| v.is_finite() && v.abs() <= 1024.)
            {
                None
            } else {
                Some("Height delta must be between -1024 and 1024 metres")
            }
        }
        "noise-height" => {
            if s.config["seed"]
                .as_u64()
                .is_some_and(|v| v <= u32::MAX as u64)
                && s.config["amplitude_meters"]
                    .as_f64()
                    .is_some_and(|v| (0.0..=1024.).contains(&v))
                && s.config["wavelength_meters"]
                    .as_f64()
                    .is_some_and(|v| (16.0..=32768.).contains(&v))
                && s.config["base_meters"]
                    .as_f64()
                    .is_some_and(|v| (-1024.0..=1023.).contains(&v))
                && s.config["algorithm"]
                    .as_str()
                    .is_some_and(|v| v == "fbm-v1")
                && s.config["input_mode"]
                    .as_str()
                    .is_some_and(|v| v == "noise" || v == "grayscale")
                && s.config["octaves"]
                    .as_u64()
                    .is_some_and(|v| (1..=12).contains(&v))
                && s.config["lacunarity"]
                    .as_f64()
                    .is_some_and(|v| (1.0..=4.0).contains(&v))
                && s.config["persistence"]
                    .as_f64()
                    .is_some_and(|v| (0.05..=1.0).contains(&v))
                && s.config["water_level_meters"]
                    .as_f64()
                    .is_some_and(|v| (-1024.0..=1023.).contains(&v))
            {
                if s.config["input_mode"] == "grayscale" {
                    let asset = s.config["grayscale_asset"].as_str().unwrap_or("");
                    if asset.is_empty() || !safe_path(root, asset).is_ok_and(|p| p.is_file()) {
                        Some("Select a project-relative grayscale height image")
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                Some("Invalid fBm parameters (algorithm, octaves, lacunarity or persistence)")
            }
        }
        "static-resource" => {
            if safe_path(root, s.config["asset"].as_str().unwrap_or("")).is_ok_and(|p| p.is_file())
                && parse_tgi(s.config["tgi"].as_str().unwrap_or("")).is_ok()
            {
                None
            } else {
                Some("Select an existing project asset and valid TGI")
            }
        }
        "output" => {
            if s.config["file"].as_str().is_some_and(|f| {
                !f.contains(['/', '\\', ':']) && f.ends_with(".package") && f.len() > 8
            }) {
                None
            } else {
                Some("Output must be a .package filename")
            }
        }
        "city-slots" | "resources" | "roads" | "map-metadata" => {
            if s.config["action"] == "preserve" {
                None
            } else {
                Some(
                    "This editor is not yet verified for writing; preserve source data or leave the workflow blocked",
                )
            }
        }
        "coordinate-alignment" => {
            Some("Whole-region simulation alignment requires game validation before building")
        }
        _ => Some("Unsupported node kind"),
    };
    if let Some(e) = error {
        diagnostic(out, Some(&s.id), "configuration", e);
    }
}
fn parse_tgi(tgi: &str) -> Result<dbpf::ResourceId, String> {
    let v: Vec<_> = tgi
        .split(':')
        .map(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16))
        .collect();
    if v.len() != 3 || v.iter().any(Result::is_err) {
        return Err("TGI must be TYPE:GROUP:INSTANCE".into());
    }
    Ok(dbpf::ResourceId {
        type_id: v[0].clone().unwrap(),
        group: v[1].clone().unwrap(),
        instance: v[2].clone().unwrap(),
    })
}

pub fn save_node(root: &Path, revision: &str, schema: Schema) -> Result<FlowState, String> {
    let state = inspect(root)?;
    if state.revision != revision {
        return Err("Project changed; refresh before saving".into());
    }
    let node = state
        .nodes
        .iter()
        .find(|n| n.id == schema.id && n.kind == schema.kind)
        .ok_or("Unknown schema node")?;
    if schema.schema_version != 1 {
        return Err("Unsupported schema version".into());
    }
    let mut manifest = state.manifest;
    // Content-addressed schema revisions make package.json the atomic commit point.
    let value = json!(schema);
    let hash = digest(&serde_json::to_vec(&value).unwrap());
    let mod_type = manifest["mod_type"].as_str().ok_or("Missing mod type")?;
    let layout = ensure_project_layout(root, mod_type)?;
    let file = format!(
        "{}/{}-{}.json",
        layout["schemas"].as_str().unwrap(),
        node.kind,
        &hash[..16]
    );
    manifest["resource_layout"] = layout;
    let target = safe_path(root, &file)?;
    if !target.exists() {
        save_json(root, &file, &value, false)?;
    } else if read_json(&target)? != value {
        return Err("Schema revision content differs".into());
    }
    for n in manifest["nodes"].as_array_mut().ok_or("Missing nodes")? {
        if n["id"] == schema.id {
            n["schema"] = json!(file);
        }
    }
    let mut schemas = state.schemas;
    schemas.retain(|s| s.id != schema.id);
    schemas.push(schema);
    manifest["outer_dependencies"]=json!(schemas.iter().filter_map(|s|{
        if s.kind=="map-source" {Some(json!({"node":s.id,"source_package":s.config["package"],"group":s.config["group"],"type":"03E421F0"}))}
        else if s.kind=="static-resource" {Some(json!({"node":s.id,"source_package":s.config["source_package"],"tgi":s.config["tgi"]}))}else{None}
    }).collect::<Vec<_>>());
    map_project::register(&mut manifest, &schemas);
    save_json(root, "package.json", &manifest, true)?;
    inspect(root)
}

pub fn build(root: &Path, requested: &IntermediateModel) -> Result<Value, String> {
    if read_json(&root.join("package.json"))?.get("map_editor").is_some() {
        map_editor::ensure_build_dimensions(&map_editor::draft(root)?)?;
    }
    let state = inspect(root)?;
    let im = state
        .im
        .ok_or("Workflow is incomplete; validate before building")?;
    if serde_json::to_value(&im).unwrap() != serde_json::to_value(requested).unwrap() {
        return Err("Build plan is stale; validate again".into());
    }
    let mut entries = vec![];
    let source = im.schemas.iter().find(|s| s.kind == "map-source");
    let mut recipe_ui = Vec::new();
    let mut native_8k = None;
    let mut has_map_recipe = false;
    for id in &im.order {
        let s = im
            .schemas
            .iter()
            .find(|s| &s.id == id)
            .ok_or("Missing schema")?;
        match s.kind.as_str() {
            "map-recipe" | "noise-height" => {
                let recipe = map_8k::recipe(s, &im.schemas);
                let generated = (s.kind == "noise-height").then_some(&s.config);
                let is_8k = if state.manifest.get("map_editor").is_some() {
                    let seed = recipe.config["seed"].as_u64().unwrap_or(523) as u32;
                    map_editor::is_expanded_8k(&map_editor::load(root, &state.manifest, seed)?)
                } else {
                    true
                };
                let built = map_recipe::build_draft(&recipe, &state.manifest, generated, root)?;
                let mut built = map_recipe::project_identity(&recipe, &state.manifest, built)?;
                if is_8k {
                    native_8k = Some(map_8k::finalize(root, &recipe, &state.manifest, &mut built)?);
                }
                map_recipe::apply_region_totals(&state.manifest, &mut built)?;
                has_map_recipe = true;
                entries.extend(dbpf::memory::entries(&built.map).map_err(|e|e.to_string())?);
                recipe_ui = built.ui;
            }
            "building-asset" => {
                let p = safe_path(root, s.config["asset"].as_str().unwrap())?;
                let package = dbpf::Package::open(p).map_err(|e| e.to_string())?;
                for entry in package.entries() {
                    if entry.decompressed_size > 128 * 1024 * 1024 {
                        return Err("Resource exceeds 128 MiB".into());
                    }
                    entries.push(dbpf::OverlayEntry::new(
                        entry.id,
                        package.read(entry).map_err(|e| e.to_string())?,
                    ));
                }
            }
            "static-resource" => {
                let p = safe_path(root, s.config["asset"].as_str().unwrap())?;
                if fs::metadata(&p).map_err(|e| e.to_string())?.len() > 128 * 1024 * 1024 {
                    return Err("Asset exceeds 128 MiB".into());
                }
                entries.push(dbpf::OverlayEntry::new(
                    parse_tgi(s.config["tgi"].as_str().unwrap())?,
                    fs::read(p).map_err(|e| e.to_string())?,
                ));
            }
            "height-edit" => {
                let src = source.ok_or("Missing map source")?;
                let pkg = dbpf::Package::open(src.config["package"].as_str().unwrap())
                    .map_err(|e| e.to_string())?;
                let group = u32::from_str_radix(
                    src.config["group"]
                        .as_str()
                        .unwrap()
                        .trim_start_matches("0x"),
                    16,
                )
                .map_err(|e| e.to_string())?;
                let mut heights = sc_properties::region_write::read_region_field(&pkg, group)?;
                for h in &mut heights {
                    let z = *h as f64 / 32. - 1024. + s.config["delta_meters"].as_f64().unwrap();
                    *h = ((z + 1024.) * 32.).round().clamp(0., 65535.) as u16;
                }
                let bytes =
                    sc_properties::region_write::build_heightmap_overlay(&pkg, group, &heights)?;
                // Parse the engine output before assembling the final overlay.
                let nonce = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                let staging = safe_path(
                    root,
                    &format!(".openscp-height-{}-{nonce}.package", std::process::id()),
                )?;
                crate::atomic_fs::write_atomic(&staging, &bytes, false)
                    .map_err(|e| e.to_string())?;
                let result = (|| {
                    let p = dbpf::Package::open(&staging).map_err(|e| e.to_string())?;
                    for e in p.entries() {
                        entries.push(dbpf::OverlayEntry::new(
                            e.id,
                            p.read(e).map_err(|e| e.to_string())?,
                        ));
                    }
                    Ok::<(), String>(())
                })();
                let _ = fs::remove_file(staging);
                result?;
            }
            _ => {}
        }
    }
    if entries.is_empty() {
        return Err("Build produced no resources".into());
    }
    for s in &im.schemas {
        let path = match s.kind.as_str() {
            "map-source" if state.manifest["workflow"] != "generated" => Some(PathBuf::from(s.config["package"].as_str().unwrap())),
            "static-resource" | "building-asset" => {
                Some(safe_path(root, s.config["asset"].as_str().unwrap())?)
            }
            "noise-height" if s.config["input_mode"] == "grayscale" => Some(safe_path(root, s.config["grayscale_asset"].as_str().unwrap())?),
            _ => None,
        };
        if let Some(path) = path {
            if im.inputs.get(&s.id) != Some(&file_digest(&path)?) {
                return Err("Source changed during build; validate again".into());
            }
        }
    }
    let current_manifest = read_json(&safe_path(root, "package.json")?)?;
    let mut dependency_diagnostics = Vec::new();
    let current_dependencies = map_project::validate(root, &current_manifest, &im.schemas, &mut dependency_diagnostics);
    if !dependency_diagnostics.is_empty() || current_dependencies.iter().any(|(key, hash)| im.inputs.get(key) != Some(hash)) {
        return Err("Map dependency changed during build; validate again".into());
    }
    let latest=inspect(root)?;
    if serde_json::to_value(&latest.im).unwrap()!=json!(Some(&im)) {return Err("Project changed during build; validate again".into());}
    let bytes = if has_map_recipe {sc_map::half_coast::write_overlay(&entries)?} else {dbpf::write_uncompressed_overlay(&entries).map_err(|e| e.to_string())?};
    let hash = digest(&bytes);
    let dir = safe_path(root, &format!("build/{}", &hash[..16]))?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let output = im
        .schemas
        .iter()
        .find(|s| s.kind == "output")
        .unwrap()
        .config["file"]
        .as_str()
        .unwrap();
    let relative = format!("build/{}/{output}", &hash[..16]);
    let path = safe_path(root, &relative)?;
    if path.exists() {
        if fs::read(&path).map_err(|e| e.to_string())? != bytes {
            return Err("Existing artifact differs".into());
        }
    } else {
        crate::atomic_fs::write_atomic(&path, &bytes, false).map_err(|e| e.to_string())?;
    }
    let check = dbpf::Package::open(&path).map_err(|e| e.to_string())?;
    if let Some(identity)=state.manifest.get("map_identity") {
        sc_map::identity::verify(&check,
            identity["template"].as_str().ok_or("mapEditor.invalidMapIdentity")?,
            identity["region"].as_str().ok_or("mapEditor.invalidMapIdentity")?)?;
    } else if has_map_recipe {
        let templates = sc_properties::region_3d::parse_region_templates(&check);
        let region = templates.iter().find(|t| t.name == "OpenSCPHalfCoast")
            .ok_or("mapEditor.invalidMapIdentity")?;
        for (uid, _, _, _) in &region.cities {
            sc_properties::region_authoring::city_zoom::verify(&check, &region.name, uid)?;
        }
    }
    if check.entries().len() != entries.len() {
        return Err("Output readback failed".into());
    }
    for entry in check.entries() {
        let expected = entries
            .iter()
            .find(|e| e.id == entry.id)
            .ok_or("Unexpected output resource")?;
        if check.read(entry).map_err(|e| e.to_string())? != expected.data {
            return Err("Output payload readback failed".into());
        }
    }
    let mut shared_ui = Vec::new();
    for resource in &recipe_ui {
        let resource_hash = digest(&resource.data);
        let name = format!("build/{}/shared-ui/{:08X}-{}.js", &hash[..16], resource.id.instance, &resource_hash[..16]);
        let target = safe_path(root,&name)?;
        fs::create_dir_all(target.parent().ok_or("Missing UI output parent")?).map_err(|e|e.to_string())?;
        if target.exists() {if fs::read(&target).map_err(|e|e.to_string())?!=resource.data {return Err("Existing shared UI differs".into());}}
        else {crate::atomic_fs::write_atomic(&target,&resource.data,false).map_err(|e|e.to_string())?;}
        shared_ui.push(json!({"path":name,"sha256":digest(&resource.data),"tgi":format!("{:08X}:{:08X}:{:08X}",resource.id.type_id,resource.id.group,resource.id.instance)}));
    }
    let map_runtime=sc_map::runtime_contract::inspect(&check)?;
    let mut record = json!({"im":im,"map_runtime":map_runtime,"shared_ui":shared_ui,"artifact":relative,"sha256":hash,"resources":entries.iter().map(|e|format!("{:08X}:{:08X}:{:08X}",e.id.type_id,e.id.group,e.id.instance)).collect::<Vec<_>>()});
    if let Some(receipt) = native_8k {
        if receipt.map_sha256 != hash || receipt.cities != map_runtime {
            return Err("Native 8K output differs from processor receipt".into());
        }
        record["native8k"] = json!(receipt);
    }
    save_json(
        root,
        &format!("build/{}/build.json", &hash[..16]),
        &record,
        true,
    )?;
    Ok(json!({"path":path,"sha256":hash,"resourceCount":entries.len(),"mapRuntime":map_runtime}))
}
/// Seeded gradient Perlin noise, sampled in continuous world coordinates.
fn noise(x: f64, y: f64, seed: u32) -> f64 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let dx = x - x.floor();
    let dy = y - y.floor();
    let gradient = |ix: i32, iy: i32, px: f64, py: f64| {
        let mut h =
            (ix as u32).wrapping_mul(0x9E3779B9) ^ (iy as u32).wrapping_mul(0x85EBCA6B) ^ seed;
        h ^= h >> 16;
        h = h.wrapping_mul(0x7FEB352D);
        match h & 3 {
            0 => px + py,
            1 => px - py,
            2 => -px + py,
            _ => -px - py,
        }
    };
    let fade = |v: f64| v * v * v * (v * (v * 6. - 15.) + 10.);
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    lerp(
        lerp(
            gradient(xi, yi, dx, dy),
            gradient(xi + 1, yi, dx - 1., dy),
            fade(dx),
        ),
        lerp(
            gradient(xi, yi + 1, dx, dy - 1.),
            gradient(xi + 1, yi + 1, dx - 1., dy - 1.),
            fade(dx),
        ),
        fade(dy),
    )
}

fn fbm(mut x: f64, mut y: f64, seed: u32, octaves: u32, lacunarity: f64, persistence: f64) -> f64 {
    let mut value = 0.0;
    let mut amplitude = 1.0;
    let mut total = 0.0;
    for octave in 0..octaves {
        value += noise(x, y, seed.wrapping_add(octave.wrapping_mul(0x9E37_79B9))) * amplitude;
        total += amplitude;
        x *= lacunarity;
        y *= lacunarity;
        amplitude *= persistence;
    }
    if total == 0.0 { 0.0 } else { value / total }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "openscp-flow-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn asset(&self) -> FlowState {
            fs::write(self.0.join("asset.bin"), b"original resource payload").unwrap();
            let state = initialize(
                &self.0,
                "Example",
                "Author",
                "Description",
                "gameplay",
                "assets",
            )
            .unwrap();
            let mut schema = state.schemas[0].clone();
            schema.config =
                json!({"asset":"asset.bin","tgi":"12345678:00000000:00000001","source_package":""});
            save_node(&self.0, &state.revision, schema).unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn menu_image_preview_reads_uploaded_jpeg_and_bound_legacy_png() {
        let f = Fixture::new();
        let source = f.0.join("source.png");
        let write_source = |color| {
            image::RgbImage::from_pixel(2, 2, image::Rgb(color))
                .save(&source)
                .unwrap();
        };
        let upload = || {
            dispatch(
                &f.0,
                "Example",
                "import-menu-image",
                json!({"kind": "marquee", "path": source}),
                None,
            )
            .unwrap()
        };
        let preview = |asset: &Value| {
            dispatch(
                &f.0,
                "Example",
                "read-menu-image",
                json!({"kind": "marquee", "asset": asset}),
                None,
            )
            .unwrap()
        };
        write_source([255, 0, 0]);
        let uploaded = upload();
        let jpeg = preview(&uploaded["asset"]);
        assert_eq!(jpeg["asset"], uploaded["asset"]);
        assert_eq!(
            jpeg["data"],
            format!(
                "data:image/jpeg;base64,{}",
                uploaded["base64"].as_str().unwrap()
            )
        );

        let legacy = "assets/images/menu-marquee.png";
        fs::copy(&source, f.0.join(legacy)).unwrap();
        assert!(
            preview(&json!(legacy))["data"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        assert_eq!(preview(&Value::Null), jpeg);

        write_source([0, 0, 255]);
        let replaced = upload();
        assert_eq!(replaced["asset"], uploaded["asset"]);
        assert_ne!(preview(&replaced["asset"])["data"], jpeg["data"]);
    }

    #[test]
    fn builds_real_dbpf_and_rejects_changed_inputs() {
        let f = Fixture::new();
        let state = f.asset();
        let im = state.im.unwrap();
        let result = build(&f.0, &im).unwrap();
        let path = Path::new(result["path"].as_str().unwrap());
        let package = dbpf::Package::open(path).unwrap();
        assert_eq!(package.entries().len(), 1);
        assert_eq!(
            package.read(&package.entries()[0]).unwrap(),
            b"original resource payload"
        );
        drop(package);
        assert_eq!(result, build(&f.0, &im).unwrap());
        fs::write(f.0.join("asset.bin"), b"edited asset").unwrap();
        assert!(build(&f.0, &im).unwrap_err().contains("stale"));
    }

    fn verify_native_asset_flow(source: &Path) {
        let f = Fixture::new();
        let state = initialize(&f.0, "Native", "A", "D", "assets", "assets").unwrap();
        assert_eq!(
            state
                .schemas
                .iter()
                .filter(|s| s.kind == "texture-input")
                .count(),
            6
        );
        let imported = asset_inputs::import(&f.0, &json!({"path": source}), None).unwrap();
        let mut building = state
            .schemas
            .iter()
            .find(|s| s.kind == "building-asset")
            .unwrap()
            .clone();
        building.config["asset"] = imported["asset"].clone();
        let state = save_node(&f.0, &state.revision, building.clone()).unwrap();
        assert!(
            state.im.is_some(),
            "{:?}",
            serde_json::to_value(&state.diagnostics)
        );
        let result = build(&f.0, state.im.as_ref().unwrap()).unwrap();
        let original = dbpf::Package::open(source).unwrap();
        let rebuilt = dbpf::Package::open(result["path"].as_str().unwrap()).unwrap();
        assert_eq!(original.entries().len(), rebuilt.entries().len());
        for entry in original.entries() {
            let output = rebuilt.entries().iter().find(|e| e.id == entry.id).unwrap();
            assert_eq!(original.read(entry).unwrap(), rebuilt.read(output).unwrap());
        }
        building.config["document"] = json!("{\"$schema\":\"openscp.lot-asset/1\"}");
        let edited = save_node(&f.0, &state.revision, building.clone()).unwrap();
        assert!(
            edited.im.is_none(),
            "Uncompiled edits must not silently build the source"
        );
        building.config["document"] = json!("");
        building.config["slot2"] = json!("missing-input");
        let broken = save_node(&f.0, &edited.revision, building).unwrap();
        assert!(broken.im.is_none());
        assert!(asset_inputs::describe(&f.0, "../escape.package").is_err());
    }
    #[test]
    fn native_asset_flow_preserves_all_resources_and_blocks_uncompiled_edits() {
        let f = Fixture::new();
        let bytes = dbpf::write_uncompressed_overlay(&[
            dbpf::OverlayEntry::new(
                parse_tgi("00B1B104:40E1C000:8357B87F").unwrap(),
                b"property",
            ),
            dbpf::OverlayEntry::new(parse_tgi("2F4E681B:00000000:89435924").unwrap(), b"model"),
            dbpf::OverlayEntry::new(parse_tgi("3F8662EA:00000000:00000001").unwrap(), b"script"),
        ])
        .unwrap();
        let source = f.0.join("native.package");
        fs::write(&source, bytes).unwrap();
        verify_native_asset_flow(&source);
    }
    #[test]
    #[ignore = "requires SC_FLOW_ASSET_PACKAGE pointing to a community asset package"]
    fn community_asset_package_roundtrip() {
        verify_native_asset_flow(Path::new(&std::env::var("SC_FLOW_ASSET_PACKAGE").unwrap()));
    }
    #[test]
    fn recognizes_only_explicit_supported_manifests() {
        let f = Fixture::new();
        let mut value = f.asset().manifest;
        assert!(engine_manifest(&value));
        value["engine"]["version"] = json!(2);
        assert!(!engine_manifest(&value));
        value["engine"]["version"] = json!(1);
        value["origin"] = json!("community");
        assert!(!engine_manifest(&value));
        assert!(!engine_manifest(&json!({"generator":"openscp"})));
    }

    #[test]
    fn resource_layout_is_typed_and_preserves_existing_files() {
        for (kind, folder) in [
            ("map", "assets/maps/heightmaps"),
            ("code", "scripts"),
            ("assets", "assets/models"),
            ("gameplay", "assets/tuning"),
        ] {
            let f = Fixture::new();
            let layout = ensure_project_layout(&f.0, kind).unwrap();
            assert!(f.0.join(folder).is_dir());
            assert!(f.0.join(format!("schemas/{kind}")).is_dir());
            let asset = f.0.join(folder).join("keep.bin");
            fs::write(&asset, b"preserve").unwrap();
            assert_eq!(ensure_project_layout(&f.0, kind).unwrap(), layout);
            assert_eq!(fs::read(asset).unwrap(), b"preserve");
        }
    }

    #[test]
    fn new_asset_project_opens_with_the_same_workflow_as_an_enabled_asset_project() {
        let fresh = Fixture::new();
        let legacy = Fixture::new();
        let new = initialize_new_asset_project(&fresh.0, "New Asset", "", "").unwrap();
        let enabled = initialize(&legacy.0, "Legacy Asset", "Artist", "A building", "assets", "assets").unwrap();
        assert!(engine_manifest(&new.manifest));
        assert_eq!(new.manifest["author"], "");
        assert_eq!(new.manifest["description"], "");
        assert!(new.manifest.get("legacy_metadata").is_none());
        for field in ["engine", "mod_type", "workflow", "nodes", "internal_dependencies", "resource_layout"] {
            assert_eq!(new.manifest[field], enabled.manifest[field], "{field}");
        }
        assert_eq!(json!(new.schemas), json!(enabled.schemas));
        let reopened = inspect(&fresh.0).unwrap();
        assert_eq!(reopened.revision, new.revision);
        assert_eq!(reopened.nodes.len(), 8);
        let building = reopened.schemas.iter().find(|schema| schema.kind == "building-asset").unwrap();
        assert_eq!(building.config["asset"], "");
        assert!(reopened.im.is_none());
    }

    #[test]
    fn new_asset_project_never_overwrites_an_existing_manifest() {
        let f = Fixture::new();
        let previous = br#"{"name":"Existing asset"}"#;
        fs::write(f.0.join("package.json"), previous).unwrap();
        assert!(initialize_new_asset_project(&f.0, "New Asset", "", "").is_err());
        assert_eq!(fs::read(f.0.join("package.json")).unwrap(), previous);
        assert_eq!(fs::read_dir(f.0.join("schemas/assets")).unwrap().count(), 0);
    }

    #[test]
    fn source_and_output_cannot_be_used_as_intermediate_nodes() {
        let f = Fixture::new();
        let state = f.asset();
        let mut manifest = state.manifest;
        let source = state.nodes[0].id.clone();
        let output = state.nodes[1].id.clone();
        manifest["internal_dependencies"][&source] = json!([output]);
        save_json(&f.0, "package.json", &manifest, true).unwrap();
        assert!(
            inspect(&f.0)
                .unwrap()
                .diagnostics
                .iter()
                .any(|d| d.detail.contains("Source nodes cannot"))
        );
    }
    #[test]
    fn external_schema_edits_invalidate_save_revision() {
        let f = Fixture::new();
        let state = f.asset();
        let mut schema = state.schemas[0].clone();
        schema.config["tgi"] = json!("12345678:00000000:00000002");
        save_json(&f.0, &state.nodes[0].schema, &json!(schema), true).unwrap();
        assert!(save_node(&f.0, &state.revision, schema).is_err());
    }
    #[test]
    fn cycles_and_disconnected_nodes_block_builds() {
        let f = Fixture::new();
        let state = f.asset();
        let mut manifest = state.manifest;
        let first = &state.nodes[0].id;
        let last = &state.nodes[1].id;
        manifest["internal_dependencies"][first] = json!([last]);
        save_json(&f.0, "package.json", &manifest, true).unwrap();
        let inspected = inspect(&f.0).unwrap();
        assert!(inspected.im.is_none());
        assert!(inspected.diagnostics.iter().any(|d| d.code == "cycle"));
        manifest["internal_dependencies"][first] = json!([]);
        manifest["internal_dependencies"][last] = json!([]);
        save_json(&f.0, "package.json", &manifest, true).unwrap();
        assert!(
            inspect(&f.0)
                .unwrap()
                .diagnostics
                .iter()
                .any(|d| d.code == "disconnected")
        );
    }
    #[test]
    fn protects_paths_and_existing_manifests() {
        let f = Fixture::new();
        for path in [
            "../escape",
            "/absolute",
            "C:/absolute",
            "a\\b",
            "a//b",
            "a/./b",
        ] {
            assert!(safe_path(&f.0, path).is_err());
        }
        fs::write(f.0.join("package.json"), b"broken json").unwrap();
        assert!(initialize(&f.0, "Name", "A", "D", "assets", "assets").is_err());
        assert_eq!(fs::read(f.0.join("package.json")).unwrap(), b"broken json");
        fs::write(
            f.0.join("package.json"),
            br#"{"custom":{"license":"community"}}"#,
        )
        .unwrap();
        let state = initialize(&f.0, "Name", "A", "D", "assets", "assets").unwrap();
        assert_eq!(
            state.manifest["legacy_metadata"]["custom"]["license"],
            "community"
        );
    }
    #[test]
    fn detects_actual_overrides_not_new_tgis() {
        let mods = Fixture::new();
        let game = Fixture::new();
        let id = parse_tgi("12345678:00000000:00000001").unwrap();
        let source =
            dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(id, b"source")]).unwrap();
        fs::write(game.0.join("source.package"), source).unwrap();
        let overlay = dbpf::write_uncompressed_overlay(&[
            dbpf::OverlayEntry::new(id, b"override"),
            dbpf::OverlayEntry::new(parse_tgi("12345678:00000000:00000002").unwrap(), b"new"),
        ])
        .unwrap();
        fs::write(mods.0.join("mod.package"), overlay).unwrap();
        let result = detect_overrides(&mods.0, Some(&game.0));
        assert_eq!(result["status"], "complete");
        assert_eq!(result["mappings"].as_array().unwrap().len(), 1);
        assert_eq!(detect_overrides(&mods.0, None)["status"], "unavailable");
    }
    #[test]
    fn unsupported_map_operations_cannot_build() {
        let f = Fixture::new();
        let state = initialize(&f.0, "Map", "A", "D", "map", "whole-region").unwrap();
        assert!(state.im.is_none());
        assert!(
            state
                .diagnostics
                .iter()
                .any(|d| d.node.as_deref() == Some("coordinate-alignment-3"))
        );
    }
    #[test]
    fn noise_is_continuous_and_seeded() {
        assert_eq!(noise(2.5, 3.75, 42), noise(2.5, 3.75, 42));
        assert!((noise(1. - 1e-7, 0.4, 42) - noise(1. + 1e-7, 0.4, 42)).abs() < 1e-5);
        assert_ne!(noise(0.31, 0.73, 42), noise(0.31, 0.73, 43));
    }

    #[test]
    fn fbm_is_reproducible_and_normalized() {
        let a = fbm(0.31, 0.73, 42, 5, 2.0, 0.5);
        assert_eq!(a, fbm(0.31, 0.73, 42, 5, 2.0, 0.5));
        assert!((-1.0..=1.0).contains(&a));
        assert_ne!(a, fbm(0.31, 0.73, 43, 5, 2.0, 0.5));
    }

    /// Opt-in integration test: retail packages remain outside the repository.
    #[test]
    #[ignore = "requires SC_FLOW_MAP_PATH containing Titan Gorge"]
    fn retail_map_flow_builds_all_height_tiles() {
        let source = std::env::var("SC_FLOW_MAP_PATH").expect("SC_FLOW_MAP_PATH");
        let f = Fixture::new();
        let state = initialize(&f.0, "Map", "A", "D", "map", "original").unwrap();
        let mut schema = state.schemas[0].clone();
        schema.config = json!({"package":source,"group":"C04182E4"});
        let state = save_node(&f.0, &state.revision, schema).unwrap();
        assert!(state.diagnostics.is_empty(), "{:?}", state.diagnostics);
        let result = build(&f.0, &state.im.unwrap()).unwrap();
        assert_eq!(result["resourceCount"], 341);
        let output = dbpf::Package::open(result["path"].as_str().unwrap()).unwrap();
        let input = dbpf::Package::open(&source).unwrap();
        let titan = sc_properties::region_write::solve_f0_pyramid(&input, 0xC04182E4).unwrap();
        assert_eq!(titan.levels[0][0][0], 0x7ADCBE88);
        let reference = sc_properties::region_write::solve_f0_pyramid(&input, 0xBEAF0510).unwrap();
        assert_eq!(
            titan.levels, reference.levels,
            "Shared retail tile IDs must retain the same positions across regions"
        );
        let original = sc_properties::region_write::read_region_field(&input, 0xC04182E4).unwrap();
        let actual = sc_properties::region_write::read_region_field(&output, 0xC04182E4).unwrap();
        assert_eq!(original, actual);
        println!(
            "Retail Flow -> IM -> DBPF: 341 tiles; 4096² height samples unchanged with zero delta"
        );
    }
}

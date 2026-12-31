use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

include!("io.rs");
include!("schema.rs");
pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

mod map_project {
    use super::*;
    include!("registry.rs");
}

#[allow(dead_code)]
mod map_editor {
    use super::*;
    use base64::Engine;
    use std::io::Cursor;
    include!("document.rs");
    include!("preview_png.rs");
}
#[allow(dead_code)]
#[path = "map_editor_generation.rs"]
mod map_editor_generation;
#[allow(dead_code)]
#[path = "map_editor_terrain.rs"]
mod map_editor_terrain;
#[allow(dead_code)]
#[path = "map_exits.rs"]
mod map_exits;
#[allow(dead_code)]
#[path = "map_gray.rs"]
mod map_gray;
#[allow(dead_code)]
#[path = "map_ground_routes.rs"]
mod map_ground_routes;
#[allow(dead_code)]
#[path = "map_route_smoothing.rs"]
mod map_route_smoothing;
#[allow(dead_code)]
#[path = "map_shore.rs"]
mod map_shore;

pub use map_editor::Route;

impl Route {
    /// Match map_ground_routes::compile before terrain grading. Editing still
    /// addresses the original control points, never these display samples.
    pub fn preview_path(&self) -> Result<std::borrow::Cow<'_, [[f32; 3]]>, String> {
        if self.vertices.len() >= 2 && self.smooth.unwrap_or(self.snap_to_ground == Some(true)) {
            map_route_smoothing::sample(&self.vertices).map(std::borrow::Cow::Owned)
        } else {
            Ok(std::borrow::Cow::Borrowed(&self.vertices))
        }
    }
}

#[path = "map_boundary.rs"]
mod map_boundary;
#[path = "map_transport.rs"]
mod map_transport;
#[path = "map_transport_preview.rs"]
mod map_transport_preview;
pub use map_transport_preview::{MapTransport, TransportInput};

#[path = "mod_flow_draft.rs"]
mod draft_session;
#[path = "landform_preview.rs"]
mod landform_preview;
pub use landform_preview::LandformPreview;

#[path = "map_brush.rs"]
mod map_brush;
pub use map_brush::{FIELD_NAMES, FieldChange};

/// Host-neutral map session. Retain the authored document and all input
/// revisions separately from the editable GPU upload buffer.
#[derive(Clone)]
pub struct MapProject {
    fields: Option<map_brush::Grid>,
    root: PathBuf,
    manifest: Value,
    draft: map_editor::Draft,
    schemas: Vec<Schema>,
    revisions: Vec<(String, String)>,
}

/// Only the most recent verified terrain is retained (at most 4096² u16s).
/// A fresh session still reads and validates every input. Retaining the
/// compiler result separately prevents brush edits from changing the snapshot.
struct RecentHeights {
    root: PathBuf,
    revisions: Vec<(String, String)>,
    draft: map_editor::Draft,
    samples: std::sync::Arc<[u16]>,
}
static RECENT_HEIGHTS: std::sync::Mutex<Option<RecentHeights>> = std::sync::Mutex::new(None);

impl MapProject {
    fn remember(&self, samples: &[u16]) {
        let entry = RecentHeights {
            root: self.root.clone(),
            revisions: self.revisions.clone(),
            draft: self.draft.clone(),
            samples: samples.into(),
        };
        if let Ok(mut last) = RECENT_HEIGHTS.lock() {
            *last = Some(entry)
        }
    }
    fn open_heights(&self) -> Result<Vec<u16>, String> {
        let cached = RECENT_HEIGHTS.lock().ok().and_then(|last| {
            last.as_ref()
                .filter(|entry| {
                    entry.root == self.root
                        && entry.revisions == self.revisions
                        && entry.draft == self.draft
                })
                .map(|entry| entry.samples.clone())
        });
        if let Some(samples) = cached {
            return Ok(samples.to_vec());
        }
        let heights = map_editor_terrain::height_field(&self.root, &self.draft)?;
        // The compiler opens the source image itself. Never associate a
        // concurrent external save with an earlier source revision.
        self.unchanged()?;
        self.remember(&heights);
        Ok(heights)
    }
    pub fn open(root: &Path) -> Result<(Self, Vec<u16>), String> {
        let project = Self::read_document(root)?;
        let heights = project.open_heights()?;
        Ok((project, heights))
    }

    /// Validate the disk snapshot before choosing which terrain to compile.
    /// A newly initialized editor can legitimately have no terrain yet.
    fn read_document(root: &Path) -> Result<Self, String> {
        let manifest = read_json(&safe_path(root, "package.json")?)?;
        if manifest["mod_type"] != "map"
            || manifest["format"] != "openscp.mod"
            || manifest["manifest_version"] != 2
            || manifest["engine"]["enabled"] != true
            || manifest["engine"]["version"] != 1
            || manifest["origin"] != "openscp"
            || !manifest["map_editor"]["schema"].is_string()
        {
            return Err("mapEditor.notMap".into());
        }
        let nodes: Vec<Node> =
            serde_json::from_value(manifest["nodes"].clone()).map_err(|e| e.to_string())?;
        if nodes.len() > 128 {
            return Err("mapEditor.invalidDraft".into());
        }
        let mut revisions = Vec::new();
        let mut schemas = Vec::<Schema>::new();
        for node in nodes {
            let file = safe_path(root, &node.schema)?;
            let value = read_json(&file)?;
            let schema: Schema = serde_json::from_value(value).map_err(|e| e.to_string())?;
            if schema.id != node.id
                || schema.kind != node.kind
                || schema.schema_version != 1
                || schemas.iter().any(|s| s.id == node.id)
            {
                return Err("mapEditor.invalidDraft".into());
            }
            revisions.push((node.schema, file_digest(&file)?));
            schemas.push(schema);
        }
        let path = manifest["map_editor"]["schema"].as_str().unwrap();
        revisions.push((path.to_owned(), file_digest(&safe_path(root, path)?)?));
        let draft = map_editor::load(root, &manifest, 523)?;
        if matches!(draft.generation.mode.as_str(), "baked" | "grayscale") {
            let asset = &draft.generation.asset;
            revisions.push((asset.clone(), file_digest(&safe_path(root, asset)?)?));
        }
        Ok(Self {
            fields: None,
            root: root.to_owned(),
            manifest,
            draft,
            schemas,
            revisions,
        })
    }
    /// The settings panel must belong to this exact scene, even after a
    /// workspace or project selection change in another tab.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// App package selected by the saved recipe, independent of global settings.
    pub fn terrain_app(&self) -> Option<&str> {
        self.schemas.iter().find(|s| s.kind == "map-recipe")?.config["sources"]["app"]
            .as_str()
            .filter(|s| !s.is_empty())
    }

    pub fn side(&self) -> usize {
        (self.draft.side_meters / 8.).round() as usize
    }
    pub fn meters(&self) -> f64 {
        self.draft.side_meters
    }
    pub fn water(&self) -> f64 {
        self.draft.sea_level
    }
    pub fn maximum(&self) -> u16 {
        self.draft
            .generation
            .max_elevation
            .and_then(|h| sc_map::native_height::from_world(h).ok())
            .unwrap_or(u16::MAX)
    }
    pub fn raw_per_meter(&self) -> f64 {
        map_editor_terrain::raw_per_meter(&self.draft)
    }
    pub fn routes(&self) -> impl Iterator<Item = (&str, &[[f32; 3]])> {
        self.draft
            .routes
            .iter()
            .map(|r| (r.kind.as_str(), r.vertices.as_slice()))
    }
    pub fn lanes(&self) -> &[Route] {
        &self.draft.routes
    }
    pub fn replace_lanes(&mut self, lanes: Vec<Route>) -> Result<Vec<Route>, String> {
        let prev = std::mem::replace(&mut self.draft.routes, lanes);
        if let Err(e) = map_editor::validate(&self.draft) {
            self.draft.routes = prev;
            return Err(e);
        }
        Ok(prev)
    }
    /// Apply the compiler's original multi-stamp flatten on a host-supplied
    /// height grid. Points are in metres relative to the centre of the grid.
    pub fn flatten_region(
        heights: &mut [u16],
        side: usize,
        side_meters: f64,
        radius: f64,
        points: &[[f64; 2]],
        strength: f64,
    ) -> Result<(), String> {
        if !side_meters.is_finite()
            || side_meters <= 0.
            || side.checked_mul(side) != Some(heights.len())
        {
            return Err("mapEditor.invalidDraft".into());
        }
        map_editor_terrain::flatten_region(heights, side, side_meters, radius, points, strength)
    }
    pub fn height_at(&self, heights: &[u16], x: f32, y: f32) -> Result<f32, String> {
        if heights.len() != self.side() * self.side() || !x.is_finite() || !y.is_finite() {
            return Err("map.terrain.invalidGrid".into());
        }
        Ok(map_ground_routes::sample_height(
            &self.draft,
            heights,
            self.side(),
            x,
            y,
        ))
    }
    fn unchanged(&self) -> Result<(), String> {
        let changed = "mapEditor.projectChanged";
        if read_json(&safe_path(&self.root, "package.json")?)? != self.manifest {
            return Err(changed.into());
        }
        for (relative, original) in &self.revisions {
            if file_digest(&safe_path(&self.root, relative)?)? != *original {
                return Err(changed.into());
            }
        }
        Ok(())
    }
    // Mirror the single-city label update in mod_flow_map_editor::save.
    // Keep untouched translations and independently customized recipe labels.
    fn save_city_names(
        &self,
        manifest: &mut Value,
        schemas: &mut [Schema],
        revisions: &mut [(String, String)],
    ) -> Result<(), String> {
        let [city] = self.draft.cities.as_slice() else {
            return Ok(());
        };
        let Some((idx, recipe)) = schemas
            .iter_mut()
            .enumerate()
            .find(|(_, s)| s.kind == "map-recipe")
        else {
            return Ok(());
        };
        let previous = map_editor::load(&self.root, &self.manifest, self.draft.generation.seed)?;
        let old = previous.cities.iter().find(|c| c.uid == city.uid);
        let mut changed = false;
        for (lang, name, original) in [
            ("zh-CN", &city.name_zh, old.map(|c| &c.name_zh)),
            ("en-US", &city.name_en, old.map(|c| &c.name_en)),
        ] {
            if name.trim().is_empty() || original == Some(name) {
                continue;
            }
            let label = recipe
                .config
                .get_mut("labels")
                .and_then(|v| v.get_mut(lang))
                .and_then(|v| v.get_mut(2))
                .ok_or("mapEditor.invalidDraft")?;
            if label.as_str() != Some(name.as_str()) {
                *label = json!(name);
                changed = true;
            }
        }
        if !changed {
            return Ok(());
        }
        let value = json!(recipe);
        let hash = digest(&serde_json::to_vec(&value).map_err(|e| e.to_string())?);
        let relative = format!("schemas/map/map-recipe-{}.json", &hash[..16]);
        let path = safe_path(&self.root, &relative)?;
        if !path.exists() {
            save_json(&self.root, &relative, &value, false)?;
        }
        let bytes = serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?;
        if fs::read(&path).map_err(|e| e.to_string())? != bytes {
            return Err("mapEditor.projectChanged".into());
        }
        manifest["nodes"][idx]["schema"] = json!(relative);
        revisions[idx] = (relative, digest(&bytes));
        Ok(())
    }
    /// Commit immutable assets first. Only the final atomic package.json
    /// replacement makes a new document visible to Actions.
    pub fn save(&mut self, heights: &[u16]) -> Result<(), String> {
        self.unchanged()?;
        let (draft, asset_hash) = self.baked_draft(heights)?;
        let asset = draft.generation.asset.clone();
        let value = json!(draft);
        let data = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
        if data.len() > 4 * 1024 * 1024 {
            return Err("mapEditor.invalidDraft".into());
        }
        let hash = digest(&data);
        let relative = format!("schemas/map/editor-{}.json", &hash[..16]);
        let path = safe_path(&self.root, &relative)?;
        if !path.exists() {
            save_json(&self.root, &relative, &value, false)?;
        }
        let encoded = serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?;
        if fs::read(&path).map_err(|e| e.to_string())? != encoded {
            return Err("mapEditor.projectChanged".into());
        }
        let readback: map_editor::Draft =
            serde_json::from_value(read_json(&path)?).map_err(|e| e.to_string())?;
        map_editor::validate(&readback)?;
        if file_digest(&safe_path(&self.root, &asset)?)? != asset_hash {
            return Err("mapEditor.projectChanged".into());
        }
        let mut manifest = self.manifest.clone();
        manifest["map_editor"] = json!({"version":1,"schema":relative,"grayscale":null});
        let mut schemas = self.schemas.clone();
        let mut revisions = self.revisions[..schemas.len()].to_vec();
        self.save_city_names(&mut manifest, &mut schemas, &mut revisions)?;
        map_project::register(&mut manifest, &schemas);
        self.unchanged()?;
        save_json(&self.root, "package.json", &manifest, true)?;
        self.schemas = schemas;
        self.revisions = revisions;
        self.revisions.push((relative, digest(&encoded)));
        self.revisions.push((asset, asset_hash));
        self.draft = draft;
        self.manifest = manifest;
        self.remember(heights);
        Ok(())
    }
}

fn file_digest(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}

impl MapProject {
    /// Package locations from the already validated recipe. A missing hint
    /// leaves the choice of the current editor directory to the host.
    pub fn map_preview_source(&self, key: &str) -> Option<&Path> {
        self.schemas
            .iter()
            .find(|schema| schema.kind == "map-recipe")?
            .config["sources"][key]
            .as_str()
            .filter(|path| !path.is_empty())
            .map(Path::new)
    }
}

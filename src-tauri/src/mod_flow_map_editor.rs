//! Saved map editor document and 3D preview. Native writes remain gated by
//! the verified recipe; drafts never silently fall back to an unedited map.
use super::{Schema, digest, read_json, safe_path, save_json};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, io::Cursor, path::Path};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Processing {
    pub coast: u8,
    pub leveling: u8,
    pub erosion: u8,
}
impl Default for Processing {
    fn default() -> Self { Self { coast: 100, leveling: 85, erosion: 40 } }
}
impl Generation {
    pub fn coast(&self) -> u8 {
        self.processing.map_or(if self.auto_water_depth {100} else {0}, |p| p.coast)
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Generation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gray_view: Option<super::map_gray::View>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub processing: Option<Processing>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub realistic: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub native_heights: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flatten_plains: bool,
    #[serde(default = "default_air", skip_serializing_if = "is_true")]
    pub auto_water_depth: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_elevation: Option<f64>,
    pub mode: String,
    pub seed: u32,
    /// Absolute world height at the middle of the relief. Terrain never follows the sea level.
    #[serde(default = "default_base")]
    pub base: f64,
    pub amplitude: f64,
    /// Uniform shift of the finished terrain, in metres. Sea level stays put.
    #[serde(default)]
    pub offset: f64,
    /// Underwater depth multiplier below the sea surface. Land heights are untouched.
    #[serde(default = "default_relief_scale")]
    pub relief_scale: f64,
    pub frequency: f64,
    pub asset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noise: Option<sc_map::procedural::NoiseSettings>,
}
/// The game's universal water surface: the neutral middle of an imported or generated relief.
fn is_true(value: &bool) -> bool { *value }
fn default_base() -> f64 {
    f64::from(sc_properties::region_map::WATER_LEVEL_WORLD_Z)
}
fn default_relief_scale() -> f64 {
    1.
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct City {
    pub uid: String,
    pub x: f64,
    pub y: f64,
    /// Square side, kept for documents written before the box had two extents.
    pub size: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    pub name_zh: String,
    pub name_en: String,
}
impl City {
    /// East-west and north-south extents. A city box may be rectangular; an old
    /// document only carries `size`, which stays square.
    pub(super) fn extent(&self) -> (f64, f64) {
        (self.width.unwrap_or(self.size), self.height.unwrap_or(self.size))
    }
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Stroke {
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub strength: f64,
    /// Drag path for region operations (`flatten`); absent means a single stamp at (x, y).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<[f64; 2]>>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Route {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smooth: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snap_to_ground: Option<bool>,
    /// When enabled, vertex Z is lift in metres, zero follows terrain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_elevation: Option<bool>,
    pub id: String,
    pub kind: String,
    pub vertices: Vec<[f32; 3]>,
}
fn discard_cleanup<'de, D: serde::Deserializer<'de>>(d: D) -> Result<(), D::Error> {
    bool::deserialize(d).map(|_| ())
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Draft {
    pub version: u32,
    /// Air travel is a portal unit, not a path. Off means no Air Portal starter.
    #[serde(default = "default_air")]
    pub air: bool,
    // Accept the retired switch in strict legacy drafts, but never persist it.
    #[serde(default, skip_serializing, rename = "autoClearAbandonedRci", deserialize_with = "discard_cleanup")]
    legacy_cleanup: (),
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_shore: Option<bool>,
    /// Regional ecology / biome preset (`temperate`, `coastal`, `tropical`, `desert`, `delta`).
    #[serde(default = "default_biome", skip_serializing_if = "is_default_biome")]
    pub biome: String,
    pub side_meters: f64,
    pub sea_level: f64,
    pub generation: Generation,
    pub cities: Vec<City>,
    pub strokes: Vec<Stroke>,
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub highway_exits: Vec<super::map_exits::Exit>,
    pub routes: Vec<Route>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_layers: Vec<super::map_editor_generation::ResourceLayer>,
}
pub(super) fn default_air() -> bool {
    true
}
fn default_biome() -> String {
    sc_map::authored_environment::Biome::Temperate.as_str().into()
}
fn is_default_biome(biome: &str) -> bool {
    biome.is_empty() || biome == sc_map::authored_environment::Biome::Temperate.as_str()
}
pub(super) fn defaults(seed: u32) -> Draft {
    Draft {
        version: 1,
        air: true,
        auto_shore: None,
        legacy_cleanup: (),
        biome: default_biome(),
        side_meters: 8192.,
        sea_level: -870.,
        generation: Generation {
            gray_view: None, processing: None, realistic: false,
            native_heights: false,
            max_elevation: None,
            mode: "coastal".into(),
            seed,
            base: default_base(),
            amplitude: 24.,
            flatten_plains: false,
            auto_water_depth: true,
            offset: 0.,
            relief_scale: 1.,
            frequency: 4.,
            asset: String::new(),
            noise: None,
        },
        cities: vec![City {
            uid: "1026".into(),
            x: 0.,
            y: 0.,
            size: 8192.,
            width: None,
            height: None,
            name_zh: "东岸".into(),
            name_en: "East Shore".into(),
        }],
        strokes: vec![],
        resource_layers: vec![],
        highway_exits: vec![],
        // The recipe's own network is part of the verified map, not an editor preset.
        routes: recipe_routes(),
    }
}
/// Routes the verified Half Coast recipe builds into the package.
fn recipe_routes() -> Vec<Route> {
    sc_map::half_coast::routes()
        .into_iter()
        .enumerate()
        .map(|(i, r)| Route {
            smooth: None,
            manual_elevation: None, snap_to_ground: None,
            id: format!("route-{i}"),
            kind: match r.entry_id {
                0x017a430a => "highway",
                0x7b7a0394 => "rail",
                0x04f90ccd => "shore",
                _ => "shipping",
            }
            .into(),
            vertices: r.vertices,
        })
        .collect()
}
/// The document keeps terrain stamps because the height field is derived from them. The old
/// 256 cap only ever fit hand-driven edits; generated level/wind stamps already exceed it.
/// The 4 MiB saved-draft limit is the real size guard.
const MAX_STROKES: usize = 16384;

fn validate(d: &Draft) -> Result<(), String> {
    sc_map::authored_environment::Biome::parse(&d.biome)?;
    if let Some(settings) = &d.generation.noise {settings.validate()?;}
    super::map_editor_generation::validate(&d.resource_layers)?;
    super::map_exits::validate(d)?;
    if let Some(maximum)=d.generation.max_elevation {
        sc_map::native_height::from_world(maximum)?;
        if !d.generation.native_heights || !["grayscale","noise","empty","baked"].contains(&d.generation.mode.as_str()) {
            return Err("mapEditor.invalidMaximumElevation".into());
        }
    }
    if d.generation.gray_view.is_some_and(|v| !v.valid())
        || d.generation.processing.is_some_and(|p| p.coast > 100 || p.erosion > 100 || p.leveling > 100)
        || (d.generation.realistic && (d.generation.mode != "noise" || !d.generation.native_heights))
        || d.version != 1
        || !d.side_meters.is_finite()
        || !(2048.0..=32768.).contains(&d.side_meters)
        || !d.sea_level.is_finite()
        || !["empty", "coastal", "noise", "grayscale", "baked"].contains(&d.generation.mode.as_str())
        || !d.generation.amplitude.is_finite()
        || !(0.1..=512.).contains(&d.generation.amplitude)
        || !d.generation.base.is_finite()
        || !d.generation.offset.is_finite()
        || !d.generation.relief_scale.is_finite()
        || d.generation.relief_scale <= 0.
        || (d.generation.mode != "coastal"
            && !d.generation.native_heights
            && (d.generation.base - d.generation.amplitude < -1024.
                || d.generation.base + d.generation.amplitude > 1023.96875))
        || !d.generation.frequency.is_finite()
        || !(0.001..=128.).contains(&d.generation.frequency)
        || d.strokes.len() > MAX_STROKES
        || d.cities.len() > 64
        || d.routes.len() > 256
    {
        return Err("mapEditor.invalidDraft".into());
    }
    let mut ids = std::collections::BTreeSet::new();
    for c in &d.cities {
        if !ids.insert(&c.uid)
            || c.uid.is_empty()
            || ![c.x, c.y].into_iter().all(f64::is_finite)
            || {
                let (width, height) = c.extent();
                [width, height].into_iter().any(|v| !v.is_finite())
                    || !(256.0..=d.side_meters).contains(&width)
                    || !(256.0..=d.side_meters).contains(&height)
                    || c.x.abs() + width / 2. > d.side_meters / 2.
                    || c.y.abs() + height / 2. > d.side_meters / 2.
            }
        {
            return Err("mapEditor.invalidCity".into());
        }
    }
    for s in &d.strokes {
        if ![s.x, s.y, s.radius, s.strength]
            .into_iter()
            .all(f64::is_finite)
            || s.x.abs() > d.side_meters / 2.
            || s.y.abs() > d.side_meters / 2.
            || !(8.0..=4096.).contains(&s.radius)
            || !(0.0..=65534.).contains(&s.strength)
            || (s.kind == "wind" && s.strength >= 360.)
            || (s.kind == "flatten"
                && (s.points.as_ref().is_some_and(|points| {
                    points.len() > 4096
                        || points.iter().flatten().any(|v| {
                            !v.is_finite()
                                || v.abs() > d.side_meters / 2.
                        })
                })))
            || ![
                "raise",
                "lower",
                "level",
                "forest",
                "waterTable",
                "coal",
                "ore",
                "oil",
                "soil", "wind", "windSpeed", "radiation", "groundPollution",
                "erase", "flatten",
            ]
            .contains(&s.kind.as_str())
        {
            return Err("mapEditor.invalidStroke".into());
        }
    }
    let mut route_ids = std::collections::BTreeSet::new();
    for route in &d.routes {
        // A lane may still be waiting for its first control point.
        if !route_ids.insert(&route.id)
            || route.vertices.len() > 1024
            || (route.manual_elevation == Some(true)
                && (route.snap_to_ground != Some(true)
                    || !matches!(route.kind.as_str(), "highway" | "road" | "rail")
                    || route.vertices.iter().any(|p| !(0.0..=120.0).contains(&p[2]))
                    || route.vertices.windows(2).any(|w| w[0][..2] == w[1][..2])))
            || !["highway", "road", "rail", "shipping", "shore", "air"]
                .contains(&route.kind.as_str())
            || route.vertices.iter().flatten().any(|v| !v.is_finite())
        {
            return Err("mapEditor.invalidRoute".into());
        }
    }
    Ok(())
}
pub(super) fn ensure_buildable(draft: &Draft) -> Result<(), String> {
    ensure_build_dimensions(draft)?;
    validate(draft)?;
    if draft.generation.mode == "empty" { return Err("mapEditor.terrainRequired".into()); }
    if !draft.routes.iter().any(|r| r.kind == "highway" && r.vertices.len() >= 2) {
        return Err("mapEditor.highwayRequired".into());
    }
    if draft.cities.is_empty() { return Err("mapEditor.cityRequired".into()); }
    Ok(())
}
pub(crate) const RETAIL_REGION_SIZES: [f64; 5] = [2048., 4096., 8192., 16384., 32768.];

pub(crate) fn is_expanded_8k(draft: &Draft) -> bool {
    draft.side_meters == 8192.
        && draft.cities.len() == 1
        && draft.cities[0].extent() == (8192., 8192.)
}

pub(crate) fn cities_overlap(cities: &[City]) -> bool {
    for (i, a) in cities.iter().enumerate() {
        let (aw, ah) = a.extent();
        for b in &cities[i + 1..] {
            let (bw, bh) = b.extent();
            if (a.x - b.x).abs() + 1e-3 < (aw + bw) / 2.
                && (a.y - b.y).abs() + 1e-3 < (ah + bh) / 2.
            {
                return true;
            }
        }
    }
    false
}

pub(super) fn ensure_build_dimensions(draft: &Draft) -> Result<(), String> {
    if !RETAIL_REGION_SIZES.contains(&draft.side_meters) {
        return Err("mapEditor.unsupportedRegionSize".into());
    }
    if is_expanded_8k(draft) {
        return Ok(());
    }
    if draft.cities.len() > sc_map::multi_city::MAX_RETAIL_CITIES {
        return Err("mapEditor.tooManyCities".into());
    }
    if draft.cities.iter().any(|city| city.extent() != (2048., 2048.)) {
        return Err("mapEditor.unsupportedCitySize".into());
    }
    if cities_overlap(&draft.cities) {
        return Err("mapEditor.cityOverlap".into());
    }
    Ok(())
}
/// Documents saved before an explicit base centred their relief on the sea level.
/// Keep that absolute terrain; from now on only the water surface follows the sea level.
fn migrate_legacy(mut value: Value) -> Value {
    let sea = value["seaLevel"].as_f64();
    if let Some(generation) = value.get_mut("generation").and_then(Value::as_object_mut) {
        if !generation.contains_key("base") {
            if let Some(sea) = sea {
                generation.insert("base".into(), json!(sea));
            }
        }
    }
    value
}
pub(super) fn load(root: &Path, manifest: &Value, seed: u32) -> Result<Draft, String> {
    let draft = if let Some(path) = manifest["map_editor"]["schema"].as_str() {
        serde_json::from_value(migrate_legacy(read_json(&safe_path(root, path)?)?))
            .map_err(|e| e.to_string())?
    } else {
        defaults(seed)
    };
    let draft = super::map_shore::migrate(draft);
    validate(&draft)?;
    Ok(draft)
}
pub(super) fn open(root: &Path) -> Result<Value, String> {
    let mut state = super::inspect(root)?;
    let new_project = !super::engine_manifest(&state.manifest);
    if state.manifest["mod_type"] != "map" {
        return Err("mapEditor.notMap".into());
    }
    if !super::engine_manifest(&state.manifest) {
        let m = &state.manifest;
        state = super::initialize_workflow(
            root,
            m["name"].as_str().unwrap_or("Map"),
            m["author"].as_str().unwrap_or(""),
            m["description"].as_str().unwrap_or(""),
            "map",
            "half-coast",
            Some(m.clone()),
        )?;
    }
    if new_project && state.manifest.get("map_identity").is_none() {
        state.manifest["map_identity"]=super::map_recipe::new_identity(&state.manifest);
        save_json(root,"package.json",&state.manifest,true)?;
        state=super::inspect(root)?;
    }
    let recipe = state
        .schemas
        .iter()
        .find(|s| s.kind == "map-recipe")
        .map(|s| s.config.clone())
        .unwrap_or_else(super::map_recipe::default_config);
    let seed = recipe["seed"].as_u64().unwrap_or(523) as u32;
    if new_project {
        let mut blank = defaults(seed);
        blank.generation.mode = "empty".into();
        blank.generation.native_heights = true;
        blank.generation.processing = Some(Processing::default());
        // Keep the single centered 8192 m CityBox from defaults.
        blank.routes.clear();
        blank.air = false;
        return save(root, &json!({"revision":state.revision,"draft":blank,"recipe":recipe}));
    }
    let draft = load(root, &state.manifest, seed)?;
    Ok(
        json!({"manifest":state.manifest,"revision":state.revision,"draft":draft,"recipe":recipe,"diagnostics":state.diagnostics}),
    )
}
/// The saved draft, through the same validated open path the editor uses.
pub(super) fn draft(root: &Path) -> Result<Draft, String> {
    serde_json::from_value(open(root)?["draft"].clone()).map_err(|e| e.to_string())
}
pub(super) fn save(root: &Path, payload: &Value) -> Result<Value, String> {
    let state = super::inspect(root)?;
    if state.revision != payload["revision"] {
        return Err("Project changed; refresh before saving".into());
    }
    if state.manifest["mod_type"] != "map" {
        return Err("mapEditor.notMap".into());
    }
    let draft: Draft =
        serde_json::from_value(payload["draft"].clone()).map_err(|e| e.to_string())?;
    let draft = super::map_shore::migrate(draft);
    validate(&draft)?;
    if matches!(draft.generation.mode.as_str(), "grayscale" | "baked") {
        safe_path(root, &draft.generation.asset)?;
    }
    // Saving commits the terrain strokes: the height field becomes a lossless 16-bit asset and
    // the stroke list keeps only resource strokes, so the brush budget starts over.
    let mut draft = draft;
    super::map_editor_terrain::bake_height_strokes(root, &mut draft)?;
    validate(&draft)?;
    if matches!(draft.generation.mode.as_str(), "grayscale" | "baked") {
        safe_path(root, &draft.generation.asset)?;
    }
    let value = json!(draft);
    if serde_json::to_vec(&value).map_err(|e| e.to_string())?.len() > 4 * 1024 * 1024 {
        return Err("mapEditor.invalidDraft".into());
    }
    let hash = digest(&serde_json::to_vec(&value).unwrap());
    let path = format!("schemas/map/editor-{}.json", &hash[..16]);
    if !safe_path(root, &path)?.exists() {
        save_json(root, &path, &value, false)?;
    }
    let mut manifest = state.manifest;
    manifest["map_editor"] = json!({"version":1,"schema":path,"grayscale":if draft.generation.mode=="grayscale" {Some(&draft.generation.asset)}else{None}});
    for field in ["name", "version", "description", "author"] {
        if let Some(text) = payload["metadata"][field].as_str() {
            manifest[field] = json!(text);
        }
    }
    let mut schemas = state.schemas;
    if let Some(schema) = schemas.iter_mut().find(|s| s.kind == "map-recipe") {
        if payload["recipe"].is_object() {
            schema.config = payload["recipe"].clone();
        }
        schema.config["seed"] = json!(draft.generation.seed);
        if draft.cities.len() == 1 {
            for (language, label) in [
                ("zh-CN", &draft.cities[0].name_zh),
                ("en-US", &draft.cities[0].name_en),
            ] {
                if !label.trim().is_empty() {
                    schema.config["labels"][language][2] = json!(label);
                }
            }
        }
        let value = json!(schema);
        let hash = digest(&serde_json::to_vec(&value).unwrap());
        let path = format!("schemas/map/map-recipe-{}.json", &hash[..16]);
        if !safe_path(root, &path)?.exists() {
            save_json(root, &path, &value, false)?;
        }
        for node in manifest["nodes"].as_array_mut().ok_or("Missing nodes")? {
            if node["id"] == schema.id {
                node["schema"] = json!(path);
            }
        }
    }
    super::map_project::register(&mut manifest, &schemas);
    save_json(root, "package.json", &manifest, true)?;
    open(root)
}
pub(super) fn inspect_inputs(
    root: &Path,
    manifest: &Value,
    schemas: &[Schema],
    out: &mut Vec<super::Diagnostic>,
) -> BTreeMap<String, String> {
    let mut inputs = BTreeMap::new();
    if manifest.get("map_editor").is_none() {
        return inputs;
    }
    let result = (|| {
        let seed = schemas
            .iter()
            .find(|s| s.kind == "map-recipe")
            .and_then(|s| s.config["seed"].as_u64())
            .unwrap_or(523) as u32;
        let d = load(root, manifest, seed)?;
        let path = safe_path(
            root,
            manifest["map_editor"]["schema"]
                .as_str()
                .ok_or("mapEditor.invalidDraft")?,
        )?;
        inputs.insert("map-editor:document".into(), super::file_digest(&path)?);
        if matches!(d.generation.mode.as_str(), "grayscale" | "baked") {
            inputs.insert(
                "map-editor:grayscale".into(),
                super::file_digest(&safe_path(root, &d.generation.asset)?)?,
            );
        }
        Ok(())
    })();
    if let Err(error) = result {
        out.push(super::Diagnostic {
            node: None,
            code: "map_editor".into(),
            detail: error,
        });
    }
    inputs
}
pub(super) fn png(image: image::RgbaImage) -> Result<String, String> {
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(out.into_inner()))
}
pub(super) fn preview(root: &Path, payload: &Value) -> Result<Value, String> {
    let d: Draft = serde_json::from_value(payload["draft"].clone()).map_err(|e| e.to_string())?;
    let mut d = super::map_shore::migrate(d);
    validate(&d)?;
    if d.generation.mode == "empty" { return Ok(json!({"empty":true})); }
    let controls_before_snap = d.routes.clone();
    if is_expanded_8k(&d) { super::map_boundary::resolve(&mut d)?; }
    let side = 512usize;
    // Terrain is absolute world height; only Terrain.sea_level and waterZ follow the draft.
    let center = d.generation.base;
    // Process the authored source once. Reuse the same field for route grading below.
    let prepared = (d.generation.processing.is_some() || (d.generation.mode == "grayscale" && d.generation.gray_view.is_some())).then(|| super::map_editor_terrain::height_field(root,&d)).transpose()?;
    let mut terrain = if prepared.is_some() {
        sc_map::terrain::Terrain { side, side_meters:d.side_meters, sea_level:d.sea_level, heights:vec![0;side*side] }
    } else if d.generation.native_heights && d.generation.mode != "coastal" {
        let full = super::map_editor_terrain::native_base(root, &d)?;
        sc_map::terrain::Terrain {side,side_meters:d.side_meters,sea_level:d.sea_level,
          heights:(0..side*side).map(|i| full.heights[(i/side*full.side/side)*full.side+i%side*full.side/side]).collect()}
    } else if d.generation.mode == "coastal" {
        let generated = sc_properties::region_authoring::generate_coastal_region(
            sc_properties::region_authoring::CoastalRegionSpec {
                seed: d.generation.seed,
            },
        );
        sc_map::terrain::Terrain {
            side,
            side_meters: d.side_meters,
            sea_level: d.sea_level,
            heights: (0..side * side)
                .map(|i| {
                    generated.heights[(i / side * (1024 / side) + 1024 / side / 2) * 1024
                        + i % side * (1024 / side)
                        + 1024 / side / 2]
                })
                .collect(),
        }
    } else if d.generation.mode == "grayscale" {
        let bytes =
            std::fs::read(safe_path(root, &d.generation.asset)?).map_err(|e| e.to_string())?;
        let full = sc_map::terrain::Terrain::import_image(
            &bytes,
            d.side_meters,
            center,
            center - d.generation.amplitude,
            center + d.generation.amplitude,
        )?;
        sc_map::terrain::Terrain {
            side,
            side_meters: d.side_meters,
            sea_level: d.sea_level,
            heights: (0..side * side)
                .map(|i| {
                    full.heights
                        [(i / side * full.side / side) * full.side + i % side * full.side / side]
                })
                .collect(),
        }
    } else if let Some(settings) = &d.generation.noise {
        let values=sc_map::procedural::field(settings,d.generation.seed,d.generation.frequency,side)?;
        let heights=values.iter().map(|n|((center+(n*2.-1.)*d.generation.amplitude+1024.)*32.).round().clamp(0.,65535.) as u16).collect();
        sc_map::terrain::Terrain {side,side_meters:d.side_meters,sea_level:d.sea_level,heights}
    } else {
        let mut noise = sc_map::terrain::Terrain::noise(
            side,
            d.side_meters,
            center,
            d.generation.seed,
            d.generation.amplitude,
            d.generation.frequency,
        )?;
        noise.sea_level = d.sea_level;
        noise
    };
    let mut maps: BTreeMap<&str, Vec<i32>> = ["forest", "waterTable", "coal", "ore", "oil", "soil", "windSpeed", "radiation", "groundPollution"]
        .into_iter()
        .map(|key| (key, vec![0; side * side]))
        .collect();
    // Half Coast, grayscale and noise all define terrain only. Every resource comes
    // from a generator layer or a brush; no generation mode presets one.
    let mut wind_directions = vec![90.; d.cities.len()];
    for s in &d.strokes {
        if s.kind == "wind" {
            for (i, city) in d.cities.iter().enumerate() {
                let (cw, ch) = city.extent();
                if (s.x - city.x).abs() <= cw / 2. && (s.y - city.y).abs() <= ch / 2. {
                    wind_directions[i] = s.strength;
                }
            }
        } else if prepared.is_none() && ["raise", "lower", "level", "flatten"].contains(&s.kind.as_str()) {
            if s.kind == "flatten" {
                let points = s
                    .points
                    .clone()
                    .unwrap_or_else(|| vec![[s.x, s.y]]);
                super::map_editor_terrain::flatten_region(
                    &mut terrain.heights,
                    side,
                    d.side_meters,
                    s.radius,
                    &points,
                    s.strength,
                )?;
                if let Some(maximum) = d.generation.max_elevation {
                    sc_map::native_height::clamp_maximum(&mut terrain.heights, maximum)?;
                }
                continue;
            }
            let strength = s.strength.min(512.);
            if s.kind == "level" {
                let half = d.side_meters / 2.;
                let cell = sc_properties::region_state::edit::round_stamp(
                    side,
                    [-half, -half, half, half],
                    [s.x, s.y],
                    s.radius,
                    0,
                )?;
                let x = (((s.x + half) / d.side_meters * side as f64) as usize).min(side - 1);
                let y = (((s.y + half) / d.side_meters * side as f64) as usize).min(side - 1);
                let target = terrain.heights[y * side + x];
                for c in cell {
                    let v = &mut terrain.heights[c.y * side + c.x];
                    *v = (f64::from(*v)
                        + (f64::from(target) - f64::from(*v)) * (strength / 512.).min(1.))
                    .round() as u16;
                }
            } else {
                terrain.brush(
                    [s.x, s.y],
                    s.radius,
                    (if s.kind == "lower" {-strength} else {strength}) * super::map_editor_terrain::raw_per_meter(&d) / 32.,
                )?;
            }
            if let Some(maximum)=d.generation.max_elevation {
                sc_map::native_height::clamp_maximum(&mut terrain.heights,maximum)?;
            }
        }
    }
    if prepared.is_none() {
        super::map_editor_terrain::apply_offset(&mut terrain.heights, &d);
        super::map_editor_terrain::apply_relief_scale(&mut terrain.heights, &d);
        if let Some(maximum)=d.generation.max_elevation {
            sc_map::native_height::clamp_maximum(&mut terrain.heights,maximum)?;
        }
    }
    let generated = prepared.is_some() || matches!(d.generation.mode.as_str(), "noise" | "grayscale");
    let (resolved_routes, resolved_route_spans) = if !d.highway_exits.is_empty() || d.auto_shore == Some(true) || generated || d.generation.coast() > 0 || d.routes.iter().any(|r| r.kind == "shipping" || r.snap_to_ground == Some(true) || r.smooth == Some(true)) {
        let mut heights=match prepared {Some(h)=>h,None=>super::map_editor_terrain::height_field(root,&d)?};
        super::map_boundary::connect_shipping(&mut d, &heights);
        // Keep the authoring height preview independent of build-only freeboard.
        let shore_field = (d.auto_shore == Some(true) && d.routes.iter().any(|r| r.kind == "shipping" && r.vertices.len() > 1))
            .then(|| heights.clone());
        let mut compiled_routes = super::map_ground_routes::compile(&d, &heights)?;
        let mut resolved: Vec<Route> = compiled_routes.iter().map(|c| c.route.clone()).collect();
        let has_graded_route = resolved
            .iter()
            .any(|r| matches!(r.kind.as_str(), "highway" | "rail") && r.snap_to_ground == Some(true));
        if has_graded_route {
            super::map_ground_routes::roadbed_compiled(&d, &mut compiled_routes, &mut heights);
        }
        if generated || has_graded_route || d.generation.coast() > 0 {
            let width=(heights.len() as f64).sqrt() as usize;
            for (i,h) in terrain.heights.iter_mut().enumerate() {
                *h=heights[(i/side*width/side)*width+i%side*width/side];
            }
        }
        let mut spans_json: Vec<Value> = compiled_routes
            .iter()
            .map(|c| {
                // Compiled routes may be resampled (smooth lanes, graded roads). Keep the
                // authored control points so the editor draws the polyline between the
                // points the map author placed, not one marker per generated sample.
                let controls = controls_before_snap
                    .iter()
                    .find(|r| r.id == c.route.id)
                    .filter(|r| r.vertices != c.route.vertices)
                    .map(|r| r.vertices.clone());
                let mut entry = json!({
                    "id": c.route.id,
                    "kind": c.route.kind,
                    "vertices": c.route.vertices,
                    "spans": c.spans.iter().enumerate().map(|(i, s)| json!({
                        "entryId": s.entry_id,
                        "vertices": super::map_exits::fitted_span(&d, c, i).as_deref().unwrap_or(&s.vertices),
                    })).collect::<Vec<_>>(),
                });
                if let Some(controls) = controls {
                    entry["controls"] = json!(controls);
                }
                entry
            })
            .collect();
        if let Some(mut heights) = shore_field {
            super::map_editor_terrain::apply_coastal_freeboard(&d, &mut heights)?;
            let mut built = super::map_ground_routes::compile(&d, &heights)?;
            super::map_ground_routes::roadbed_compiled(&d, &mut built, &mut heights);
            let mut lanes: Vec<_> = built.iter().flat_map(|c| &c.spans)
                .filter(|s| s.entry_id == sc_map::transport::SHIPPING_MAIN)
                .map(|s| sc_map::transport::Route {entry_id:s.entry_id, vertices:s.vertices.clone()}).collect();
            let start = lanes.len();
            super::map_shore::append(&d, &heights, &mut lanes)?;
            for (i, lane) in lanes.into_iter().skip(start).enumerate() {
                let route = Route {id:format!("auto-shore-{i}"), kind:if lane.entry_id == sc_map::transport::SHIPPING_MAIN {"shipping"} else {"shore"}.into(),
                    vertices:lane.vertices, smooth:None, manual_elevation: None, snap_to_ground:None};
                spans_json.push(json!({"id":route.id,"kind":route.kind,"vertices":route.vertices,
                    "controls":[],"spans":[{"entryId":lane.entry_id,"vertices":route.vertices}]}));
                resolved.push(route);
            }
        }
        (resolved, spans_json)
    } else {
        let spans_json: Vec<Value> = d
            .routes
            .iter()
            .zip(&controls_before_snap)
            .map(|(r, original)| {
                let mut row = json!({"id":r.id,"kind":r.kind,"vertices":r.vertices});
                if r.vertices != original.vertices { row["controls"] = json!(original.vertices); }
                row
            })
            .collect();
        (d.routes.clone(), spans_json)
    };
    let terrain_preview = if d.generation.native_heights && d.generation.mode != "coastal" {
        super::map_editor_generation::native_terrain_preview(&terrain)?
    } else {super::map_editor_generation::terrain_preview(&terrain)?};
    let resource_previews=super::map_editor_generation::apply(&d.resource_layers,&terrain,super::map_editor_terrain::raw_per_meter(&d),&d.biome,&mut maps)?;
    for s in d.strokes.iter().filter(|s| !["raise","lower","level","wind","flatten"].contains(&s.kind.as_str())) {
            let half = d.side_meters / 2.;
            let edits = sc_properties::region_state::edit::round_stamp(
                side,
                [-half, -half, half, half],
                [s.x, s.y],
                s.radius,
                s.strength as i32,
            )?;
            for (kind, values) in &mut maps {
                if s.kind == "erase" || s.kind == *kind {
                    for c in &edits {
                        values[c.y * side + c.x] = if s.kind == "erase" { 0 } else { c.value };
                    }
                }
            }
    }
    let mut heights = image::RgbaImage::new(side as u32, side as u32);
    let mut ground = heights.clone();
    for i in 0..side * side {
        let v = terrain.heights[i];
        heights.put_pixel(
            (i % side) as u32,
            (i / side) as u32,
            image::Rgba([(v >> 8) as u8, v as u8, 0, 255]),
        );
        ground.put_pixel(
            (i % side) as u32,
            (i / side) as u32,
            image::Rgba([
                (maps["soil"][i] / 257) as u8,
                (maps["forest"][i] / 257) as u8,
                (maps["waterTable"][i] / 257) as u8,
                255,
            ]),
        );
    }
    let biome = sc_map::authored_environment::Biome::parse(&d.biome)?;
    let resource_maps=maps.into_iter().map(|(kind,values)|json!({"id":match kind {"forest"=>0x1d52be3eu32,"coal"=>0xd779c976,"ore"=>0xd74af22b,"oil"=>0x76d10ff2,"soil"=>0x28f896a4,"windSpeed"=>0x5b9db0f3,"radiation"=>0x1d716f2e,"groundPollution"=>0xf69df1c6,_=>0x0f92dc56},"size":side,"values":values})).collect::<Vec<_>>();
    Ok(
        json!({"resolvedRoutes":resolved_routes,"resolvedRouteSpans":resolved_route_spans,"generationPreviews":{"terrain":terrain_preview,"resources":resource_previews},"windArrows":d.cities.iter().enumerate().map(|(i,c)|json!({"site":c.uid,"x":c.x,"y":c.y,"direction":wind_directions[i]})).collect::<Vec<_>>(),"size":side,"metersPerPixel":d.side_meters/side as f64,"originWorld":[-d.side_meters/2.,-d.side_meters/2.],"heightPngBase64":png(heights)?,"groundPngBase64":png(ground)?,"heightDiv":if d.generation.native_heights && d.generation.mode != "coastal" {sc_map::native_height::RAW_PER_METER}else{32.},"heightBias":-1024,"waterZ":d.sea_level,"biome":biome.as_str(),"desert":biome.is_desert(),"displayName":null,"displayNameEn":null,"brushes":[],"plots":d.cities.iter().map(|c|json!({"uid":c.uid,"x":c.x,"y":c.y,"z":d.sea_level+24.,"size":c.extent().0.max(c.extent().1),"width":c.extent().0,"height":c.extent().1,"name":c.name_zh,"nameEn":c.name_en,"kind":"city"})).collect::<Vec<_>>(),"staticLayers":{"sources":[{"site":"editor","origin":[0,0],"bounds":[-d.side_meters/2.,-d.side_meters/2.,d.side_meters/2.,d.side_meters/2.],"maps":resource_maps,"curves":[]}],"template":"editor","cities":[]}}),
    )
}

pub(super) fn import_height(root: &Path, payload: &Value) -> Result<Value, String> {
    let source = std::path::Path::new(payload["path"].as_str().ok_or("mapEditor.invalidDraft")?);
    let extension = source
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    if !["png", "jpg", "jpeg"].contains(&extension.as_str())
        || std::fs::metadata(source).map_err(|e| e.to_string())?.len() > 64 * 1024 * 1024
    {
        return Err("mapEditor.invalidDraft".into());
    }
    let bytes = std::fs::read(source).map_err(|e| e.to_string())?;
    let terrain = sc_map::native_height::import(&bytes, 8192., -870.)?;
    let peak = terrain.heights.iter().copied().max().unwrap_or(0);
    let minimum = terrain.heights.iter().copied().min().unwrap_or(0);
    let hash = digest(&bytes);
    let asset = format!("assets/maps/heightmaps/{}.{}", &hash[..24], extension);
    let target = safe_path(root, &asset)?;
    std::fs::create_dir_all(target.parent().ok_or("Missing image parent")?)
        .map_err(|e| e.to_string())?;
    if target.exists() {
        if std::fs::read(&target).map_err(|e| e.to_string())? != bytes {
            return Err("Existing height image differs".into());
        }
    } else {
        crate::atomic_fs::write_atomic(&target, &bytes, false).map_err(|e| e.to_string())?;
    }
    let black = terrain.heights.iter().filter(|&&v| v == 0).count() >= terrain.heights.len().div_ceil(100) && peak > 0;
    Ok(json!({
        "asset":asset,
        "blackCoast": black,
        "lakeCutoff": if black { None } else { super::map_gray::lake_cutoff(&terrain) },
        "peakMeters": sc_map::native_height::world(peak),
        "minimumMeters": sc_map::native_height::world(minimum),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn community_guidance_rejects_unsupported_sizes_before_bootstrap() {
        let mut draft = defaults(523);
        for side in [5000., 3500., 12000., 32000.] {
            draft.side_meters = side;
            assert_eq!(
                ensure_build_dimensions(&draft).unwrap_err(),
                "mapEditor.unsupportedRegionSize"
            );
        }
        // An 8192 m CityBox cannot live inside a 16384 m region.
        draft.side_meters = 16384.;
        assert_eq!(
            ensure_build_dimensions(&draft).unwrap_err(),
            "mapEditor.unsupportedCitySize"
        );
        draft.side_meters = 8192.;
        for side in [5000., 4096., 3500.] {
            draft.cities[0].size = side;
            assert_eq!(
                ensure_build_dimensions(&draft).unwrap_err(),
                "mapEditor.unsupportedCitySize"
            );
        }
        draft.cities[0].size = 8192.;
        ensure_build_dimensions(&draft).unwrap();
        draft.cities[0].width = Some(5000.);
        assert_eq!(
            ensure_build_dimensions(&draft).unwrap_err(),
            "mapEditor.unsupportedCitySize"
        );
        // Retail 2048 m CityBoxes work across all power-of-two regional sizes, rejecting overlaps.
        draft.cities[0].width = None;
        draft.cities[0].size = 2048.;
        for side in RETAIL_REGION_SIZES {
            draft.side_meters = side;
            ensure_build_dimensions(&draft).unwrap();
        }
        draft.side_meters = 8192.;
        let mut second = draft.cities[0].clone();
        second.uid = "1027".into();
        second.x = 1024.;
        draft.cities.push(second);
        assert_eq!(
            ensure_build_dimensions(&draft).unwrap_err(),
            "mapEditor.cityOverlap"
        );
        draft.cities[1].x = 2048.;
        ensure_build_dimensions(&draft).unwrap();
    }
    fn project() -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = crate::test_scratch::scratch_base().join(format!(
            "openscp-map-editor-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        super::super::initialize(&root,"地图编辑测试","Editor tests","Map editor acceptance","map","half-coast").unwrap();
        root
    }
    #[test]
    fn blank_project_and_grayscale_without_highway_survive_save_and_reopen() {
        let root = project().join("blank-project");
        std::fs::create_dir_all(&root).unwrap();
        save_json(&root,"package.json",&json!({"format":"openscp.mod","mod_type":"map","name":"Blank map"}),true).unwrap();
        let initial = open(&root).unwrap();
        assert_eq!(initial["draft"]["generation"]["mode"],"empty");
        assert_eq!(initial["draft"]["generation"]["processing"],json!({"coast":100,"leveling":85,"erosion":40}));
        assert_eq!(initial["draft"]["routes"],json!([]));
        assert!(is_expanded_8k(&serde_json::from_value(initial["draft"].clone()).unwrap()));
        assert_eq!(initial["draft"]["cities"][0]["x"], json!(0.0));
        assert_eq!(initial["draft"]["cities"][0]["y"], json!(0.0));
        assert_eq!(preview(&root,&json!({"draft":initial["draft"]})).unwrap()["empty"],true);
        let mut draft: Draft = serde_json::from_value(initial["draft"].clone()).unwrap();
        assert_eq!(ensure_buildable(&draft).unwrap_err(),"mapEditor.terrainRequired");
        let input = root.join("regression-gray.png");
        let mut image = image::GrayImage::new(4,4);
        image.put_pixel(1,0,image::Luma([255]));
        image.save(&input).unwrap();
        draft.generation.mode = "grayscale".into();
        draft.generation.asset = import_height(&root,&json!({"path":input})).unwrap()["asset"].as_str().unwrap().into();
        // A remaining snapped rail must also preview without a highway.
        draft.routes.push(Route {smooth: None,id:"rail".into(),kind:"rail".into(),manual_elevation: None, snap_to_ground:Some(true),vertices:vec![[0.,0.,0.],[64.,64.,0.]]});
        for sea in [-870.,-1000.,-800.] {
            draft.sea_level = sea;
            let state = open(&root).unwrap();
            let saved = save(&root,&json!({"revision":state["revision"],"draft":draft,"recipe":state["recipe"]})).unwrap();
            let reopened = open(&root).unwrap();
            assert_eq!(reopened["draft"],saved["draft"]);
            assert_eq!(reopened["draft"]["generation"]["mode"],"grayscale");
            assert_eq!(reopened["draft"]["seaLevel"],sea);
            assert!(preview(&root,&json!({"draft":reopened["draft"]})).is_ok());
            assert_eq!(super::super::map_project::project_schema(&root).unwrap_err(),"mapEditor.highwayRequired");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn map_editor_open_save_preview_and_gray_import_roundtrip() {
        let root = project();
        let initial = open(&root).unwrap();
        assert_eq!(initial["manifest"]["mod_type"], "map");
        assert_eq!(initial["draft"]["cities"][0]["size"].as_f64(), Some(8192.));
        let rendered = preview(&root, &json!({"draft":initial["draft"]})).unwrap();
        assert_eq!(rendered["size"], 512);
        assert_eq!(rendered["plots"][0]["size"].as_f64(), Some(8192.));
        assert!(!rendered["heightPngBase64"].as_str().unwrap().is_empty());
        if let Some(path) = std::env::var_os("OPENSCP_MAP_EDITOR_CAPTURE") {
            std::fs::write(
                path,
                serde_json::to_vec(&json!({"state":initial,"preview":rendered})).unwrap(),
            )
            .unwrap();
        }
        let mut draft: Draft = serde_json::from_value(initial["draft"].clone()).unwrap();
        draft.cities[0].size = 2048.;
        draft.cities[0].x = 512.;
        draft.strokes.push(Stroke {
            kind: "forest".into(),
            x: 1200.,
            y: 0.,
            radius: 128.,
            strength: 65534.,
            points: None,
        });
        let saved=save(&root,&json!({"revision":initial["revision"],"draft":draft,"recipe":initial["recipe"],"metadata":{"author":"Edited author"}})).unwrap();
        assert_eq!(saved["draft"]["cities"][0]["x"].as_f64(), Some(512.));
        assert_eq!(saved["manifest"]["author"], "Edited author");
        assert_eq!(open(&root).unwrap()["draft"], saved["draft"]);
        assert!(
            !saved["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["detail"] == "mapEditor.buildDraftPending"),
            "the compiler consumes drafts; nothing may be reported as pending"
        );
        assert!(
            save(
                &root,
                &json!({"revision":initial["revision"],"draft":draft})
            )
            .unwrap_err()
            .contains("changed")
        );
        let input = root.join("gray.png");
        let mut image = image::GrayImage::new(2, 2);
        image.put_pixel(1, 0, image::Luma([255]));
        image.save(&input).unwrap();
        let imported = import_height(&root, &json!({"path":input})).unwrap();
        draft.generation.mode = "grayscale".into();
        draft.generation.asset = imported["asset"].as_str().unwrap().into();
        let saved = save(
            &root,
            &json!({"revision":saved["revision"],"draft":draft,"recipe":initial["recipe"]}),
        )
        .unwrap();
        assert!(
            saved["manifest"]["dependencies"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["node"] == "map-editor" && d["path"] == imported["asset"])
        );
        assert!(preview(&root, &json!({"draft":draft})).is_ok());
        draft.cities[0].x = 90000.;
        assert!(validate(&draft).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn highway_boundary_preview_matches_build_without_rewriting_controls() {
        let root = project();
        let mut draft = defaults(523);
        draft.routes.truncate(1);
        draft.routes[0].vertices = vec![[-4.,-2.,-846.], [4.,2.,-846.]];
        let original = json!(draft.routes[0].vertices);
        let result = preview(&root,&json!({"draft":draft})).unwrap();
        super::super::map_recipe::snap_route_ends(&mut draft).unwrap();
        assert_eq!(result["resolvedRouteSpans"][0]["controls"], original);
        assert_eq!(result["resolvedRoutes"][0]["vertices"],json!(draft.routes[0].vertices));
        assert_eq!(draft.routes[0].vertices[0][0], -4096.);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shipping_boundary_preview_matches_two_authored_points() {
        let root = project();
        let mut d = defaults(523);
        d.routes.truncate(1);
        let route = &mut d.routes[0];
        route.kind = "shipping".into();
        route.smooth = Some(true);
        route.snap_to_ground = None;
        route.vertices = vec![[-3116.574, -1822.6149, -863.], [-4096., -2996.2988, -863.]];
        let points = json!(route.vertices);
        let result = preview(&root, &json!({"draft":d})).unwrap();
        let line = result["resolvedRoutes"][0]["vertices"].as_array().unwrap();
        assert_eq!(line.first().unwrap(), &points[0]);
        assert_eq!(line.last().unwrap(), &points[1]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn preview_keeps_authored_control_points_for_resampled_water_routes() {
        let root = project();
        let mut draft = defaults(523);
        draft.routes.push(Route {
            smooth: Some(true),
            id: "shipping".into(),
            kind: "shipping".into(),
            manual_elevation: None, snap_to_ground: None,
            vertices: vec![
                [-1000., 1000., -863.],
                [-500., 1500., -863.],
                [0., 1000., -863.],
            ],
        });
        let rendered = preview(&root, &json!({"draft":draft})).unwrap();
        let shipping = rendered["resolvedRouteSpans"]
            .as_array()
            .unwrap()
            .iter()
            .find(|route| route["id"] == "shipping")
            .unwrap();
        assert_eq!(shipping["controls"].as_array().unwrap().len(), 3);
        assert_eq!(shipping["vertices"][0], shipping["controls"][0]);
        assert_eq!(shipping["vertices"].as_array().unwrap().last().unwrap(), &shipping["controls"][2]);
        assert!(shipping["vertices"].as_array().unwrap().len() > 3);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn sea_level_and_terrain_offset_are_author_values() {
        let mut draft = defaults(523);
        // The old ±1000 editor margin is gone; the surface may sit below the terrain floor.
        draft.sea_level = -1100.;
        draft.generation.offset = 120.;
        draft.generation.relief_scale = 2.5;
        assert!(validate(&draft).is_ok());
        draft.generation.offset = f64::NAN;
        assert!(validate(&draft).is_err());
        draft.generation.offset = 0.;
        draft.generation.relief_scale = 0.;
        assert!(validate(&draft).is_err());
    }
    #[test]
    fn editor_cannot_silently_build_modified_or_missing_document() {
        let root = project();
        let initial = open(&root).unwrap();
        let mut d: Draft = serde_json::from_value(initial["draft"].clone()).unwrap();
        d.side_meters = 4096.;
        assert!(validate(&d).is_err());
        let mut m = initial["manifest"].clone();
        m["map_editor"] = json!({"schema":"schemas/map/missing.json"});
        let mut diagnostics = vec![];
        inspect_inputs(&root, &m, &[], &mut diagnostics);
        assert!(!diagnostics.is_empty());
        let mut d = defaults(523);
        d.generation.asset = "../escape.png".into();
        d.generation.mode = "grayscale".into();
        assert!(save(&root, &json!({"revision":initial["revision"],"draft":d})).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn all_resources_and_wind_direction_roundtrip() {
        let root = project();
        let initial = open(&root).unwrap();
        let mut draft = defaults(523);
        for kind in ["soil", "windSpeed", "radiation", "groundPollution"] {
            draft.strokes.push(Stroke {kind: kind.into(),x:0.,y:0.,radius:256.,strength:32767.,points:None});
        }
        draft.strokes.push(Stroke {kind:"wind".into(),x:0.,y:0.,radius:256.,strength:270.,points:None});
        let saved = save(&root, &json!({"revision":initial["revision"],"draft":draft,"recipe":initial["recipe"]})).unwrap();
        assert_eq!(open(&root).unwrap()["draft"], saved["draft"]);
        let rendered = preview(&root, &json!({"draft":saved["draft"]})).unwrap();
        assert_eq!(rendered["windArrows"][0]["direction"], 270.);
        let maps = rendered["staticLayers"]["sources"][0]["maps"].as_array().unwrap();
        for id in [0x28f896a4u32,0x5b9db0f3,0x1d716f2e,0xf69df1c6] {
            let values = maps.iter().find(|m|m["id"] == id).unwrap()["values"].as_array().unwrap();
            assert_eq!(values[256*512+256],32767);
        }
        draft.strokes.last_mut().unwrap().strength = 360.;
        assert!(validate(&draft).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn generator_document_roundtrip_and_local_resource_override() {
        let root=project();let initial=open(&root).unwrap();let mut draft=defaults(523);
        draft.generation.mode="noise".into();draft.generation.noise=Some(sc_map::procedural::NoiseSettings::default());
        draft.resource_layers.push(super::super::map_editor_generation::ResourceLayer {
            id:"coal-1".into(),kind:"coal".into(),enabled:true,seed:54,frequency:6.,noise:sc_map::procedural::NoiseSettings::default(),coverage:1.,density:0.2,blend:"replace".into(),terrain_mask:String::new()
        });
        draft.strokes.push(Stroke{kind:"coal".into(),x:0.,y:0.,radius:256.,strength:54321.,points:None});
        let saved=save(&root,&json!({"revision":initial["revision"],"draft":draft,"recipe":initial["recipe"]})).unwrap();
        assert_eq!(open(&root).unwrap()["draft"],saved["draft"]);
        let result=preview(&root,&json!({"draft":saved["draft"]})).unwrap();
        assert_eq!(result["generationPreviews"]["resources"][0]["id"],"coal-1");
        let maps=result["staticLayers"]["sources"][0]["maps"].as_array().unwrap();
        assert_eq!(maps.iter().find(|m|m["id"]==0xd779c976u32).unwrap()["values"][256*512+256],54321);
        assert!(!saved["diagnostics"].as_array().unwrap().iter().any(|d|d["detail"]=="mapEditor.buildDraftPending"));
        std::fs::remove_dir_all(root).unwrap();
    }
    fn decode_heights(rendered: &Value) -> Vec<u16> {
        let png = base64::engine::general_purpose::STANDARD
            .decode(rendered["heightPngBase64"].as_str().unwrap())
            .unwrap();
        image::load_from_memory(&png)
            .unwrap()
            .to_rgba8()
            .pixels()
            .map(|p| (u16::from(p[0]) << 8) | u16::from(p[1]))
            .collect()
    }
    #[test]
    fn landscape_processing_zero_strength_preview_and_bake() {
        use super::super::map_editor_terrain::{height_field,bake_height_strokes};
        let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp/lib-tests")
            .join(format!("landscape-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut d=defaults(523);
        d.side_meters=2048.;
        d.cities.clear();
        d.routes.clear();
        d.generation.mode="noise".into();
        d.generation.realistic=true;
        d.generation.native_heights=true;
        d.generation.amplitude=140.;
        let off=Processing{coast:0,leveling:0,erosion:0};
        d.generation.processing=Some(off);
        let original=height_field(&root,&d).unwrap();
        assert_eq!(original,sc_map::procedural::landscape(523,256,d.generation.base,140.));
        let dry=original.iter().filter(|&&z|z>4928).count();
        assert!(dry>original.len()/3 && dry<original.len()*19/20);
        for p in [Processing{erosion:40,..off},Processing{leveling:85,..off},Processing{coast:100,..off}] {
            d.generation.processing=Some(p);
            assert_ne!(original,height_field(&root,&d).unwrap());
        }
        d.generation.processing=Some(Processing{coast:101,..off});
        assert!(validate(&d).is_err());
        d.generation.processing=Some(Processing::default());
        let field=height_field(&root,&d).unwrap();
        // Flood-fill gentle dry ground to catch fragmentation hidden by total land area.
        let mut gentle:Vec<_>=field.iter().enumerate().map(|(i,&h)| {
            h>4928 && i%256>0 && i>=256 && h.abs_diff(field[i-1])<26 && h.abs_diff(field[i-256])<26
        }).collect();
        let mut largest=0;
        for start in 0..field.len() {
            if !std::mem::take(&mut gentle[start]) {continue;}
            let mut pending=vec![start];
            let mut count=0;
            while let Some(i)=pending.pop() {
                count+=1;
                for j in [i-1,i+1,i-256,i+256] {
                    if j<gentle.len() && std::mem::take(&mut gentle[j]) {pending.push(j);}
                }
            }
            largest=largest.max(count);
        }
        println!("seed 523, 2048 m, largest gentle land patch {largest}/{}",field.len());
        assert!(largest>field.len()/5);
        let rendered=preview(&root,&json!({"draft":d})).unwrap();
        let samples=decode_heights(&rendered);
        assert!(samples.iter().enumerate().all(|(i,&v)|v==field[(i/512/2)*256+(i%512)/2]));
        d.strokes.push(Stroke{kind:"raise".into(),x:0.,y:0.,radius:128.,strength:3.,points:None});
        let edited=height_field(&root,&d).unwrap();
        bake_height_strokes(&root,&mut d).unwrap();
        assert!(d.generation.processing.is_none() && !d.generation.realistic);
        assert_eq!(edited,height_field(&root,&d).unwrap());
        std::fs::remove_dir_all(root).unwrap();
    }
    fn land_cells(rendered: &Value) -> usize {
        let sea = ((rendered["waterZ"].as_f64().unwrap() + 1024.) * 32.).round() as u16;
        decode_heights(rendered)
            .into_iter()
            .filter(|raw| *raw > sea)
            .count()
    }
    #[test]
    fn sea_level_moves_only_the_water_surface() {
        let root = project();
        let mut draft = defaults(523);
        draft.generation.auto_water_depth = false;
        let mut captured = std::env::var_os("OPENSCP_MAP_EDITOR_SEA_CAPTURE")
            .map(|_| serde_json::Map::new());
        for mode in ["empty", "coastal", "noise", "grayscale"] {
            match mode {
                "noise" => {
                    draft.generation.mode = "noise".into();
                    draft.generation.noise = Some(sc_map::procedural::NoiseSettings::default());
                }
                "grayscale" => {
                    let input = root.join("gray.png");
                    let mut image = image::GrayImage::new(64, 64);
                    for y in 0..64 {
                        for x in 0..64 {
                            image.put_pixel(x, y, image::Luma([((x * 4 + y) % 256) as u8]));
                        }
                    }
                    image.save(&input).unwrap();
                    draft.generation.mode = "grayscale".into();
                    draft.generation.asset = import_height(&root, &json!({"path":input}))
                        .unwrap()["asset"]
                        .as_str()
                        .unwrap()
                        .into();
                }
                _ => {}
            }
            let mut render = |sea: f64| {
                draft.sea_level = sea;
                preview(&root, &json!({"draft": draft})).unwrap()
            };
            let (high, middle, low) = (render(-800.), render(-870.), render(-920.));
            assert_eq!(decode_heights(&high), decode_heights(&middle), "{mode}");
            assert_eq!(decode_heights(&low), decode_heights(&middle), "{mode}");
            for (rendered, sea) in [(&high, -800.), (&middle, -870.), (&low, -920.)] {
                assert_eq!(rendered["waterZ"].as_f64(), Some(sea), "{mode}");
            }
            assert!(
                land_cells(&low) > land_cells(&middle)
                    && land_cells(&middle) > land_cells(&high),
                "{mode}"
            );
            // Water is a surface, not a requirement: below the terrain it does not exist.
            let dry = render(-1000.);
            let heights = decode_heights(&dry);
            let sea = ((-1000_f64 + 1024.) * 32.).round() as u16;
            assert!(
                heights.iter().all(|raw| *raw > sea),
                "{mode}: a level under the terrain leaves no water"
            );
            assert_eq!(land_cells(&dry), heights.len(), "{mode}");
            // Optional browser fixture: the same verified previews for visual acceptance.
            if let Some(captured) = captured.as_mut() {
                let levels = [(-800., &high), (-870., &middle), (-920., &low), (-1000., &dry)].map(
                    |(sea, rendered)| {
                        let mut at = draft.clone();
                        at.sea_level = sea;
                        json!({"seaLevel":sea,"draft":at,"preview":rendered})
                    },
                );
                captured.insert(mode.into(), json!(levels));
            }
        }
        if let Some(path) = std::env::var_os("OPENSCP_MAP_EDITOR_SEA_CAPTURE") {
            std::fs::write(
                path,
                serde_json::to_vec(&Value::Object(captured.unwrap_or_default())).unwrap(),
            )
            .unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    /// Total of one resource map in a preview, by native map id.
    fn resource_total(rendered: &Value, id: u32) -> i64 {
        rendered["staticLayers"]["sources"][0]["maps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|map| map["id"] == id)
            .unwrap()["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_i64().unwrap())
            .sum()
    }
    #[test]
    fn a_map_needs_a_highway_and_nothing_else() {
        let mut draft = defaults(523);
        assert!(validate(&draft).is_ok());
        // The one structural requirement: without a highway there is no map.
        draft.routes.retain(|route| route.kind != "highway");
        assert!(validate(&draft).is_ok());
        assert_eq!(ensure_buildable(&draft).unwrap_err(), "mapEditor.highwayRequired");
        // Water and resources are the author's business and are never required.
        draft.sea_level = -1000.;
        draft.resource_layers.clear();
        draft.routes.push(Route { smooth: None, manual_elevation: None, snap_to_ground: None, id: "route-99".into(), kind: "highway".into(), vertices: vec![] });
        assert!(validate(&draft).is_ok());
    }
    #[test]
    fn no_generation_mode_presets_resources() {
        const SOIL: u32 = 0x28f8_96a4;
        const WATER_TABLE: u32 = 0x0f92_dc56;
        const COAL: u32 = 0xd779_c976;
        const ORE: u32 = 0xd74a_f22b;
        const OIL: u32 = 0x76d1_0ff2;
        const FOREST: u32 = 0x1d52_be3e;
        let root = project();
        // Half Coast, grayscale and noise all define terrain only.
        let mut draft = defaults(523);
        for mode in ["empty", "coastal", "noise", "grayscale"] {
            match mode {
                "noise" => {
                    draft.generation.mode = "noise".into();
                    draft.generation.noise = Some(sc_map::procedural::NoiseSettings::default());
                }
                "grayscale" => {
                    let input = root.join("gray.png");
                    let mut image = image::GrayImage::new(64, 64);
                    for y in 0..64 {
                        for x in 0..64 {
                            image.put_pixel(x, y, image::Luma([((x * 4 + y) % 256) as u8]));
                        }
                    }
                    image.save(&input).unwrap();
                    draft.generation.mode = "grayscale".into();
                    draft.generation.asset = import_height(&root, &json!({"path":input}))
                        .unwrap()["asset"]
                        .as_str()
                        .unwrap()
                        .into();
                }
                _ => {}
            }
            let rendered = preview(&root, &json!({"draft": draft})).unwrap();
            for id in [SOIL, WATER_TABLE, COAL, ORE, OIL, FOREST] {
                assert_eq!(resource_total(&rendered, id), 0, "{mode} {id:08X}");
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn legacy_documents_keep_their_absolute_terrain_and_gain_an_explicit_base() {
        let root = project();
        let initial = open(&root).unwrap();
        let saved = save(
            &root,
            &json!({"revision":initial["revision"],"draft":initial["draft"],"recipe":initial["recipe"],"metadata":{}}),
        )
        .unwrap();
        // Only the editor gate matters here: sources are not configured in this fixture.
        let gated = |state: &Value| {
            state["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["detail"] == "mapEditor.buildDraftPending")
        };
        assert!(!gated(&saved));
        assert_eq!(saved["draft"]["generation"]["base"].as_f64(), Some(-870.));
        // A default document saved before `base` existed still passes the build gate.
        let path = saved["manifest"]["map_editor"]["schema"].as_str().unwrap();
        let mut untouched = saved["draft"].clone();
        untouched["generation"].as_object_mut().unwrap().remove("base");
        save_json(&root, path, &untouched, true).unwrap();
        let reopened = open(&root).unwrap();
        assert!(!gated(&reopened));
        assert_eq!(reopened["draft"]["generation"]["base"].as_f64(), Some(-870.));
        // An edited document keeps the terrain it showed; the sea level now only moves the water.
        let mut legacy = untouched;
        legacy["generation"]["mode"] = json!("noise");
        // Manual bathymetry retains the legacy sea-level-independent terrain contract.
        legacy["generation"]["autoWaterDepth"] = json!(false);
        legacy["generation"]["amplitude"] = json!(150.);
        legacy["seaLevel"] = json!(-700.);
        save_json(&root, "schemas/map/editor-legacy.json", &legacy, false).unwrap();
        let mut manifest = saved["manifest"].clone();
        manifest["map_editor"] = json!({"version":1,"schema":"schemas/map/editor-legacy.json"});
        save_json(&root, "package.json", &manifest, true).unwrap();
        let opened = open(&root).unwrap();
        assert_eq!(opened["draft"]["generation"]["base"].as_f64(), Some(-700.));
        let mut draft = opened["draft"].clone();
        draft["seaLevel"] = json!(-850.);
        assert_eq!(
            preview(&root, &json!({"draft":draft})).unwrap()["heightPngBase64"],
            preview(&root, &json!({"draft":opened["draft"]})).unwrap()["heightPngBase64"]
        );
        for (base, valid) in [(-920., false), (-870., true), (900., false)] {
            draft["generation"]["base"] = json!(base);
            assert_eq!(preview(&root, &json!({"draft":draft})).is_ok(), valid);
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn import_reports_the_native_peak_for_default_placement() {
        let root = project();
        let input = root.join("peak.png");
        let mut image = image::GrayImage::new(2, 2);
        image.put_pixel(0, 0, image::Luma([128]));
        image.save(&input).unwrap();
        let imported = import_height(&root, &json!({"path": input})).unwrap();
        let peak = imported["peakMeters"].as_f64().unwrap();
        assert!((peak - 4.0).abs() < 0.1, "{peak}");
        let minimum = imported["minimumMeters"].as_f64().unwrap();
        assert!((minimum + 1024.0).abs() < 0.1, "{minimum}");
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod recipe_acceptance {
    use super::*;
    #[test]
    #[ignore = "requires OPENSCP_HALF_COAST_SOURCE_DIR and a new OPENSCP_MAP_EDITOR_REPRO"]
    fn saved_8k_highway_readback_across_terrain_modes() {
        let source =
            std::path::PathBuf::from(std::env::var_os("OPENSCP_HALF_COAST_SOURCE_DIR").unwrap());
        let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_MAP_EDITOR_REPRO").unwrap());
        std::fs::create_dir(&root).unwrap();
        save_json(&root,"package.json",&json!({"format":"openscp.mod","mod_type":"map","name":"8K highway readback","author":"OpenSCP","description":"Highway readback"}),false).unwrap();
        super::super::initialize_workflow(&root,"Map sample","OpenSCP","Acceptance","map","half-coast",Some(read_json(&root.join("package.json")).unwrap())).unwrap();
        let initial = open(&root).unwrap();
        let mut recipe = initial["recipe"].clone();
        for (key, file) in [
            ("terrain", "SimCity_RegionTerrain0.package"),
            ("ep1", "SimCityDataEP1.package"),
            ("app", "SimCity_App.package"),
            ("game", "SimCity_Game.package"),
            ("locale", "Locale/en-us/Data.package"),
        ] {
            recipe["sources"][key] = json!(source.join(file));
        }
        recipe["shared_sources"]["launcher"] = json!(source.join("000_LauncherTweak.package"));
        recipe["shared_sources"]["panel"] = json!(source.join("openscp-panel-runtime-v1.package"));
        let gray = root.join("slope.png");
        image::GrayImage::from_fn(128, 128, |x, y| image::Luma([((x + y) / 4 + 160) as u8]))
            .save(&gray).unwrap();
        let asset = import_height(&root, &json!({"path":gray})).unwrap()["asset"].clone();
        let mut failures = vec![];
        for mode in ["noise", "grayscale"] {
            for drawn in [false, true] {
                let mut draft = defaults(523);
                draft.generation.mode = mode.into();
                draft.generation.base = -820.;
                if mode == "grayscale" {
                    draft.generation.asset = asset.as_str().unwrap().to_owned();
                }
                draft.routes.retain(|route| route.kind == "highway");
                if drawn {
                    draft.routes[0].vertices = vec![
                        [-4096.25, -1023.93, -800.], [0., -1023.93, -800.], [9500., -1023.93, -800.],
                    ];
                }
                let revision = open(&root).unwrap()["revision"].clone();
                save(&root, &json!({"revision":revision,"draft":draft,"recipe":recipe})).unwrap();
                let ticket = super::super::map_project::project_schema(&root).unwrap().unwrap();
                let (tx, _) = std::sync::mpsc::channel();
                match super::super::map_project::build_saved(&root, &ticket, tx) {
                    Ok(result) => println!("{mode} hand-drawn={drawn} SHA256 {}", result.sha256),
                    Err(error) => failures.push(format!("{mode} hand-drawn={drawn} {error}")),
                }
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }

    #[test]
    #[ignore = "requires OPENSCP_HALF_COAST_SOURCE_DIR and OPENSCP_MAP_EDITOR_REPRO"]
    fn a_sixteen_kilometre_map_packages_at_the_same_precision() {
        let source =
            std::path::PathBuf::from(std::env::var_os("OPENSCP_HALF_COAST_SOURCE_DIR").unwrap());
        let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_MAP_EDITOR_REPRO").unwrap());
        std::fs::create_dir(&root).unwrap();
        save_json(&root,"package.json",&json!({"format":"openscp.mod","mod_type":"map","name":"Sixteen km map","author":"OpenSCP","description":"Uniform precision acceptance"}),false).unwrap();
        super::super::initialize_workflow(&root,"Map sample","OpenSCP","Acceptance","map","half-coast",Some(read_json(&root.join("package.json")).unwrap())).unwrap();
        let initial = open(&root).unwrap();
        let mut recipe = initial["recipe"].clone();
        for (key, file) in [
            ("terrain", "SimCity_RegionTerrain0.package"),
            ("ep1", "SimCityDataEP1.package"),
            ("app", "SimCity_App.package"),
            ("game", "SimCity_Game.package"),
            ("locale", "Locale/en-us/Data.package"),
        ] {
            recipe["sources"][key] = json!(source.join(file));
        }
        recipe["shared_sources"]["launcher"] = json!(source.join("000_LauncherTweak.package"));
        recipe["shared_sources"]["panel"] = json!(source.join("openscp-panel-runtime-v1.package"));
        let mut draft: Draft = serde_json::from_value(initial["draft"].clone()).unwrap();
        draft.side_meters = 16384.;
        draft.generation.mode = "noise".into();
        draft.generation.noise = Some(sc_map::procedural::NoiseSettings::default());
        let saved = save(
            &root,
            &json!({"revision":initial["revision"],"draft":draft,"recipe":recipe}),
        )
        .unwrap();
        assert_eq!(saved["draft"]["sideMeters"].as_f64(), Some(16384.));
        let ticket = super::super::map_project::project_schema(&root)
            .unwrap()
            .unwrap();
        let (tx, _) = std::sync::mpsc::channel();
        let result = super::super::map_project::build_saved(&root, &ticket, tx).unwrap();
        assert_ne!(result.sha256, sc_map::half_coast::GOLDEN_SHA256);
        println!("Sixteen km map SHA256 {}", result.sha256);
    }
    #[test]
    #[ignore = "requires OPENSCP_HALF_COAST_SOURCE_DIR and OPENSCP_MAP_EDITOR_REPRO"]
    fn a_smaller_square_city_packages_and_differs_from_the_material() {
        let source =
            std::path::PathBuf::from(std::env::var_os("OPENSCP_HALF_COAST_SOURCE_DIR").unwrap());
        let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_MAP_EDITOR_REPRO").unwrap());
        std::fs::create_dir(&root).unwrap();
        save_json(&root,"package.json",&json!({"format":"openscp.mod","mod_type":"map","name":"Half size map","author":"OpenSCP","description":"Square size acceptance"}),false).unwrap();
        super::super::initialize_workflow(&root,"Map sample","OpenSCP","Acceptance","map","half-coast",Some(read_json(&root.join("package.json")).unwrap())).unwrap();
        let initial = open(&root).unwrap();
        let mut recipe = initial["recipe"].clone();
        for (key, file) in [
            ("terrain", "SimCity_RegionTerrain0.package"),
            ("ep1", "SimCityDataEP1.package"),
            ("app", "SimCity_App.package"),
            ("game", "SimCity_Game.package"),
            ("locale", "Locale/en-us/Data.package"),
        ] {
            recipe["sources"][key] = json!(source.join(file));
        }
        recipe["shared_sources"]["launcher"] = json!(source.join("000_LauncherTweak.package"));
        recipe["shared_sources"]["panel"] = json!(source.join("openscp-panel-runtime-v1.package"));
        let mut draft: Draft = serde_json::from_value(initial["draft"].clone()).unwrap();
        draft.cities[0].size = 4096.;
        let saved = save(
            &root,
            &json!({"revision":initial["revision"],"draft":draft,"recipe":recipe}),
        )
        .unwrap();
        let ticket = super::super::map_project::project_schema(&root)
            .unwrap()
            .unwrap();
        let (tx, _) = std::sync::mpsc::channel();
        let result = super::super::map_project::build_saved(&root, &ticket, tx).unwrap();
        let bytes = std::fs::read(&result.path).unwrap();
        assert_ne!(result.sha256, sc_map::half_coast::GOLDEN_SHA256);
        assert!(bytes.len() > 1024);
        println!("Half-size square city SHA256 {} ({} bytes)", result.sha256, bytes.len());
        let _ = saved;
    }
    #[test]
    #[ignore = "requires OPENSCP_HALF_COAST_SOURCE_DIR, OPENSCP_HALF_COAST_REFERENCE and a new OPENSCP_MAP_EDITOR_REPRO output directory"]
    fn saved_editor_baseline_uses_native_processor_and_applies_strokes() {
        let source =
            std::path::PathBuf::from(std::env::var_os("OPENSCP_HALF_COAST_SOURCE_DIR").unwrap());
        let reference =
            std::fs::read(std::env::var_os("OPENSCP_HALF_COAST_REFERENCE").unwrap()).unwrap();
        assert_eq!(digest(&reference), sc_map::half_coast::GOLDEN_SHA256);
        let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_MAP_EDITOR_REPRO").unwrap());
        std::fs::create_dir(&root).unwrap();
        save_json(&root,"package.json",&json!({"format":"openscp.mod","mod_type":"map","name":"Map editor reproduction","author":"OpenSCP","description":"Map editor recipe acceptance"}),false).unwrap();
        super::super::initialize_workflow(&root,"Map sample","OpenSCP","Acceptance","map","half-coast",Some(read_json(&root.join("package.json")).unwrap())).unwrap();
        let initial = open(&root).unwrap();
        let mut recipe = initial["recipe"].clone();
        for (key, file) in [
            ("terrain", "SimCity_RegionTerrain0.package"),
            ("ep1", "SimCityDataEP1.package"),
            ("app", "SimCity_App.package"),
            ("game", "SimCity_Game.package"),
            ("locale", "Locale/en-us/Data.package"),
        ] {
            recipe["sources"][key] = json!(source.join(file));
        }
        recipe["shared_sources"]["launcher"] = json!(source.join("000_LauncherTweak.package"));
        recipe["shared_sources"]["panel"] = json!(source.join("openscp-panel-runtime-v1.package"));
        recipe["language"] = json!("zh-TW");
        let saved = save(
            &root,
            &json!({"revision":initial["revision"],"draft":initial["draft"],"recipe":recipe}),
        )
        .unwrap();
        assert!(
            saved["diagnostics"].as_array().unwrap().is_empty(),
            "{}",
            saved["diagnostics"]
        );
        let ticket = super::super::map_project::project_schema(&root)
            .unwrap()
            .unwrap();
        let (tx, _) = std::sync::mpsc::channel();
        let result = super::super::map_project::build_saved(&root, &ticket, tx).unwrap();
        assert_ne!(std::fs::read(&result.path).unwrap(), reference);
        let ledger = read_json(&result.path.parent().unwrap().join("build.json")).unwrap();
        assert_eq!(ledger["native8k"]["contract"], sc_map::native_8k::CONTRACT);
        assert_eq!(ledger["native8k"]["highwayConnectionControllers"], 2);
        assert!(!ledger["native8k"]["pendingGameAcceptance"].to_string().contains("abandoned RCI"));
        println!("Saved map editor baseline SHA256 {}", result.sha256);
        let mut draft: Draft = serde_json::from_value(saved["draft"].clone()).unwrap();
        draft.strokes.push(Stroke {
            kind: "raise".into(),
            x: 1000.,
            y: 0.,
            radius: 256.,
            strength: 64.,
            points: None,
        });
        let saved = save(
            &root,
            &json!({"revision":saved["revision"],"draft":draft,"recipe":recipe}),
        )
        .unwrap();
        assert!(
            !saved["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["detail"] == "mapEditor.buildDraftPending"),
            "the compiler consumes drafts; nothing may be reported as pending"
        );
        let ticket = super::super::map_project::project_schema(&root)
            .unwrap()
            .unwrap();
        let (tx, _) = std::sync::mpsc::channel();
        let edited = super::super::map_project::build_saved(&root, &ticket, tx).unwrap();
        assert_ne!(
            edited.sha256,
            result.sha256,
            "an edited draft must compile its own map"
        );
        let mut opted_in = saved["draft"].clone();
        opted_in["autoClearAbandonedRci"] = json!(true);
        let enabled = save(&root, &json!({
            "revision":saved["revision"],"draft":opted_in,"recipe":recipe
        })).unwrap();
        assert!(enabled["draft"].get("autoClearAbandonedRci").is_none());
        let ticket = super::super::map_project::project_schema(&root).unwrap().unwrap();
        let (tx, _) = std::sync::mpsc::channel();
        let migrated = super::super::map_project::build_saved(&root, &ticket, tx).unwrap();
        assert_eq!(edited.sha256, migrated.sha256);
    }

    #[test]
    fn biome_selection_persists_updates_preview_and_validates_presets() {
        let root = crate::test_scratch::scratch_base()
            .join(format!("openscp-biome-selection-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        super::super::initialize(
            &root,
            "生态测试",
            "Editor tests",
            "Biome selection acceptance",
            "map",
            "half-coast",
        )
        .unwrap();
        let initial = open(&root).unwrap();
        // Default temperate omits `biome` in JSON so untouched documents stay canonical.
        assert!(initial["draft"].get("biome").is_none());
        let default_preview = preview(&root, &json!({"draft": initial["draft"]})).unwrap();
        assert_eq!(default_preview["biome"], "temperate");
        assert_eq!(default_preview["desert"], false);

        let mut draft: Draft = serde_json::from_value(initial["draft"].clone()).unwrap();
        draft.biome = "desert".into();
        let saved = save(
            &root,
            &json!({"revision": initial["revision"], "draft": draft, "recipe": initial["recipe"]}),
        )
        .unwrap();
        assert_eq!(saved["draft"]["biome"], "desert");
        let desert_preview = preview(&root, &json!({"draft": saved["draft"]})).unwrap();
        assert_eq!(desert_preview["biome"], "desert");
        assert_eq!(desert_preview["desert"], true);

        for valid in ["coastal", "tropical", "delta", "temperate"] {
            let mut next: Draft = serde_json::from_value(saved["draft"].clone()).unwrap();
            next.biome = valid.into();
            let p = preview(&root, &json!({"draft": next})).unwrap();
            assert_eq!(p["biome"], valid);
            assert_eq!(p["desert"], false);
        }

        let mut invalid: Draft = serde_json::from_value(saved["draft"].clone()).unwrap();
        invalid.biome = "lunar".into();
        assert_eq!(
            preview(&root, &json!({"draft": invalid})).unwrap_err(),
            "mapEditor.invalidBiome"
        );
    }
}

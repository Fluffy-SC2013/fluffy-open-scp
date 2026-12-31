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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landform: Option<sc_map::procedural::landform::Landform>,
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
    /// Regional ecology / biome preset (`temperate`, `coastal`, `tropical`, `desert`, `delta`, `tundra`).
    #[serde(default = "default_biome", skip_serializing_if = "is_default_biome")]
    pub biome: String,
    pub side_meters: f64,
    pub sea_level: f64,
    pub generation: Generation,
    pub cities: Vec<City>,
    /// Each entry is a separate Great Works site in world metres, in placement order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub great_works: Vec<[f32; 2]>,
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
            gray_view: None, processing: None, realistic: false, landform: None,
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
        great_works: vec![],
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

pub(super) fn validate(d: &Draft) -> Result<(), String> {
    sc_map::authored_environment::Biome::parse(&d.biome)?;
    if let Some(settings) = d.generation.landform {
        if !d.generation.realistic || d.generation.noise.is_some() {
            return Err("mapEditor.invalidDraft".into());
        }
        settings.validate()?;
    }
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
    let mut sites = std::collections::BTreeSet::new();
    if d.great_works.iter().any(|&[x, y]| {
        !x.is_finite() || !y.is_finite()
            || !sites.insert([(x + 0.).to_bits(), (y + 0.).to_bits()])
            || !d.cities.iter().any(|city| {
            let (w, h) = city.extent();
            (f64::from(x) - city.x).abs() <= w * 0.5 && (f64::from(y) - city.y).abs() <= h * 0.5
        })
    }) {
        return Err("mapEditor.invalidGreatWork".into());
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

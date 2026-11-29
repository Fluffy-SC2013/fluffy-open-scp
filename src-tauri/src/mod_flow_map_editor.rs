//! Saved map editor document and 3D preview. Native writes remain gated by
//! the verified recipe; drafts never silently fall back to an unedited map.
use super::{Schema, digest, read_json, safe_path, save_json};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, io::Cursor, path::Path};

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Generation {
    pub mode: String,
    pub seed: u32,
    pub amplitude: f64,
    pub frequency: f64,
    pub asset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noise: Option<sc_map::procedural::NoiseSettings>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct City {
    pub uid: String,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub name_zh: String,
    pub name_en: String,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Stroke {
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub strength: f64,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Route {
    pub id: String,
    pub kind: String,
    pub vertices: Vec<[f32; 3]>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Draft {
    pub version: u32,
    pub side_meters: f64,
    pub sea_level: f64,
    pub generation: Generation,
    pub cities: Vec<City>,
    pub strokes: Vec<Stroke>,
    pub routes: Vec<Route>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_layers: Vec<super::map_editor_generation::ResourceLayer>,
}
fn defaults(seed: u32) -> Draft {
    Draft {
        version: 1,
        side_meters: 8192.,
        sea_level: -870.,
        generation: Generation {
            mode: "coastal".into(),
            seed,
            amplitude: 24.,
            frequency: 4.,
            asset: String::new(),
            noise: None,
        },
        cities: vec![City {
            uid: "1026".into(),
            x: 0.,
            y: 0.,
            size: 8192.,
            name_zh: "东岸".into(),
            name_en: "East Shore".into(),
        }],
        strokes: vec![],
        resource_layers: vec![],
        routes: sc_map::half_coast::routes()
            .into_iter()
            .enumerate()
            .map(|(i, r)| Route {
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
            .collect(),
    }
}
fn validate(d: &Draft) -> Result<(), String> {
    if let Some(settings) = &d.generation.noise {settings.validate()?;}
    super::map_editor_generation::validate(&d.resource_layers)?;
    if d.version != 1
        || !d.side_meters.is_finite()
        || !(2048.0..=32768.).contains(&d.side_meters)
        || !d.sea_level.is_finite()
        || !(-1000.0..=1000.).contains(&d.sea_level)
        || !["coastal", "noise", "grayscale"].contains(&d.generation.mode.as_str())
        || !d.generation.amplitude.is_finite()
        || !(0.1..=512.).contains(&d.generation.amplitude)
        || !d.generation.frequency.is_finite()
        || !(0.001..=128.).contains(&d.generation.frequency)
        || d.strokes.len() > 256
        || d.cities.len() > 64
        || d.routes.len() > 256
    {
        return Err("mapEditor.invalidDraft".into());
    }
    let mut ids = std::collections::BTreeSet::new();
    for c in &d.cities {
        if !ids.insert(&c.uid)
            || c.uid.is_empty()
            || ![c.x, c.y, c.size].into_iter().all(f64::is_finite)
            || !(256.0..=d.side_meters).contains(&c.size)
            || c.x.abs() + c.size / 2. > d.side_meters / 2.
            || c.y.abs() + c.size / 2. > d.side_meters / 2.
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
                "erase",
            ]
            .contains(&s.kind.as_str())
        {
            return Err("mapEditor.invalidStroke".into());
        }
    }
    let mut route_ids = std::collections::BTreeSet::new();
    for route in &d.routes {
        if !route_ids.insert(&route.id)
            || route.vertices.len() < 2
            || route.vertices.len() > 1024
            || !["highway", "road", "rail", "shipping", "shore", "air"]
                .contains(&route.kind.as_str())
            || route.vertices.iter().flatten().any(|v| !v.is_finite())
        {
            return Err("mapEditor.invalidRoute".into());
        }
    }
    Ok(())
}
fn load(root: &Path, manifest: &Value, seed: u32) -> Result<Draft, String> {
    let draft = if let Some(path) = manifest["map_editor"]["schema"].as_str() {
        serde_json::from_value(read_json(&safe_path(root, path)?)?).map_err(|e| e.to_string())?
    } else {
        defaults(seed)
    };
    validate(&draft)?;
    Ok(draft)
}
pub(super) fn open(root: &Path) -> Result<Value, String> {
    let mut state = super::inspect(root)?;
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
    let recipe = state
        .schemas
        .iter()
        .find(|s| s.kind == "map-recipe")
        .map(|s| s.config.clone())
        .unwrap_or_else(super::map_recipe::default_config);
    let seed = recipe["seed"].as_u64().unwrap_or(523) as u32;
    let draft = load(root, &state.manifest, seed)?;
    Ok(
        json!({"manifest":state.manifest,"revision":state.revision,"draft":draft,"recipe":recipe,"diagnostics":state.diagnostics}),
    )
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
    validate(&draft)?;
    if draft.generation.mode == "grayscale" {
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
        if d.generation.mode == "grayscale" {
            inputs.insert(
                "map-editor:grayscale".into(),
                super::file_digest(&safe_path(root, &d.generation.asset)?)?,
            );
        }
        let mut comparable = d.clone();
        let baseline = defaults(seed);
        if comparable.cities.len() == 1 {
            comparable.cities[0].name_zh = baseline.cities[0].name_zh.clone();
            comparable.cities[0].name_en = baseline.cities[0].name_en.clone();
        }
        if comparable != baseline {
            return Err("mapEditor.buildDraftPending".to_string());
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
    validate(&d)?;
    let side = 512usize;
    let mut terrain = if d.generation.mode == "coastal" {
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
            d.sea_level,
            d.sea_level - d.generation.amplitude,
            d.sea_level + d.generation.amplitude,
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
        let heights=values.iter().map(|n|((d.sea_level+(n*2.-1.)*d.generation.amplitude+1024.)*32.).round().clamp(0.,65535.) as u16).collect();
        sc_map::terrain::Terrain {side,side_meters:d.side_meters,sea_level:d.sea_level,heights}
    } else {
        sc_map::terrain::Terrain::noise(
            side,
            d.side_meters,
            d.sea_level,
            d.generation.seed,
            d.generation.amplitude,
            d.generation.frequency,
        )?
    };
    let mut maps: BTreeMap<&str, Vec<i32>> = ["forest", "waterTable", "coal", "ore", "oil", "soil", "windSpeed", "radiation", "groundPollution"]
        .into_iter()
        .map(|key| (key, vec![0; side * side]))
        .collect();
    maps.get_mut("soil").unwrap().fill(65535);
    let mut wind_directions = vec![90.; d.cities.len()];
    if d.generation.mode == "coastal" {
        for key in ["waterTable", "coal", "ore", "oil"] {
            maps.get_mut(key).unwrap().fill(65534);
        }
        let field = sc_properties::region_authoring::generate_coastal_forest(
            sc_properties::region_authoring::CoastalRegionSpec {
                seed: d.generation.seed,
            },
        )?;
        maps.insert(
            "forest",
            (0..side * side)
                .map(|i| {
                    field[(i / side * (512 / side) + 512 / side / 2) * 512
                        + i % side * (512 / side)
                        + 512 / side / 2]
                })
                .collect(),
        );
        let offset = (d.sea_level + 870.) * 32.;
        for value in &mut terrain.heights {
            *value = (f64::from(*value) + offset).round().clamp(0., 65535.) as u16;
        }
    }
    let terrain_preview=super::map_editor_generation::terrain_preview(&terrain)?;
    for s in &d.strokes {
        if s.kind == "wind" {
            for (i, city) in d.cities.iter().enumerate() {
                if (s.x-city.x).abs() <= city.size/2. && (s.y-city.y).abs() <= city.size/2. { wind_directions[i] = s.strength; }
            }
        } else if ["raise", "lower", "level"].contains(&s.kind.as_str()) {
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
                    if s.kind == "lower" {
                        -strength
                    } else {
                        strength
                    },
                )?;
            }
        }
    }
    let resource_previews=super::map_editor_generation::apply(&d.resource_layers,&terrain,&mut maps)?;
    for s in d.strokes.iter().filter(|s| !["raise","lower","level","wind"].contains(&s.kind.as_str())) {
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
    let resource_maps=maps.into_iter().map(|(kind,values)|json!({"id":match kind {"forest"=>0x1d52be3eu32,"coal"=>0xd779c976,"ore"=>0xd74af22b,"oil"=>0x76d10ff2,"soil"=>0x28f896a4,"windSpeed"=>0x5b9db0f3,"radiation"=>0x1d716f2e,"groundPollution"=>0xf69df1c6,_=>0x0f92dc56},"size":side,"values":values})).collect::<Vec<_>>();
    Ok(
        json!({"generationPreviews":{"terrain":terrain_preview,"resources":resource_previews},"windArrows":d.cities.iter().enumerate().map(|(i,c)|json!({"site":c.uid,"x":c.x,"y":c.y,"direction":wind_directions[i]})).collect::<Vec<_>>(),"size":side,"metersPerPixel":d.side_meters/side as f64,"originWorld":[-d.side_meters/2.,-d.side_meters/2.],"heightPngBase64":png(heights)?,"groundPngBase64":png(ground)?,"heightDiv":32,"heightBias":-1024,"waterZ":d.sea_level,"desert":false,"displayName":null,"displayNameEn":null,"brushes":[],"plots":d.cities.iter().map(|c|json!({"uid":c.uid,"x":c.x,"y":c.y,"z":d.sea_level+24.,"size":c.size,"name":c.name_zh,"nameEn":c.name_en,"kind":"city"})).collect::<Vec<_>>(),"staticLayers":{"sources":[{"site":"editor","origin":[0,0],"bounds":[-d.side_meters/2.,-d.side_meters/2.,d.side_meters/2.,d.side_meters/2.],"maps":resource_maps,"curves":[]}],"template":"editor","cities":[]}}),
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
    sc_map::terrain::Terrain::import_image(&bytes, 8192., -870., -894., -846.)?;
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
    Ok(json!({"asset":asset}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn project() -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "openscp-map-editor-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        save_json(&root,"package.json",&json!({"format":"openscp.mod","mod_type":"map","name":"地图编辑测试","author":"Editor tests","description":"Map editor acceptance"}),false).unwrap();
        root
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
        });
        let saved=save(&root,&json!({"revision":initial["revision"],"draft":draft,"recipe":initial["recipe"],"metadata":{"author":"Edited author"}})).unwrap();
        assert_eq!(saved["draft"]["cities"][0]["x"].as_f64(), Some(512.));
        assert_eq!(saved["manifest"]["author"], "Edited author");
        assert_eq!(open(&root).unwrap()["draft"], saved["draft"]);
        assert!(
            saved["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["detail"] == "mapEditor.buildDraftPending")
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
            draft.strokes.push(Stroke {kind: kind.into(),x:0.,y:0.,radius:256.,strength:32767.});
        }
        draft.strokes.push(Stroke {kind:"wind".into(),x:0.,y:0.,radius:256.,strength:270.});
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
            id:"coal-1".into(),kind:"coal".into(),enabled:true,seed:54,frequency:6.,noise:sc_map::procedural::NoiseSettings::default(),coverage:1.,density:0.2,blend:"replace".into()
        });
        draft.strokes.push(Stroke{kind:"coal".into(),x:0.,y:0.,radius:256.,strength:54321.});
        let saved=save(&root,&json!({"revision":initial["revision"],"draft":draft,"recipe":initial["recipe"]})).unwrap();
        assert_eq!(open(&root).unwrap()["draft"],saved["draft"]);
        let result=preview(&root,&json!({"draft":saved["draft"]})).unwrap();
        assert_eq!(result["generationPreviews"]["resources"][0]["id"],"coal-1");
        let maps=result["staticLayers"]["sources"][0]["maps"].as_array().unwrap();
        assert_eq!(maps.iter().find(|m|m["id"]==0xd779c976u32).unwrap()["values"][256*512+256],54321);
        assert!(saved["diagnostics"].as_array().unwrap().iter().any(|d|d["detail"]=="mapEditor.buildDraftPending"));
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod recipe_acceptance {
    use super::*;
    #[test]
    #[ignore = "requires OPENSCP_HALF_COAST_SOURCE_DIR, OPENSCP_HALF_COAST_REFERENCE and a new OPENSCP_MAP_EDITOR_REPRO output directory"]
    fn saved_editor_baseline_builds_identical_and_blocks_unverified_strokes() {
        let source =
            std::path::PathBuf::from(std::env::var_os("OPENSCP_HALF_COAST_SOURCE_DIR").unwrap());
        let reference =
            std::fs::read(std::env::var_os("OPENSCP_HALF_COAST_REFERENCE").unwrap()).unwrap();
        assert_eq!(digest(&reference), sc_map::half_coast::GOLDEN_SHA256);
        let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_MAP_EDITOR_REPRO").unwrap());
        std::fs::create_dir(&root).unwrap();
        save_json(&root,"package.json",&json!({"format":"openscp.mod","mod_type":"map","name":"Map editor reproduction","author":"OpenSCP","description":"Map editor recipe acceptance"}),false).unwrap();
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
        assert_eq!(std::fs::read(&result.path).unwrap(), reference);
        println!("Saved map editor baseline SHA256 {}", result.sha256);
        let mut draft: Draft = serde_json::from_value(saved["draft"].clone()).unwrap();
        draft.strokes.push(Stroke {
            kind: "raise".into(),
            x: 1000.,
            y: 0.,
            radius: 256.,
            strength: 64.,
        });
        let saved = save(
            &root,
            &json!({"revision":saved["revision"],"draft":draft,"recipe":recipe}),
        )
        .unwrap();
        assert!(
            saved["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["detail"] == "mapEditor.buildDraftPending")
        );
        let ticket = super::super::map_project::project_schema(&root)
            .unwrap()
            .unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let error = super::super::map_project::build_saved(&root, &ticket, tx).unwrap_err();
        assert!(error.contains("mapEditor.buildDraftPending"));
        assert_eq!(rx.iter().last().unwrap().detail, json!(error));
    }
}

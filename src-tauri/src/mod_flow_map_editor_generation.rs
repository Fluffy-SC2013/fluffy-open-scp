//! Generator layers run on the final terrain, before local resource strokes.
use sc_map::procedural::{NoiseSettings, TERRAIN_MASKS, TerrainMasks, field};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn is_unrestricted_mask(mask: &str) -> bool {
    mask.is_empty() || mask == "none"
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResourceLayer {
    pub id: String,
    pub kind: String,
    pub enabled: bool,
    pub seed: u32,
    pub frequency: f64,
    pub noise: NoiseSettings,
    pub coverage: f64,
    pub density: f64,
    pub blend: String,
    #[serde(default, skip_serializing_if = "is_unrestricted_mask")]
    pub terrain_mask: String,
}
pub(super) fn validate(layers: &[ResourceLayer]) -> Result<(), String> {
    if layers.len() > 16 {
        return Err("mapEditor.invalidGenerator".into());
    }
    let mut ids = std::collections::BTreeSet::new();
    for layer in layers {
        layer.noise.validate()?;
        if layer.id.is_empty()
            || !ids.insert(&layer.id)
            || (!layer.terrain_mask.is_empty()
                && !TERRAIN_MASKS.contains(&layer.terrain_mask.as_str()))
            || ![
                "forest",
                "soil",
                "waterTable",
                "coal",
                "ore",
                "oil",
                "radiation",
                "groundPollution",
            ]
            .contains(&layer.kind.as_str())
            || !["replace", "max", "add"].contains(&layer.blend.as_str())
            || !layer.frequency.is_finite()
            || !(0.001..=128.).contains(&layer.frequency)
            || !layer.coverage.is_finite()
            || !(0.0..=1.).contains(&layer.coverage)
            || !layer.density.is_finite()
            || !(0.0..=1.).contains(&layer.density)
        {
            return Err("mapEditor.invalidGenerator".into());
        }
    }
    Ok(())
}
fn grayscale(values: &[f64], side: usize) -> Result<String, String> {
    let mut image = image::RgbaImage::new(side as u32, side as u32);
    for (i, value) in values.iter().enumerate() {
        let v = (value.clamp(0., 1.) * 255.).round() as u8;
        // Preview images are north-up; native samples remain south-first.
        image.put_pixel(
            (i % side) as u32,
            (side - 1 - i / side) as u32,
            image::Rgba([v, v, v, 255]),
        );
    }
    super::map_editor::png(image)
}
pub(super) fn terrain_preview(terrain: &sc_map::terrain::Terrain) -> Result<Value, String> {
    let low = *terrain.heights.iter().min().ok_or("Empty terrain")?;
    let high = *terrain.heights.iter().max().unwrap();
    let values: Vec<_> = terrain
        .heights
        .iter()
        .map(|v| f64::from(*v - low) / f64::from((high - low).max(1)))
        .collect();
    Ok(
        json!({"png":grayscale(&values,terrain.side)?,"minHeight":f64::from(low)/32.-1024.,"maxHeight":f64::from(high)/32.-1024.}),
    )
}
// Terrain selection already attenuates the noise before thresholding. Lift
// surviving deposits without expanding the footprint or exceeding density.
fn deposit_gain(layer: &ResourceLayer) -> f64 {
    match (layer.id.as_str(), layer.kind.as_str(), layer.terrain_mask.as_str()) {
        ("wm-oil", "oil", "sedimentary_basin") => 7.0,
        ("wm-coal", "coal", "convex_ridge") => 1.25,
        ("wm-ore", "ore", "convex_ridge") => 1.5,
        _ => 1.0,
    }
}

fn deposit_value(amount: f64, density: f64, gain: f64) -> i32 {
    let original = (amount * 65534.).round() as i32;
    if original == 0 || gain == 1.0 {
        return original;
    }
    let fraction = amount / density;
    let enriched = fraction * gain / (1.0 + (gain - 1.0) * fraction);
    (enriched * density * 65534.).round() as i32
}

pub(super) fn apply(
    layers: &[ResourceLayer],
    terrain: &sc_map::terrain::Terrain,
    raw_per_meter: f64,
    maps: &mut BTreeMap<&str, Vec<i32>>,
) -> Result<Vec<Value>, String> {
    validate(layers)?;
    let masks = layers
        .iter()
        .any(|l| l.enabled && !is_unrestricted_mask(&l.terrain_mask))
        .then(|| TerrainMasks::analyze(terrain, raw_per_meter));
    let mut previews = vec![];
    for layer in layers.iter().filter(|l| l.enabled) {
        let mut noise = field(&layer.noise, layer.seed, layer.frequency, terrain.side)?;
        let coupled = !is_unrestricted_mask(&layer.terrain_mask);
        let values = maps
            .get_mut(layer.kind.as_str())
            .ok_or("mapEditor.invalidGenerator")?;
        let gain = deposit_gain(layer);
        let mut generated = vec![0.; noise.len()];
        let mut occupied = 0usize;
        for i in 0..noise.len() {
            let mask_w = if coupled {
                let w = masks
                    .as_ref()
                    .map_or(1.0, |m| m.weight(&layer.terrain_mask, i));
                noise[i] = (noise[i] * (0.30 + 0.70 * w) * (w > 0.01) as u8 as f64).clamp(0., 1.);
                w
            } else {
                1.0
            };
            // Unrestricted layers ignore terrain and water; terrain-masked layers follow
            // World Machine height/slope/convexity selectors.
            let amount = if layer.coverage <= 0. || mask_w <= 0. {
                0.
            } else {
                ((noise[i] - (1. - layer.coverage)) / layer.coverage).clamp(0., 1.)
                    * layer.density
                    * mask_w
            };
            let value = deposit_value(amount, layer.density, gain);
            if value > 0 {
                occupied += 1;
            }
            generated[i] = f64::from(value) / 65534.;
            values[i] = match layer.blend.as_str() {
                "max" => values[i].max(value),
                "add" => (values[i] + value).min(65534),
                _ => value,
            };
        }
        let cells = noise.len().max(1);
        previews.push(json!({"id":layer.id,"noisePng":grayscale(&noise,terrain.side)?,"resultPng":grayscale(&generated,terrain.side)?,"landCoverage":100.*occupied as f64/cells as f64}));
    }
    Ok(previews)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mineral_presets_keep_empty_cells_and_density_limits() {
        let mut preset = layer();
        for (kind, mask, gain) in [
            ("oil", "sedimentary_basin", 7.0),
            ("coal", "convex_ridge", 1.25),
            ("ore", "convex_ridge", 1.5),
        ] {
            preset.id = format!("wm-{kind}");
            preset.kind = kind.into();
            preset.terrain_mask = mask.into();
            assert_eq!(deposit_gain(&preset), gain);
            assert_eq!(deposit_value(0., 0., gain), 0);
            assert_eq!(deposit_value(0.000001, 1., gain), 0);
            assert_eq!(deposit_value(0.5, 0.5, gain), 32767);
            let mut previous = 0;
            for i in 1..=1000 {
                let x = i as f64 / 1000.;
                let value = deposit_value(x, 1., gain);
                assert!((previous..=65534).contains(&value));
                assert!(value >= deposit_value(x, 1., 1.));
                previous = value;
            }
            preset.id = "generator-1".into();
            assert_eq!(deposit_gain(&preset), 1.);
        }
        assert!((26000..28000).contains(&deposit_value(0.0926, 1., 7.)));
    }

    fn layer() -> ResourceLayer {
        ResourceLayer {
            id: "forest-1".into(),
            kind: "forest".into(),
            enabled: true,
            seed: 523,
            frequency: 4.3,
            noise: NoiseSettings::default(),
            coverage: 1.,
            density: 1.,
            blend: "replace".into(),
            terrain_mask: String::new(),
        }
    }
    #[test]
    fn resources_ignore_terrain_and_water() {
        // The same layer over a drowned map and a fully dry one: identical output.
        let drowned = sc_map::terrain::Terrain {
            side: 2,
            side_meters: 2048.,
            sea_level: 0.,
            heights: vec![0; 4],
        };
        let dry = sc_map::terrain::Terrain {
            side: 2,
            side_meters: 2048.,
            sea_level: 0.,
            heights: vec![65535; 4],
        };
        let mut wet_maps = BTreeMap::from([("forest", vec![0; 4])]);
        let mut dry_maps = BTreeMap::from([("forest", vec![0; 4])]);
        let first = layer();
        let wet = apply(&[first.clone()], &drowned, 32., &mut wet_maps).unwrap();
        let dry_run = apply(&[first.clone()], &dry, 32., &mut dry_maps).unwrap();
        assert_eq!(wet_maps, dry_maps);
        assert_eq!(wet[0]["resultPng"], dry_run[0]["resultPng"]);
        assert!(!wet[0]["noisePng"].as_str().unwrap().is_empty());
        // Default unrestricted layers omit `terrainMask` in saved JSON.
        assert!(serde_json::to_value(&first).unwrap().get("terrainMask").is_none());
        // Blending still follows the layer order.
        let before = wet_maps["forest"].clone();
        let mut second = layer();
        second.id = "forest-2".into();
        second.blend = "add".into();
        apply(&[second.clone()], &drowned, 32., &mut wet_maps).unwrap();
        assert!(wet_maps["forest"][2] > before[2]);
        second.enabled = false;
        let before = wet_maps.clone();
        assert!(
            apply(&[second.clone()], &drowned, 32., &mut wet_maps)
                .unwrap()
                .is_empty()
        );
        assert_eq!(before, wet_maps);
        second.kind = "windSpeed".into();
        assert!(validate(&[second]).is_err());
        assert!(validate(&[first.clone(), first]).is_err());
    }

    #[test]
    fn terrain_masked_layers_couple_to_convex_ridges_valleys_and_shoreline() {
        let side = 32usize;
        let mut heights = vec![0u16; side * side];
        for y in 0..side {
            for x in 0..side {
                let z = if x < 8 {
                    -890.0 // underwater
                } else if (15..=17).contains(&x) {
                    -790.0 - (x as f64 - 16.0).abs() * 20.0 // sharp convex ridge
                } else {
                    -850.0 // flat lowland valley
                };
                heights[y * side + x] = ((z + 1024.0) * 32.0).round() as u16;
            }
        }
        let terrain = sc_map::terrain::Terrain {
            side,
            side_meters: 2048.0,
            sea_level: -870.0,
            heights,
        };
        let mut ore_layer = layer();
        ore_layer.id = "ore-ridge".into();
        ore_layer.kind = "ore".into();
        ore_layer.terrain_mask = "convex_ridge".into();
        let mut water_layer = layer();
        water_layer.id = "water-valley".into();
        water_layer.kind = "waterTable".into();
        water_layer.terrain_mask = "alluvial".into();
        let mut maps = BTreeMap::from([
            ("ore", vec![0; side * side]),
            ("waterTable", vec![0; side * side]),
        ]);
        apply(&[ore_layer, water_layer], &terrain, 32.0, &mut maps).unwrap();
        // Underwater gets neither terrestrial ridge ore nor alluvial groundwater.
        assert_eq!(maps["ore"][16 * side + 2], 0);
        assert_eq!(maps["waterTable"][16 * side + 2], 0);
        // Convex ridge gets rich ore while lowland plain gets groundwater.
        assert!(maps["ore"][16 * side + 16] > maps["ore"][16 * side + 26] + 15000);
        assert!(maps["waterTable"][16 * side + 26] > maps["waterTable"][16 * side + 16] + 10000);
    }
}


pub(super) fn native_terrain_preview(terrain: &sc_map::terrain::Terrain) -> Result<Value,String> {
    let low=*terrain.heights.iter().min().ok_or("Empty terrain")?;
    let high=*terrain.heights.iter().max().unwrap();
    let samples:Vec<f64>=terrain.heights.iter().map(|&v|f64::from(v)/65535.).collect();
    Ok(json!({"png":grayscale(&samples,terrain.side)?,
        "minHeight":sc_map::native_height::world(low),
        "maxHeight":sc_map::native_height::world(high)}))
}

#[cfg(test)]
mod native_preview_tests {
    #[test]
    fn native_preview_shows_adjusted_sample_colours_without_restretching_contrast() {
        let terrain=sc_map::terrain::Terrain {side:2,side_meters:8192.,sea_level:-900.,heights:vec![0,32768,0,32768]};
        let preview=super::native_terrain_preview(&terrain).unwrap();
        use base64::Engine;
        let png=base64::engine::general_purpose::STANDARD.decode(preview["png"].as_str().unwrap()).unwrap();
        let image=image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(image.pixels().map(|p|p.0[0]).max(),Some(128));
        assert!(preview["maxHeight"].as_f64().unwrap().abs()<0.02);
    }
}

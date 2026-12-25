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
// Keep the reach of a water body in metres across preview and EcoMap resolutions.
fn recharge(biome: &str, distance: f64, valley: f64, noise: f64) -> f64 {
    let (base, reach) = match biome {
        "tropical" => (0.76, 800.),
        "delta" => (0.62, 700.),
        "coastal" => (0.42, 600.),
        "desert" => (0.015, 150.),
        _ => (0.32, 420.),
    };
    let shore = (-distance / reach).exp();
    let catchment = shore + (1. - shore) * valley;
    let moisture = base + (1. - base) * catchment;
    if biome == "desert" {
        // Localised oases require both a catchment and a wet noise pocket.
        moisture * (0.08 + 0.92 * ((noise - 0.55) / 0.22).clamp(0., 1.))
    } else {
        moisture * (0.84 + 0.16 * noise)
    }
}

pub(super) fn apply(
    layers: &[ResourceLayer],
    terrain: &sc_map::terrain::Terrain,
    raw_per_meter: f64,
    biome: &str,
    maps: &mut BTreeMap<&str, Vec<i32>>,
) -> Result<Vec<Value>, String> {
    validate(layers)?;
    if !layers.iter().any(|l| l.enabled) {
        return Ok(vec![]);
    }
    let masks = TerrainMasks::analyze(terrain, raw_per_meter);
    let sea = ((terrain.sea_level + 1024.) * raw_per_meter).round();
    let wet: Vec<_> = terrain
        .heights
        .iter()
        .map(|&h| f64::from(h) <= sea)
        .collect();
    let cell = terrain.side_meters / terrain.side as f64;
    let distances = layers
        .iter()
        .any(|l| l.enabled && l.kind == "waterTable")
        .then(|| sc_map::plains::euclidean_distance_cells(&wet, terrain.side));
    // A central derivative alone misses sharp crests and alternating rough terrain.
    let n = terrain.side;
    let suitability: Vec<_> = (0..wet.len())
        .map(|i| {
            // Ignore submerged neighbours: the seabed drop is not a cliff on land.
            let mut grade = 0.0_f64;
            let x = i % n;
            let y = i / n;
            for j in [
                y * n + x.saturating_sub(1),
                y * n + (x + 1).min(n - 1),
                y.saturating_sub(1) * n + x,
                (y + 1).min(n - 1) * n + x,
            ] {
                if wet[j] {
                    continue;
                }
                grade = grade.max(
                    terrain.heights[i].abs_diff(terrain.heights[j]) as f64 / raw_per_meter / cell,
                );
            }
            ((0.30 - grade) / 0.20).clamp(0., 1.)
        })
        .collect();
    let mut previews = vec![];
    for layer in layers.iter().filter(|l| l.enabled) {
        let noise = field(&layer.noise, layer.seed, layer.frequency, terrain.side)?;

        let values = maps
            .get_mut(layer.kind.as_str())
            .ok_or("mapEditor.invalidGenerator")?;

        let mut generated = vec![0.; noise.len()];
        let mut occupied = 0usize;
        for i in 0..noise.len() {
            let w = masks.weight(&layer.terrain_mask, i);
            let coverage = layer.coverage;
            let fraction = if wet[i] || coverage == 0. {
                0.
            } else if layer.kind == "waterTable" {
                let valley = ((0.5 - masks.convexity[i]) * 3.).clamp(0., 1.);
                let distance = distances.as_ref().unwrap()[i] * cell;
                let water = recharge(biome, distance, valley, noise[i]);
                let selector = if layer.terrain_mask == "alluvial" {
                    0.85 + 0.15 * w
                } else {
                    w
                };
                water
                    * selector
                    * suitability[i]
                    * ((noise[i] + coverage - 1.) / coverage.min(0.15)).clamp(0., 1.)
            } else if matches!(layer.kind.as_str(), "coal" | "ore" | "oil") {
                // Geology biases location. Concentration reaches the authored cap in the core.
                let score = noise[i] * (0.85 + 0.15 * w);
                let core = ((score + coverage - 1.) / (0.32 * coverage)).clamp(0., 1.);
                suitability[i] * (1. - (1. - core).powi(3))
            } else {
                let terrain_factor = if matches!(layer.kind.as_str(), "soil" | "forest") {
                    1.
                } else {
                    suitability[i]
                };
                ((noise[i] * (0.30 + 0.70 * w) + coverage - 1.) / coverage).clamp(0., 1.)
                    * w
                    * terrain_factor
            };
            let value = (fraction * layer.density * 65534.).round() as i32;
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
    fn water_tracks_coast_valleys_and_biome() {
        let water = |b, d, v| recharge(b, d, v, 0.5);
        assert!(water("temperate", 16., 0.) > water("temperate", 800., 0.));
        assert!(water("temperate", 800., 1.) > water("temperate", 800., 0.));
        assert!(water("tropical", 2000., 0.) > 0.65);
        assert!(water("desert", 16., 0.) < 0.1);
        assert!(recharge("desert", 16., 1., 0.9) > 0.9);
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
    fn generated_layers_exclude_sea_and_preserve_rich_cores() {
        let n = 64;
        let terrain = sc_map::terrain::Terrain {
            side: n,
            side_meters: 1024.,
            sea_level: 0.,
            heights: (0..n * n)
                .map(|i| match i % n {
                    0..=15 => 30000,
                    16 => 32768,
                    _ => 33000,
                })
                .collect(),
        };
        for kind in [
            "soil",
            "forest",
            "coal",
            "ore",
            "oil",
            "waterTable",
            "radiation",
            "groundPollution",
        ] {
            let mut l = layer();
            l.kind = kind.into();
            l.density = 0.8;
            if kind == "oil" {
                l.noise.algorithm = "cellular".into();
                l.terrain_mask = "sedimentary_basin".into();
                l.coverage = 0.45;
            }
            let mut maps = BTreeMap::from([(kind, vec![0; n * n])]);
            apply(&[l], &terrain, 32., "tropical", &mut maps).unwrap();
            let grid = &maps[kind];
            assert!(
                grid.chunks(n).all(|row| row[..17].iter().all(|&v| v == 0)),
                "{kind}"
            );
            assert!(grid.iter().all(|&v| v <= 52428));
            assert!(grid.iter().any(|&v| v > 0), "{kind}");
            if matches!(kind, "oil" | "coal" | "ore") {
                assert!(grid.iter().any(|&v| v > 50000), "{kind}");
            }
            if kind == "waterTable" {
                assert!(grid.chunks(n).any(|row| row[17] > 40000));
            }
        }
    }

    #[test]
    fn unmasked_resources_stay_on_land() {
        // The same layer over a drowned map and a fully dry one: different output.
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
        let wet = apply(&[first.clone()], &drowned, 32., "temperate", &mut wet_maps).unwrap();
        let dry_run = apply(&[first.clone()], &dry, 32., "temperate", &mut dry_maps).unwrap();
        assert_eq!(wet_maps["forest"], [0; 4]);
        assert_ne!(wet[0]["resultPng"], dry_run[0]["resultPng"]);
        assert!(!wet[0]["noisePng"].as_str().unwrap().is_empty());
        // Default unrestricted layers omit `terrainMask` in saved JSON.
        assert!(
            serde_json::to_value(&first)
                .unwrap()
                .get("terrainMask")
                .is_none()
        );
        // Blending still follows the layer order.
        let mut blended = dry_maps;
        let before = blended["forest"].clone();
        let mut second = layer();
        second.id = "forest-2".into();
        second.blend = "add".into();
        apply(&[second.clone()], &dry, 32., "temperate", &mut blended).unwrap();
        assert!(blended["forest"][2] > before[2]);
        second.enabled = false;
        let before = blended.clone();
        assert!(
            apply(&[second.clone()], &dry, 32., "temperate", &mut blended)
                .unwrap()
                .is_empty()
        );
        assert_eq!(before, blended);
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
        apply(
            &[ore_layer, water_layer],
            &terrain,
            32.0,
            "temperate",
            &mut maps,
        )
        .unwrap();
        // Underwater gets neither terrestrial ridge ore nor alluvial groundwater.
        assert_eq!(maps["ore"][16 * side + 2], 0);
        assert_eq!(maps["waterTable"][16 * side + 2], 0);
        // Sharp ridge rejects ore while lowland plain gets groundwater.
        assert_eq!(maps["ore"][16 * side + 16], 0);
        assert!(maps["ore"].iter().any(|&v| v > 60000));
        assert!(maps["waterTable"][16 * side + 26] > maps["waterTable"][16 * side + 16] + 10000);
    }
}

pub(super) fn native_terrain_preview(terrain: &sc_map::terrain::Terrain) -> Result<Value, String> {
    let low = *terrain.heights.iter().min().ok_or("Empty terrain")?;
    let high = *terrain.heights.iter().max().unwrap();
    let samples: Vec<f64> = terrain
        .heights
        .iter()
        .map(|&v| f64::from(v) / 65535.)
        .collect();
    Ok(json!({"png":grayscale(&samples,terrain.side)?,
        "minHeight":sc_map::native_height::world(low),
        "maxHeight":sc_map::native_height::world(high)}))
}

#[cfg(test)]
mod native_preview_tests {
    #[test]
    fn native_preview_shows_adjusted_sample_colours_without_restretching_contrast() {
        let terrain = sc_map::terrain::Terrain {
            side: 2,
            side_meters: 8192.,
            sea_level: -900.,
            heights: vec![0, 32768, 0, 32768],
        };
        let preview = super::native_terrain_preview(&terrain).unwrap();
        use base64::Engine;
        let png = base64::engine::general_purpose::STANDARD
            .decode(preview["png"].as_str().unwrap())
            .unwrap();
        let image = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(image.pixels().map(|p| p.0[0]).max(), Some(128));
        assert!(preview["maxHeight"].as_f64().unwrap().abs() < 0.02);
    }
}

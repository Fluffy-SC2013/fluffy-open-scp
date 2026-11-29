//! Generator layers run on the final terrain, before local resource strokes.
use sc_map::procedural::{NoiseSettings, field};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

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
pub(super) fn apply(
    layers: &[ResourceLayer],
    terrain: &sc_map::terrain::Terrain,
    maps: &mut BTreeMap<&str, Vec<i32>>,
) -> Result<Vec<Value>, String> {
    validate(layers)?;
    let sea = (terrain.sea_level + 1024.) * 32.;
    let mut previews = vec![];
    for layer in layers.iter().filter(|l| l.enabled) {
        let noise = field(&layer.noise, layer.seed, layer.frequency, terrain.side)?;
        let values = maps
            .get_mut(layer.kind.as_str())
            .ok_or("mapEditor.invalidGenerator")?;
        let mut generated = vec![0.; noise.len()];
        let mut land = 0usize;
        let mut occupied = 0usize;
        for i in 0..noise.len() {
            if f64::from(terrain.heights[i]) <= sea {
                values[i] = 0;
                continue;
            }
            land += 1;
            let amount = if layer.coverage <= 0. {
                0.
            } else {
                ((noise[i] - (1. - layer.coverage)) / layer.coverage).clamp(0., 1.) * layer.density
            };
            let value = (amount * 65534.).round() as i32;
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
        previews.push(json!({"id":layer.id,"noisePng":grayscale(&noise,terrain.side)?,"resultPng":grayscale(&generated,terrain.side)?,"landCoverage":if land==0 {0.} else {100.*occupied as f64/land as f64}}));
    }
    Ok(previews)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        }
    }
    #[test]
    fn land_mask_blending_disabled_and_wind_exclusion() {
        let terrain = sc_map::terrain::Terrain {
            side: 2,
            side_meters: 2048.,
            sea_level: 0.,
            heights: vec![32767, 32768, 32769, 32800],
        };
        let mut maps = BTreeMap::from([("forest", vec![65534; 4])]);
        let mut first = layer();
        first.density = 0.5;
        let result = apply(&[first.clone()], &terrain, &mut maps).unwrap();
        assert_eq!(&maps["forest"][..2], &[0, 0]);
        assert!(maps["forest"][2] > 0 && maps["forest"][2] <= 32767);
        assert!(!result[0]["noisePng"].as_str().unwrap().is_empty());
        let before = maps["forest"].clone();
        let mut second = layer();
        second.id = "forest-2".into();
        second.blend = "add".into();
        apply(&[second.clone()], &terrain, &mut maps).unwrap();
        assert!(maps["forest"][2] > before[2]);
        second.enabled = false;
        let before = maps.clone();
        assert!(
            apply(&[second.clone()], &terrain, &mut maps)
                .unwrap()
                .is_empty()
        );
        assert_eq!(before, maps);
        second.kind = "windSpeed".into();
        assert!(validate(&[second]).is_err());
        assert!(validate(&[first.clone(), first]).is_err());
    }
}

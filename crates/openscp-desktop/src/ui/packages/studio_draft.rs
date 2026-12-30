//! Mirrors roadDraftAppearance.ts. Keep the ribbon's real texture UVs and
//! the authored component transforms while slicing it to each strip width.
use super::*;
use sc_properties::map_assets::{RoadAssets, RoadRibbon as Ribbon, RoadSweep as Sweep};
pub(super) fn compose(
    assets: &mut RoadAssets,
    id: u32,
    recipe: &str,
    parts: &[Value],
) -> Result<()> {
    let recipes: Value = serde_json::from_str(include_str!(
        "../../../../../src/pages/studio/components/road/roadRecipes.json"
    ))?;
    let number = |key: &str| recipes[recipe][key].as_f64().unwrap_or(0.) as f32;
    let width = number("width");
    ensure!(width > 0., "road_schema_invalid");
    let source = assets.ribbons.remove(&id).unwrap_or_default();
    let nearest = |x: f32| {
        source
            .iter()
            .filter(|r| r.offset[2] >= 0. && r.rotation[1] == 0. && r.rotation[2] == 0.)
            .min_by(|a, b| (a.offset[0] - x).abs().total_cmp(&(b.offset[0] - x).abs()))
    };
    let median = if matches!(recipe, "mediumAvenue" | "highAvenue") {
        nearest(0.)
    } else {
        None
    }
    .or_else(|| assets.ribbons.get(&1).and_then(|r| r.first()));
    let mut ribbons = vec![];
    let mut sweeps = vec![];
    let strip_width = |v: &Value| v["width"].as_f64().unwrap_or(0.) as f32;
    let half = parts.iter().map(strip_width).sum::<f32>() / 2.;
    let mut left = -half;
    for part in parts {
        let w = strip_width(part);
        ensure!(w > 0. && w.is_finite(), "road_schema_invalid");
        let x = left + w / 2.;
        left += w;
        let side = if x < 0. { -1. } else { 1. };
        let kind = part["kind"].as_str().unwrap_or_default();
        if kind == "rail" {
            let bank = assets.ribbons.get(&2).context("road_track_missing")?;
            let base = bank.first().context("road_track_missing")?;
            let factor = w / (base.world_size[0] * base.scale[0]).abs();
            ensure!(factor.is_finite(), "road_track_missing");
            for r in bank {
                let mut ribbon = Ribbon { ..*r };
                ribbon.offset[0] = x + r.offset[0] * factor;
                ribbon.scale[0] *= factor;
                ribbons.push(ribbon);
            }
            for r in assets.sweeps.get(&2).into_iter().flatten() {
                let mut sweep = Sweep { ..*r };
                sweep.offset[0] = x + r.offset[0] * factor;
                sweep.scale[0] *= factor;
                sweeps.push(sweep);
            }
            continue;
        }
        let (source, side) = match kind {
            "walk" => (nearest(side * number("walkOffset")), side),
            "forward" | "backward" => {
                let travel = if kind == "forward" { 1. } else { -1. };
                (
                    nearest(travel * (number("offset") + number("lanes") * width / 2.)),
                    travel,
                )
            }
            _ => (median, side),
        };
        if let Some(src) = source {
            let span = (src.world_size[0] * src.scale[0]).abs();
            let fraction = match kind {
                "walk" => (number("walkWidth") / span).min(1.),
                "forward" | "backward" => 1. / (span / width).round().max(1.),
                _ => 1.,
            };
            let (mut u, mut v) = (src.uv_start[0], src.uv_end[0]);
            if src.scale[0] < 0. {
                std::mem::swap(&mut u, &mut v);
            }
            let mut out = Ribbon { ..*src };
            out.uv_start[0] = if side < 0. {
                u
            } else {
                u + (v - u) * (1. - fraction)
            };
            out.uv_end[0] = if side < 0. { u + (v - u) * fraction } else { v };
            out.world_size[0] = w;
            out.scale[0] = 1.;
            out.offset[0] = x;
            ribbons.push(out);
        } else {
            assets
                .unsupported_components
                .push(part["id"].as_str().unwrap_or_default().into());
        }
        if kind == "trees" {
            for r in assets.sweeps.get(&3).into_iter().flatten() {
                sweeps.push(Sweep {
                    offset: [x, r.offset[1], 0.],
                    ..*r
                })
            }
        }
    }
    for lamp in assets.sweeps.get(&4).into_iter().flatten() {
        let left = lamp.offset[0] < 0.;
        let Some(walk) =
            (if left { parts.first() } else { parts.last() }).filter(|s| s["kind"] == "walk")
        else {
            continue;
        };
        let mut out = Sweep { ..*lamp };
        out.offset[0] = (if left { -1. } else { 1. }) * (half - (strip_width(walk) / 2.).min(0.5));
        sweeps.push(out)
    }
    assets.sweeps.clear();
    assets.ribbons.clear();
    assets.instances.clear();
    assets.ribbons.insert(id, ribbons);
    assets.sweeps.insert(id, sweeps);
    Ok(())
}

/// RoadPreview.vue memoizes the native loader separately from authored strips.
/// Cache one native appearance per viewport. Every non-draft parameter is part
/// of the key, so e.g. a switch to the future style fetches its own donors.
pub(super) struct Native {
    key: Source,
    id: u32,
    assets: RoadAssets,
}
pub(super) fn appearance(
    cached: &mut Option<Native>,
    project: &str,
    params: &Value,
    load: impl FnOnce() -> Result<(u32, RoadAssets)>,
) -> Result<(u32, RoadAssets)> {
    if !params["draft"].is_array() || params["recipe"] == "dirt" {
        *cached = None;
        return load();
    }
    let mut params = params.clone();
    params["draft"] = Value::Bool(true);
    let key = Source::Road(project.to_owned(), params);
    if cached.as_ref().is_none_or(|c| c.key != key) {
        let (id, assets) = load()?;
        *cached = Some(Native { key, id, assets });
    }
    let donor = cached.as_ref().unwrap();
    let a = &donor.assets;
    // compose() discards donor model instances; it reconstructs the sweeps
    // and ribbon placements from the section. Do not copy deleted instances.
    let assets = RoadAssets {
        ribbons: a
            .ribbons
            .iter()
            .map(|(id, values)| (*id, values.iter().map(|r| Ribbon { ..*r }).collect()))
            .collect(),
        sweeps: a
            .sweeps
            .iter()
            .map(|(id, values)| (*id, values.iter().map(|r| Sweep { ..*r }).collect()))
            .collect(),
        models: a.models.clone(),
        textures: a.textures.clone(),
        prop_materials: a.prop_materials.clone(),
        unsupported_components: a.unsupported_components.clone(),
        instances: vec![],
    };
    Ok((donor.id, assets))
}

#[cfg(test)]
mod tests {
    use super::{RoadAssets, appearance};
    use serde_json::json;
    #[test]
    fn studio_native_preview_reuses_donors_until_style_or_source_changes() {
        let mut cache = None;
        let mut source = json!({"gamePackage":"Game.package","recipe":"lowStreet","future":false,"draft":[{"width":3.}]});
        let mut count = 0;
        let mut load = || {
            count += 1;
            Ok((count, RoadAssets::default()))
        };
        assert_eq!(
            appearance(&mut cache, "road", &source, &mut load)
                .unwrap()
                .0,
            1
        );
        source["draft"][0]["width"] = json!(4.25);
        assert_eq!(
            appearance(&mut cache, "road", &source, &mut load)
                .unwrap()
                .0,
            1
        );
        source["future"] = json!(true);
        assert_eq!(
            appearance(&mut cache, "road", &source, &mut load)
                .unwrap()
                .0,
            2
        );
        assert_eq!(
            appearance(&mut cache, "other", &source, &mut load)
                .unwrap()
                .0,
            3
        );
    }
}

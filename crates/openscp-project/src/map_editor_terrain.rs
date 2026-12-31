//! Draft terrain → the verified region assembler's inputs.
//!
//! The editor authors heights; the stock tiles, template, bootstrap and UI
//! registries stay untouched. This module only turns the draft's terrain source
//! and brushes into the 1024² city height field plus its derived ground and
//! water-depth fields and the highway curve the template expects.
use super::map_editor::{Draft, Stroke};
use sc_properties::region_authoring::{CoastalRegion, CoastalRegionSpec, HEIGHT_SIDE, generate_coastal_region};
use sc_properties::region_state::StateCurve;
use sc_map::terrain::Terrain;

/// The stock regional highway PathEntry the template writes.
const HIGHWAY_ENTRY: u32 = 0x017a_17a4;
const HIGHWAY_PATH_ENTRY: u32 = 0x017a_430a;
/// Air Portal "Region by Air": the unit that makes planes reach the city.
const AIR_PORTAL: u32 = 0xc069_767c;

/// The map's height grid: one uniform 8 m sample per cell across the whole map,
/// whatever its side.
pub(crate) fn dims(draft: &Draft) -> Result<(usize, usize), String> {
    let side = (draft.side_meters / 8.).round() as usize;
    Ok((side, side))
}

/// Resource and eco cells cover the city box at 16 m.
pub(crate) fn eco_side(draft: &Draft) -> Result<usize, String> {
    let city = draft.cities.first().ok_or("mapEditor.invalidCity")?;
    Ok((city.extent().0 / 16.).round() as usize)
}

/// Compile the draft's terrain into an assembler input. `root` resolves the
/// grayscale asset; it is unused for the other modes.
pub(crate) fn height_field(
    root: &std::path::Path,
    draft: &Draft,
) -> Result<Vec<u16>, String> {
    let (width, height) = dims(draft)?;
    let field = if draft.generation.native_heights && draft.generation.mode != "coastal" {
        native_base(root, draft)?
    } else { match draft.generation.mode.as_str() {
        "coastal" => {
            let generated = generate_coastal_region(CoastalRegionSpec {
                seed: draft.generation.seed,
            });
            // The coast material is a square; a rectangular box samples it.
            Terrain {
                side: HEIGHT_SIDE,
                side_meters: draft.side_meters,
                sea_level: draft.sea_level,
                heights: generated.heights,
            }
        }
        "grayscale" => {
            let bytes = std::fs::read(crate::mod_flow::safe_path(root, &draft.generation.asset)?)
                .map_err(|e| e.to_string())?;
            let center = draft.generation.base;
            Terrain::import_image(
                &bytes,
                draft.side_meters,
                center,
                center - draft.generation.amplitude,
                center + draft.generation.amplitude,
            )?
        }
        "noise" if draft.generation.noise.is_some() => {
            let values = sc_map::procedural::source_field(draft.generation.noise.as_ref().unwrap(), draft.generation.seed, draft.generation.frequency, width, draft.generation.processing.is_none())?;
            Terrain { side: width, side_meters: draft.side_meters, sea_level: draft.sea_level, heights: values.into_iter().map(|n| ((draft.generation.base + (n * 2. - 1.) * draft.generation.amplitude + 1024.) * 32.).round().clamp(0.,65535.) as u16).collect() }
        }
        "noise" => {
            let center = draft.generation.base;
            let mut noise = Terrain::noise(
                width,
                draft.side_meters,
                center,
                draft.generation.seed,
                draft.generation.amplitude,
                draft.generation.frequency,
            )?;
            noise.sea_level = draft.sea_level;
            noise
        }
        other => return Err(format!("Unsupported generation mode {other}")),
    }};
    // One uniform 8 m grid across the whole map, whatever its side.
    let mut heights = resample(&field, width, height);
    let coast = super::map_gray::coast(draft);
    let shoreline = coast.map(|c| c.mask(&heights));
    if let Some(p) = draft.generation.processing {
        sc_map::procedural::erode_heights(&mut heights, width, p.erosion);
        if p.leveling > 0 {
            let before = heights.clone();
            sc_map::plains::smooth_plains(&mut heights,width,raw_per_meter(draft));
            sc_map::plateaus::level_near_flat(&mut heights,width,draft.side_meters,
                draft.sea_level - draft.generation.offset,raw_per_meter(draft));
            blend_strength(&mut heights,&before,p.leveling);
        }
    } else if matches!(draft.generation.mode.as_str(), "noise" | "grayscale")
        && !(draft.generation.native_heights && draft.generation.mode == "grayscale" && draft.generation.flatten_plains) {
        sc_map::plains::smooth_plains(&mut heights,width,raw_per_meter(draft));
        if draft.generation.native_heights && !(draft.generation.mode == "grayscale" && draft.generation.gray_view.is_some()) {
            if let Some(maximum) = draft.generation.max_elevation {
                sc_map::native_height::fit_maximum(&mut heights, maximum)?;
            }
        }
    }
    if let (Some(c), Some(mask)) = (coast, shoreline) {
        c.restore(&mut heights, &mask);
    }
    if draft.generation.coast() > 0 {
        condition_coast(&mut heights,draft,draft.sea_level-draft.generation.offset);
    }
    // Automatic source conditioning precedes manual edits. Raising terrain must
    // never trigger a fresh coastline classification that lowers other cells.
    apply_strokes(&mut heights, draft, width, height)?;
    // Raise the whole landscape before reading the water depth, so a paired
    // sea-level change keeps the same coastline while the slab gets thicker.
    apply_offset(&mut heights, draft);
    if draft.generation.coast() == 0 { apply_relief_scale(&mut heights, draft); }
    if let Some(maximum) = draft.generation.max_elevation {
        sc_map::native_height::clamp_maximum(&mut heights, maximum)?;
    }
    Ok(heights)
}

pub(crate) fn apply_coastal_freeboard(draft: &Draft, heights: &mut [u16]) -> Result<(), String> {
    if draft.generation.mode == "coastal" && draft.strokes.is_empty() && draft.sea_level == -870.0 {
        return Ok(());
    }
    let (width, _) = dims(draft)?;
    let ceiling = if draft.generation.native_heights {
        draft
            .generation
            .max_elevation
            .map(sc_map::native_height::from_world)
            .transpose()?
    } else {
        None
    };
    sc_map::plains::apply_coastal_freeboard(
        heights,
        width,
        draft.side_meters,
        draft.sea_level,
        raw_per_meter(draft),
        ceiling,
    );
    Ok(())
}
pub(crate) fn terrain(root: &std::path::Path, draft: &Draft) -> Result<CoastalRegion, String> {
    terrain_from_field(draft,height_field(root, draft)?)
}

pub(super) fn terrain_from_field(draft:&Draft, heights:Vec<u16>) -> Result<CoastalRegion,String> {
    let (width, _) = dims(draft)?;
    // The eco grid covers the city box at 16 m, cropped out of the map grid.
    let eco = eco_side(draft)?;
    let (bx, by) = box_origin(draft, width)?;
    let ground = ground_box(&heights, width, bx, by, eco);
    let sea = ((draft.sea_level + 1024.) * raw_per_meter(draft)).round() as i32;
    let water = ground.iter().map(|raw| (sea - 48 - raw).max(0)).collect();
    Ok(CoastalRegion {
        ground,
        water_depth: water,
        highway: highway(draft)?,
        heights,
    })
}

/// Smooth monotone-clamped bicubic / footprint resample of a square source field to `width` × `height`.
fn resample(field: &Terrain, width: usize, height: usize) -> Vec<u16> {
    sc_map::plains::resample_heights(&field.heights, field.side, width, height)
}

/// Edge and interior brushes, on the 1024² build grid. The editor preview runs
/// the same stamps at its own resolution, so both show the same shape.
fn apply_strokes(heights: &mut Vec<u16>, draft: &Draft, width: usize, height: usize) -> Result<(), String> {
    let side = width;
    let _ = height;
    let half = draft.side_meters / 2.;
    for stroke in &draft.strokes {
        let Stroke { kind, x, y, radius, strength, .. } = stroke;
        if !["raise", "lower", "level", "flatten"].contains(&kind.as_str()) {
            continue;
        }
        if kind == "flatten" {
            let points = stroke.points.clone().unwrap_or_else(|| vec![[*x, *y]]);
            flatten_region(heights, side, draft.side_meters, *radius, &points, *strength)?;
            if let Some(maximum) = draft.generation.max_elevation {
                sc_map::native_height::clamp_maximum(heights, maximum)?;
            }
            continue;
        }
        let strength = strength.min(512.);
        if kind == "level" {
            let cell = sc_properties::region_state::edit::round_stamp(
                side,
                [-half, -half, half, half],
                [*x, *y],
                *radius,
                0,
            )?;
            let cx = (((x + half) / draft.side_meters * side as f64) as usize).min(side - 1);
            let cy = (((y + half) / draft.side_meters * side as f64) as usize).min(side - 1);
            let target = heights[cy * side + cx];
            let blend = (strength / 512.).clamp(0., 1.);
            for c in cell {
                let px = (c.x as f64 + 0.5) * draft.side_meters / side as f64 - half;
                let py = (c.y as f64 + 0.5) * draft.side_meters / side as f64 - half;
                let t = (1. - (px - x).hypot(py - y) / radius.max(1e-6)).clamp(0., 1.);
                // Keep inner 60% radius completely level and feather outer 40% smoothly to avoid circular step rings.
                let u = (t / 0.4).min(1.);
                let feather = u * u * (3. - 2. * u);
                let v = &mut heights[c.y * side + c.x];
                *v = (f64::from(*v) + (f64::from(target) - f64::from(*v)) * blend * feather)
                    .round()
                    .clamp(0., 65535.) as u16;
            }
        } else {
            let edits = sc_properties::region_state::edit::round_stamp(
                side,
                [-half, -half, half, half],
                [*x, *y],
                *radius,
                0,
            )?;
            let delta = if kind == "lower" { -strength } else { strength };
            for edit in edits {
                let i = edit.y * side + edit.x;
                let px = (edit.x as f64 + 0.5) * draft.side_meters / side as f64 - half;
                let py = (edit.y as f64 + 0.5) * draft.side_meters / side as f64 - half;
                let weight = (1. - (px - x).hypot(py - y) / radius).max(0.);
                heights[i] = (f64::from(heights[i]) + delta * raw_per_meter(draft) * weight)
                    .round()
                    .clamp(0., 65535.) as u16;
            }
        }
        if let Some(maximum)=draft.generation.max_elevation {
            sc_map::native_height::clamp_maximum(heights,maximum)?;
        }
    }
    Ok(())
}

/// First 8 m sample of the city box inside the map grid.
fn box_origin(draft: &Draft, map_side: usize) -> Result<(isize, isize), String> {
    let city = draft.cities.first().ok_or("mapEditor.invalidCity")?;
    let (w, h) = city.extent();
    let half = draft.side_meters / 2.;
    let span = map_side as f64 * 8. / draft.side_meters;
    let bx = ((city.x - w / 2. + half) / 8. * span).round() as isize;
    let by = ((city.y - h / 2. + half) / 8. * span).round() as isize;
    Ok((bx, by))
}

/// Cell-averaged ground raw values over the city box, 2×2 of the map's 8 m grid.
fn ground_box(heights: &[u16], side: usize, bx: isize, by: isize, eco: usize) -> Vec<i32> {
    let at = |x: isize, y: isize| {
        let x = x.clamp(0, side as isize - 1) as usize;
        let y = y.clamp(0, side as isize - 1) as usize;
        i32::from(heights[y * side + x])
    };
    let mut ground = Vec::with_capacity(eco * eco);
    for ey in 0..eco as isize {
        for ex in 0..eco as isize {
            let x = bx + ex * 2;
            let y = by + ey * 2;
            let sum = at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1);
            ground.push(((sum + 2) / 4 - 1).max(0));
        }
    }
    ground
}

/// Cell-averaged ground raw values, matching the generator's own derivation.
fn ground_along(heights: &[u16], width: usize, height: usize) -> Vec<i32> {
    let mut ground = Vec::with_capacity(width / 2 * (height / 2));
    for y in (0..height).step_by(2) {
        for x in (0..width).step_by(2) {
            let k = y * width + x;
            let sum: i32 = [k, k + 1, k + width, k + width + 1]
                .into_iter()
                .map(|i| i32::from(heights[i]))
                .sum();
            ground.push(((sum + 2) / 4 - 1).max(0));
        }
    }
    ground
}

/// Stock water-thickness contract: sea raw − 48 − ground, never negative.
fn water_depth(heights: &[u16], sea_level: f64, width: usize, height: usize) -> Vec<i32> {
    let sea = ((sea_level + 1024.) * 32.).round() as i32;
    ground_along(heights, width, height)
        .into_iter()
        .map(|raw| (sea - 48 - raw).max(0))
        .collect()
}

/// The template writes one highway curve; take the draft's first highway lane.
pub(super) fn highway(draft: &Draft) -> Result<StateCurve, String> {
    let _ = HIGHWAY_ENTRY;
    let route = draft
        .routes
        .iter()
        .find(|route| route.kind == "highway")
        .ok_or("mapEditor.highwayRequired")?;
    let points = &route.vertices;
    let at = |t: f64| -> [f32; 3] {
        if points.is_empty() {
            return [0., 0., -846.];
        }
        if points.len() == 1 {
            return points[0];
        }
        let span = (points.len() - 1) as f64 * t;
        let i = (span.floor() as usize).min(points.len() - 2);
        let f = (span - i as f64) as f32;
        let (a, b) = (points[i], points[i + 1]);
        [
            a[0] + (b[0] - a[0]) * f,
            a[1] + (b[1] - a[1]) * f,
            a[2] + (b[2] - a[2]) * f,
        ]
    };
    let (last, first) = (if route.snap_to_ground == Some(true) || route.smooth == Some(true) { 1. } else { points.len().saturating_sub(1) as f64 }, 0.);
    Ok(StateCurve {
        entry_id: HIGHWAY_PATH_ENTRY,
        path: 0,
        controls: [at(first), at(0.333), at(0.666), at(last)],
    })
}

const HEIGHT_KINDS: [&str; 4] = ["raise", "lower", "level", "flatten"];

/// Commit every terrain stroke into a 16-bit heightmap asset and clear them.
///
/// The saved document keeps resource strokes (wind, coal, ...) and switches to the `baked`
/// generation mode, which reads the asset back losslessly. This is what "save" means for the
/// editor's stroke budget: the terrain is committed, the undo list empties and the brush
/// capacity starts over on every save.
pub(crate) fn bake_height_strokes(root: &std::path::Path, draft: &mut Draft) -> Result<(), String> {
    if !draft
        .strokes
        .iter()
        .any(|stroke| HEIGHT_KINDS.contains(&stroke.kind.as_str()))
    {
        return Ok(());
    }
    // Commit exactly what the editor previews; the build-only coastal freeboard must not
    // silently reshape the terrain during a save.
    let heights = height_field(root, draft)?;
    bake_field(root, draft, &heights)
}

pub(crate) fn bake_field(root: &std::path::Path, draft: &mut Draft, heights: &[u16]) -> Result<(), String> {
    let (width, height) = dims(draft)?;
    if heights.len() != width * height { return Err("map.terrain.invalidGrid".into()); }
    let mut raw = Vec::with_capacity(heights.len() * 2);
    for value in heights {
        raw.extend_from_slice(&value.to_le_bytes());
    }
    let digest = &crate::mod_flow::digest(&raw)[..24];
    let relative = format!("assets/maps/heightmaps/baked-{digest}.png");
    let path = crate::mod_flow::safe_path(root, &relative)?;
    if !path.exists() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut image = image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::new(
            width as u32,
            height as u32,
        );
        // `native_height::import` reads rows south-first, so store them that way.
        for y in 0..height {
            for x in 0..width {
                image.put_pixel(
                    x as u32,
                    (height - 1 - y) as u32,
                    image::Luma([heights[y * width + x]]),
                );
            }
        }
        image::DynamicImage::ImageLuma16(image)
            .save(&path)
            .map_err(|e| e.to_string())?;
    }
    draft.generation.processing = None;
    draft.generation.realistic = false;
    draft.generation.landform = None;
    draft.generation.flatten_plains = false;
    draft.generation.auto_water_depth = false;
    draft.generation.gray_view = None;
    draft.generation.mode = "baked".into();
    draft.generation.asset = relative;
    draft.generation.native_heights = true;
    // Keep `max_elevation` intact: `native_base` skips `fit_maximum` on `"baked"`, while
    // keeping the author's ceiling enforces `clamp_maximum` on subsequent raise strokes.
    // The saved samples already contain the shift and scale; keeping them would apply twice.
    draft.generation.offset = 0.;
    draft.generation.relief_scale = 1.;
    draft
        .strokes
        .retain(|stroke| !HEIGHT_KINDS.contains(&stroke.kind.as_str()));
    Ok(())
}

/// Region flatten: union the drag-path stamps into a soft mask, take the masked median as the
/// common level, and pull every masked cell toward it. The outer half of each stamp fades back to
/// the surrounding terrain, so the result is one plateau that blends into its edges instead of a
/// cliff. `strength` 0..512 is the blend amount (512 = fully flat).
pub(crate) fn flatten_region(
    heights: &mut [u16],
    side: usize,
    side_meters: f64,
    radius: f64,
    points: &[[f64; 2]],
    strength: f64,
) -> Result<(), String> {
    if side == 0 || heights.len() != side * side {
        return Err("mapEditor.invalidDraft".into());
    }
    if !radius.is_finite() || !(8.0..=8192.0).contains(&radius) || !strength.is_finite() {
        return Err("mapEditor.invalidStroke".into());
    }
    let half = side_meters / 2.;
    let cell = side_meters / side as f64;
    let mut weights = vec![0.0f32; heights.len()];
    let mut last: Option<[f64; 2]> = None;
    for point in points {
        if !point.iter().all(|value| value.is_finite()) {
            return Err("mapEditor.invalidStroke".into());
        }
        if let Some(previous) = last {
            if (point[0] - previous[0]).hypot(point[1] - previous[1]) < radius * 0.25 {
                continue;
            }
        }
        last = Some(*point);
        let px = point[0] + half;
        let py = point[1] + half;
        let x0 = (((px - radius) / cell).floor().max(0.0)) as usize;
        let x1 = (((px + radius) / cell).ceil().min((side - 1) as f64)) as usize;
        let y0 = (((py - radius) / cell).floor().max(0.0)) as usize;
        let y1 = (((py + radius) / cell).ceil().min((side - 1) as f64)) as usize;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let cx = (x as f64 + 0.5) * cell;
                let cy = (y as f64 + 0.5) * cell;
                let t = 1.0 - (cx - px).hypot(cy - py) / radius;
                if t <= 0.0 {
                    continue;
                }
                // Full flatten inside 50% of the radius, C2 quintic smootherstep feather to the rim
                // so second derivatives vanish at both the plateau core and outer terrain join.
                let u = ((t / 0.5).min(1.0)) as f32;
                let weight = u * u * u * (10.0 - 15.0 * u + 6.0 * u * u);
                let slot = &mut weights[y * side + x];
                if weight > *slot {
                    *slot = weight;
                }
            }
        }
    }
    let mut histogram = vec![0u64; 65536];
    let mut total = 0u64;
    for (index, value) in heights.iter().enumerate() {
        if weights[index] >= 0.5 {
            histogram[*value as usize] += 1;
            total += 1;
        }
    }
    if total == 0 {
        for (index, value) in heights.iter().enumerate() {
            if weights[index] > 0.0 {
                histogram[*value as usize] += 1;
                total += 1;
            }
        }
    }
    if total == 0 {
        return Ok(());
    }
    let mut cumulative = 0u64;
    let mut target = 0u16;
    for (value, count) in histogram.iter().enumerate() {
        cumulative += count;
        if cumulative * 2 >= total {
            target = value as u16;
            break;
        }
    }
    let blend = (strength / 512.0).clamp(0.0, 1.0);
    if blend <= 0.0 {
        return Ok(());
    }
    let mut work: Vec<f64> = heights.iter().map(|&v| f64::from(v)).collect();
    for (index, slot) in work.iter_mut().enumerate() {
        let weight = weights[index] as f64;
        if weight <= 0.0 {
            continue;
        }
        let delta = f64::from(target) - *slot;
        *slot += delta * blend * weight;
    }
    // Relax high-frequency terrain bumps inside the feathered transition annulus (0 < weight < 1)
    // while keeping both the flattened core (`weight == 1`) and untouched exterior (`weight == 0`) exact.
    let mut next = work.clone();
    for _ in 0..4 {
        for y in 1..side - 1 {
            for x in 1..side - 1 {
                let i = y * side + x;
                let w = f64::from(weights[i]);
                if w <= 1e-4 || w >= 0.9999 {
                    next[i] = work[i];
                    continue;
                }
                let lap = 0.25
                    * (work[i - 1] + work[i + 1] + work[i - side] + work[i + side]);
                let relax = 4.0 * w * (1.0 - w) * blend;
                next[i] = work[i] + 0.5 * relax * (lap - work[i]);
            }
        }
        work.copy_from_slice(&next);
    }
    for (dst, val) in heights.iter_mut().zip(work) {
        *dst = val.round().clamp(0.0, 65535.0) as u16;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_heightmap_pixels_produce_zero_ground() {
        assert_eq!(ground_box(&[0; 4], 2, 0, 0, 1), [0]);
        assert_eq!(ground_along(&[0; 4], 2, 2), [0]);
    }
    use crate::mod_flow::map_editor::defaults;

    fn project() -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = crate::test_scratch::scratch_base().join(format!(
            "openscp-draft-terrain-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn the_coast_material_keeps_its_own_terrain_exactly() {
        let root = project();
        let draft = defaults(523);
        let built = terrain(&root, &draft).unwrap();
        let generated = generate_coastal_region(CoastalRegionSpec { seed: 523 });
        // The material's terrain is untouched, so its package stays identical.
        assert_eq!(built.heights, generated.heights);
        assert_eq!(built.ground, generated.ground);
        assert_eq!(built.water_depth, generated.water_depth);
        assert_eq!(built.highway.entry_id, HIGHWAY_PATH_ENTRY);
        assert!(draft.routes.iter().any(|route| route.kind == "highway"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn generated_terrain_is_a_full_resolution_field_with_derived_water() {
        let root = project();
        let mut draft = defaults(523);
        draft.generation.mode = "noise".into();
        draft.generation.noise = Some(sc_map::procedural::NoiseSettings::default());
        let built = terrain(&root, &draft).unwrap();
        assert_eq!(built.heights.len(), HEIGHT_SIDE * HEIGHT_SIDE);
        assert_eq!(built.ground.len(), sc_properties::region_authoring::ECO_SIDE.pow(2));
        assert_eq!(built.water_depth.len(), sc_properties::region_authoring::ECO_SIDE.pow(2));
        // Without water there is no water thickness anywhere.
        draft.sea_level = -1000.;
        let dry = terrain(&root, &draft).unwrap();
        assert!(dry.water_depth.iter().all(|depth| *depth == 0));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn region_flatten_levels_the_painted_area_and_blends_its_rim() {
        let side = 64usize;
        let side_meters = 512.0;
        let mut heights: Vec<u16> = (0..side * side)
            .map(|i| {
                let x = (i % side) as f64;
                let y = (i / side) as f64;
                32000 + (((x * 0.9).sin() + (y * 1.3).cos()) * 900.0) as u16
            })
            .collect();
        let before = heights.clone();
        flatten_region(
            &mut heights,
            side,
            side_meters,
            96.0,
            &[[0.0, 0.0], [40.0, 0.0], [80.0, 0.0]],
            512.0,
        )
        .unwrap();
        let half = side_meters / 2.0;
        let cell = side_meters / side as f64;
        // Core cells are one common level.
        let mut core = Vec::new();
        for y in 0..side {
            for x in 0..side {
                let cx = (x as f64 + 0.5) * cell - half;
                let cy = (y as f64 + 0.5) * cell - half;
                if (cx - 40.0).hypot(cy) <= 40.0 {
                    core.push(heights[y * side + x]);
                }
            }
        }
        // r = 40 m on an 8 m grid covers pi * 5^2 ~= 78 cell centers.
        assert!(core.len() > 60);
        assert!(
            *core.iter().max().unwrap() - *core.iter().min().unwrap() <= 1,
            "core still uneven"
        );
        // Far outside the stamps nothing moves.
        let far = 5 * side + 2;
        assert_eq!(heights[far], before[far]);
        // Zero strength is a no-op.
        let mut untouched = before.clone();
        flatten_region(&mut untouched, side, side_meters, 96.0, &[[0.0, 0.0]], 0.0).unwrap();
        assert_eq!(untouched, before);
    }

    #[test]
    fn saving_bakes_height_strokes_and_empties_the_budget() {
        use crate::mod_flow::map_editor::defaults;
        let root = std::env::temp_dir().join(format!("openscp-bake-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut draft = defaults(523);
        draft.generation.mode = "coastal".into();
        draft.sea_level = -870.;
        draft.generation.offset = 64.;
        draft.generation.auto_water_depth = false;
        draft.generation.relief_scale = 2.5;
        draft.strokes.push(Stroke {
            kind: "raise".into(),
            x: 0.,
            y: 0.,
            radius: 256.,
            strength: 64.,
            points: None,
        });
        let before = height_field(&root, &draft).unwrap();
        bake_height_strokes(&root, &mut draft).unwrap();
        assert_eq!(draft.generation.mode, "baked");
        assert!(draft.strokes.is_empty());
        assert_eq!(draft.generation.offset, 0., "the bake folds the shift into the PNG");
        assert_eq!(draft.generation.relief_scale, 1., "the bake folds the scale into the PNG");
        assert!(root.join(&draft.generation.asset).is_file());
        assert_eq!(height_field(&root, &draft).unwrap(), before);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn strokes_reshape_the_built_heights() {
        let root = project();
        let mut draft = defaults(523);
        draft.generation.mode = "noise".into();
        draft.generation.noise = Some(sc_map::procedural::NoiseSettings::default());
        let before = terrain(&root, &draft).unwrap();
        draft.strokes.push(Stroke {
            kind: "raise".into(),
            x: 1000.,
            y: 0.,
            radius: 256.,
            strength: 512.,
            points: None,
        });
        let after = terrain(&root, &draft).unwrap();
        assert_eq!(before.heights.len(), after.heights.len());
        assert_ne!(before.heights, after.heights);
        assert!(
            after.heights.iter().zip(&before.heights).all(|(a, b)| a >= b),
            "raise never lowers a cell"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn relief_scale_deepens_water_without_touching_land() {
        use crate::mod_flow::map_editor::defaults;
        let mut draft = defaults(523);
        draft.sea_level = -1000.;
        draft.generation.auto_water_depth = false;
        draft.generation.relief_scale = 2.5;
        let sea = ((draft.sea_level + 1024.) * raw_per_meter(&draft)) as u16;
        let mut heights = vec![sea - 64, sea, sea + 64, 65535];
        apply_relief_scale(&mut heights, &draft);
        assert_eq!(heights, vec![sea - 160, sea, sea + 64, 65535]);
    }
}

/// Build-grid resource maps: generator layers first, then local strokes. The
/// baseline is empty — no generation mode presets a resource.
pub(crate) fn resources(
    draft: &Draft,
    built: &CoastalRegion,
) -> Result<std::collections::BTreeMap<&'static str, Vec<i32>>, String> {
    resources_with_side(draft, &built.heights, eco_side(draft)?)
}

/// Region-wide 16 m/cell resource fields (`side_meters / 16` per axis), used by retail
/// multi-city regions so regional `ED` forest tiles cover the entire landscape and each
/// `2048 m` CityBox crops its exact `128 × 128` window.
pub(crate) fn region_resources(
    draft: &Draft,
    heights: &[u16],
) -> Result<std::collections::BTreeMap<&'static str, Vec<i32>>, String> {
    let eco = (draft.side_meters / 16.).round() as usize;
    resources_with_side(draft, heights, eco)
}

fn resources_with_side(
    draft: &Draft,
    heights_field: &[u16],
    eco: usize,
) -> Result<std::collections::BTreeMap<&'static str, Vec<i32>>, String> {
    const KINDS: [&str; 9] = [
        "forest",
        "waterTable",
        "coal",
        "ore",
        "oil",
        "soil",
        "windSpeed",
        "radiation",
        "groundPollution",
    ];
    let side = (heights_field.len() as f64).sqrt().round() as usize;
    let mut maps: std::collections::BTreeMap<&'static str, Vec<i32>> =
        KINDS.into_iter().map(|key| (key, vec![0; eco * eco])).collect();
    let terrain = Terrain {
        side: eco,
        side_meters: draft.side_meters,
        sea_level: draft.sea_level,
        // Match the game's 2x2 ground average and one-unit bias at the coast.
        heights: if side == eco * 2 {
            ground_box(heights_field, side, 0, 0, eco)
                .into_iter().map(|raw| raw as u16).collect()
        } else {
            sc_map::plains::resample_heights(heights_field, side, eco, eco)
        },
    };
    super::map_editor_generation::apply(&draft.resource_layers, &terrain, raw_per_meter(draft), &draft.biome, &mut maps)?;
    let half = draft.side_meters / 2.;
    for stroke in &draft.strokes {
        if ["raise", "lower", "level", "flatten", "wind"].contains(&stroke.kind.as_str()) {
            continue;
        }
        let edits = sc_properties::region_state::edit::round_stamp(
            eco,
            [-half, -half, half, half],
            [stroke.x, stroke.y],
            stroke.radius,
            stroke.strength as i32,
        )?;
        for (kind, values) in &mut maps {
            if stroke.kind == "erase" || stroke.kind == *kind {
                for cell in &edits {
                    values[cell.y * eco + cell.x] =
                        if stroke.kind == "erase" { 0 } else { cell.value };
                }
            }
        }
    }
    Ok(maps)
}

#[cfg(test)]
mod resource_tests {
    use super::*;
    use crate::mod_flow::map_editor::defaults;

    fn terrain_of(draft: &Draft) -> CoastalRegion {
        let root = std::env::temp_dir().join("openscp-resource-probe");
        std::fs::create_dir_all(&root).unwrap();
        let built = super::terrain(&root, draft).unwrap();
        let _ = std::fs::remove_dir_all(root);
        built
    }

    #[test]
    fn a_new_map_starts_with_no_resources() {
        let draft = defaults(523);
        let maps = resources(&draft, &terrain_of(&draft)).unwrap();
        assert_eq!(maps.len(), 9);
        assert!(maps.values().all(|values| values.iter().all(|value| *value == 0)));
    }

    #[test]
    fn layers_and_strokes_become_the_build_maps() {
        let mut draft = defaults(523);
        draft.resource_layers.push(crate::mod_flow::map_editor_generation::ResourceLayer {
            id: "coal-1".into(),
            kind: "coal".into(),
            enabled: true,
            seed: 54,
            frequency: 6.,
            noise: sc_map::procedural::NoiseSettings::default(),
            coverage: 1.,
            density: 1.,
            blend: "replace".into(),
            terrain_mask: String::new(),
        });
        let maps = resources(&draft, &terrain_of(&draft)).unwrap();
        assert!(maps["coal"].iter().any(|value| *value > 0));
        assert!(maps["forest"].iter().all(|value| *value == 0));
        // A radiation stroke writes only its own map, even below the water line.
        draft.sea_level = -1000.;
        draft.strokes.push(Stroke {
            kind: "radiation".into(),
            x: 0.,
            y: 0.,
            radius: 256.,
            strength: 40000.,
            points: None,
        });
        let maps = resources(&draft, &terrain_of(&draft)).unwrap();
        assert!(maps["radiation"].iter().any(|value| *value == 40000));
        assert!(maps["ore"].iter().all(|value| *value == 0));
    }
}

/// Draft lanes → native PathEntry routes. Only kinds with a verified entry can
/// be encoded; a lane still waiting for its points is skipped, and a map without
/// a drawn highway is rejected here as everywhere else.
pub(crate) fn routes(draft: &Draft) -> Result<Vec<sc_map::transport::Route>, String> {
    let mut out = Vec::new();
    for route in &draft.routes {
        if route.vertices.len() < 2 {
            continue;
        }
        // Roads and highways are the same native road entry (ROAD = 017A430A);
        // a road that reaches the border is what lets cars enter the map.
        let entry_id = match route.kind.as_str() {
            "highway" | "road" => 0x017a_430a,
            "rail" => 0x7b7a_0394,
            "shipping" => 0xf2c4_6aa3,
            "shore" => 0x04f9_0ccd,
            // Air travel is a portal unit (draft.air), not a path.
            _ => return Err("mapEditor.routeKindUnverified".into()),
        };
        out.push(sc_map::transport::Route {
            entry_id,
            vertices: route.vertices.clone(),
        });
    }
    if !out.iter().any(|route| route.entry_id == 0x017a_430a) {
        return Err("mapEditor.highwayRequired".into());
    }
    Ok(out)
}

#[cfg(test)]
mod route_tests {
    use super::*;
    use crate::mod_flow::map_editor::defaults;

    #[test]
    fn the_coast_material_lanes_keep_their_native_entries() {
        let draft = defaults(523);
        let routes = routes(&draft).unwrap();
        assert_eq!(routes.len(), draft.routes.len());
        assert_eq!(routes[0].entry_id, 0x017a_430a);
        assert_eq!(routes[1].entry_id, 0xf2c4_6aa3);
        assert_eq!(routes[3].entry_id, 0x04f9_0ccd);
        assert_eq!(routes[7].entry_id, 0x7b7a_0394);
        assert_eq!(routes[0].vertices, draft.routes[0].vertices);
    }

    #[test]
    fn a_lane_waiting_for_points_is_skipped_and_unverified_kinds_are_reported() {
        let mut draft = defaults(523);
        draft.routes.push(crate::mod_flow::map_editor::Route {
            smooth: None,
            manual_elevation: None, snap_to_ground: None,
            id: "route-99".into(),
            kind: "shipping".into(),
            vertices: vec![],
        });
        // The new lane has no points yet and must not reach the encoder.
        assert_eq!(routes(&draft).unwrap().len(), draft.routes.len() - 1);
        // A road is the same native entry, so it encodes.
        draft.routes.last_mut().unwrap().kind = "road".into();
        draft.routes.last_mut().unwrap().vertices = vec![[0., 0., -846.], [512., 0., -846.]];
        assert_eq!(routes(&draft).unwrap().last().unwrap().entry_id, 0x017a_430a);
        // Air has no path entry at all.
        draft.routes.last_mut().unwrap().kind = "air".into();
        assert_eq!(routes(&draft).unwrap_err(), "mapEditor.routeKindUnverified");
        // A highway that still has no points is not a map either.
        let mut draft = defaults(523);
        for route in &mut draft.routes {
            if route.kind == "highway" {
                route.vertices.clear();
            }
        }
        assert_eq!(routes(&draft).unwrap_err(), "mapEditor.highwayRequired");
    }
}

/// The recipe's city is one 8192 m box at the region centre; its bootstrap
/// controllers sit at fixed offsets. A draft box moves and scales them.
const RECIPE_CITY_METERS: f64 = 8192.;
const RECIPE_STARTERS: [(u32, u32, [f32; 3]); 11] = [
    (0, 0xe9708da6, [0., 0., 0.]),
    (2, 0xead38a03, [0., 0., -846.]),
    (8, 0xfdc12539, [0., 0., -200.]),
    (25, 0x9085e5ac, [1600., -1856., -846.]),
    (11, 0xf9cb4467, [0., -4000., -55.3]),
    (12, 0xc557a5d1, [0., 4000., -55.3]),
    (15, 0x4109a3cd, [2048., 0., 244.7]),
    (16, 0xa70fd2ca, [2048., -4032., -846.]),
    (17, 0xa30b4f58, [2112., -4032., -846.]),
    (18, 0xb9426eca, [-1024., 0., -863.]),
    (19, 0xc069767c, [2048., 3800., -155.3]),
];

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CityPlacement {
    pub starters: Vec<(u32, u32, [f32; 3])>,
    /// Region edge marker (`0x22DD0345`) positions at border road ends.
    pub markers: Vec<[f32; 3]>,
    /// Plot half width and half height handed to the bootstrap writer.
    pub plot_meters: f64,
    pub plot_meters_height: f64,
}

/// Place the bootstrap controllers for the draft's first CityBox. The recipe
/// box reproduces the constants exactly; a moved or resized box carries them.
pub(crate) fn city(draft: &Draft) -> Result<CityPlacement, String> {
    let boxed = draft.cities.first().ok_or("mapEditor.invalidCity")?;
    let (width, height) = boxed.extent();
    let scale = (width / RECIPE_CITY_METERS) as f32;
    let offset = [boxed.x as f32, boxed.y as f32];
    // Air is a portal unit, not a path: the switch decides whether it exists.
    let mut starters: Vec<(u32, u32, [f32; 3])> = RECIPE_STARTERS
        .into_iter()
        .filter(|(_, instance, _)| draft.air || *instance != AIR_PORTAL)
        .collect();
    for (_, _, position) in &mut starters {
        position[0] = position[0] * scale + offset[0];
        position[1] = position[1] * scale + offset[1];
    }
    Ok(CityPlacement {
        starters,
        markers: Vec::new(),
        plot_meters: width / 2.,
        plot_meters_height: height / 2.,
    })
}

/// Place transport controllers on the authored lane. The golden highway
/// controller sits 64 m inside its boundary, while rail and shipping start
/// directly on their paths. Keep the donor controller IDs and connection graph.
pub(crate) fn connected_city(draft: &Draft) -> Result<CityPlacement, String> {
    let mut placed = city(draft)?;
    let city = &draft.cities[0];
    let (width, height) = city.extent();
    let border_distance = |p: [f32; 3]| {
        let x = ((p[0] as f64 - city.x).abs() - width / 2.).abs();
        let y = ((p[1] as f64 - city.y).abs() - height / 2.).abs();
        x.min(y)
    };
    let mut highway_midpoint = None;
    for (kind, portal) in [("highway", 0xa70fd2ca), ("rail", 0xa30b4f58), ("shipping", 0xb9426eca)] {
        let ends = draft.routes.iter()
            .filter(|r| r.kind == kind && r.vertices.len() >= 2)
            .flat_map(|r| [false, true].map(|reverse| {
                let index = if reverse {r.vertices.len()-1} else {0};
                (border_distance(r.vertices[index]), &r.vertices, reverse)
            }));
        let Some((edge_dist, points, reverse)) = ends.min_by(|a,b| a.0.total_cmp(&b.0)) else {
            placed.starters.retain(|(_, id, _)| *id != portal);
            continue;
        };
        let at = |i:usize| points[if reverse {points.len()-1-i} else {i}];
        let mut position = at(0);
        let mut remaining = if kind == "highway" || (kind == "rail" && edge_dist < 16.0) {
            64.0_f32
        } else {
            0.0
        };
        for i in 1..points.len() {
            let next = at(i);
            let distance = (next[0]-position[0]).hypot(next[1]-position[1]);
            if remaining <= distance && distance > 0. {
                position = std::array::from_fn(|k|position[k]+(next[k]-position[k])*remaining/distance);
                break;
            }
            remaining -= distance;
            position = next;
        }
        if kind == "highway" && highway_midpoint.is_none() {
            let mut cum = vec![0.0f32];
            for w in points.windows(2) {
                cum.push(cum.last().unwrap() + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
            }
            let half_len = 0.5 * cum.last().copied().unwrap_or(0.0);
            let j = cum.partition_point(|&d| d < half_len).clamp(1, points.len() - 1);
            let seg = (cum[j] - cum[j - 1]).max(1e-5);
            let t = ((half_len - cum[j - 1]) / seg).clamp(0.0, 1.0);
            highway_midpoint = Some([
                points[j - 1][0] + t * (points[j][0] - points[j - 1][0]),
                points[j - 1][1] + t * (points[j][1] - points[j - 1][1]),
            ]);
        }
        let starter = placed.starters.iter_mut().find(|(_, id, _)| *id == portal)
            .ok_or("Missing transport starter")?;
        starter.2 = position;
    }
    if let Some([mx, my]) = highway_midpoint {
        if let Some(tcc) = placed.starters.iter_mut().find(|(_, id, _)| *id == 0x4109a3cd) {
            tcc.2[0] = mx;
            tcc.2[1] = my;
        }
    }
    // Region link default: stock region roads carry inter-region traffic and inter-box
    // water/power through the edge marker unit `0x22DD0345`; its sink must attach to the
    // road. Author one marker 64 m inside every highway end that meets the box border so a
    // new city is connected on first load; map authors only plan the alignment.
    for route in draft
        .routes
        .iter()
        .filter(|r| r.kind == "highway" && r.vertices.len() >= 2)
    {
        for reverse in [false, true] {
            let index = if reverse { route.vertices.len() - 1 } else { 0 };
            if border_distance(route.vertices[index]) > 64.0 {
                continue;
            }
            let at = |i: usize| {
                route.vertices[if reverse {
                    route.vertices.len() - 1 - i
                } else {
                    i
                }]
            };
            // Place 80 m inside the border: well within the 204.8 m IsPointOnEdgeOfBox band
            // and PathCreate's 100 m dedup radius, while 16 m clear of the Road Portal at 64 m.
            let mut position = at(0);
            let mut remaining = 80.0_f32;
            for i in 1..route.vertices.len() {
                let next = at(i);
                let distance = (next[0] - position[0]).hypot(next[1] - position[1]);
                if remaining <= distance && distance > 0. {
                    position =
                        std::array::from_fn(|k| position[k] + (next[k] - position[k]) * remaining / distance);
                    break;
                }
                remaining -= distance;
                position = next;
            }
            if placed
                .markers
                .iter()
                .all(|p| (p[0] - position[0]).hypot(p[1] - position[1]) > 8.0)
            {
                placed.markers.push(position);
            }
        }
    }
    Ok(placed)
}

#[cfg(test)]
mod city_tests {
    use super::*;
    use crate::mod_flow::map_editor::defaults;

    #[test]
    fn the_coast_material_places_its_controllers_exactly_as_before() {
        let draft = defaults(523);
        let placed = city(&draft).unwrap();
        assert_eq!(placed.starters, RECIPE_STARTERS);
        assert_eq!(placed.plot_meters, 4096.);
    }

    #[test]
    fn border_highway_ends_carry_region_markers() {
        let mut draft = defaults(523);
        draft.air = false;
        let placed = connected_city(&draft).unwrap();
        assert_eq!(placed.markers.len(), 2, "{:?}", placed.markers);
        for marker in &placed.markers {
            assert!(marker[1].abs() > 3891.2, "marker outside the edge band: {marker:?}");
            assert!(marker[1].abs() < 4096.0, "marker on the boundary: {marker:?}");
        }
        // A route that stops inside the box authors no region link.
        for route in &mut draft.routes {
            if route.kind == "highway" {
                route.vertices = route
                    .vertices
                    .iter()
                    .map(|v| [v[0], v[1].clamp(-3000., 3000.), v[2]])
                    .collect();
            }
        }
        assert!(connected_city(&draft).unwrap().markers.is_empty());
    }

    #[test]
    fn border_markers_stay_clear_of_road_portal_and_baked_plains_receive_freeboard() {
        let mut draft = defaults(523);
        draft.air = false;
        let placed = connected_city(&draft).unwrap();
        let road_portal = placed
            .starters
            .iter()
            .find(|(_, id, _)| *id == 0xa70f_d2ca)
            .unwrap()
            .2;
        for marker in &placed.markers {
            let sep = (marker[0] - road_portal[0]).hypot(marker[1] - road_portal[1]);
            assert!(sep >= 12.0, "marker overlapped Road Portal: sep={sep} m");
        }

        // Baked low coastal plain (+0.8 m above -200 m sea) must still receive build-time freeboard.
        draft.generation.flatten_plains = false;
    draft.generation.mode = "baked".into();
        draft.generation.native_heights = true;
        draft.sea_level = -200.0;
        let rpm = raw_per_meter(&draft);
        let side = 1024usize;
        let mut heights = vec![0u16; side * side];
        for y in 0..side {
            for x in 0..side {
                let z = if x < 256 { -215.0 } else { -199.2 };
                heights[y * side + x] = ((z + 1024.0) * rpm).round() as u16;
            }
        }
        apply_coastal_freeboard(&draft, &mut heights).unwrap();
        let inland_z = f64::from(heights[512 * side + 512]) / rpm - 1024.0;
        assert!(inland_z >= -200.0 + 4.4, "baked coastal plain missed freeboard: z={inland_z}");
    }

    #[test]
    fn a_moved_and_resized_box_carries_the_controllers() {
        let mut draft = defaults(523);
        draft.cities[0].x = 1024.;
        draft.cities[0].y = -1024.;
        draft.cities[0].size = 4096.;
        let placed = city(&draft).unwrap();
        // Scale 0.5, then translate.
        let (_, _, first) = placed.starters[0];
        assert_eq!((first[0], first[1]), (1024., -1024.));
        let (_, _, highway) = placed.starters[6];
        assert_eq!((highway[0], highway[1]), (2048., -1024.));
        assert_eq!(placed.plot_meters, 2048.);
        // A map without a CityBox is not a map.
        draft.cities.clear();
        assert_eq!(city(&draft).unwrap_err(), "mapEditor.invalidCity");
    }
}


pub(super) fn raw_per_meter(draft: &Draft) -> f64 {
    if draft.generation.native_heights && draft.generation.mode != "coastal" {sc_map::native_height::RAW_PER_METER} else {32.}
}
/// Shift the finished field uniformly. The sea surface stays at its own height.
pub(crate) fn apply_offset(heights: &mut [u16], draft: &Draft) {
    let delta = (draft.generation.offset * raw_per_meter(draft)).round();
    if delta == 0. { return; }
    for h in heights {
        *h = (f64::from(*h) + delta).clamp(0., 65535.) as u16;
    }
}
/// Deepen or shallow the water body by scaling only samples below the sea surface.
/// Land keeps its exact heights and the coastline keeps its plan shape.
pub(crate) fn apply_relief_scale(heights: &mut [u16], draft: &Draft) {
    if draft.generation.coast() > 0 {
        condition_coast(heights,draft,draft.sea_level);
        return;
    }

    let scale = draft.generation.relief_scale;
    if !scale.is_finite() || (scale - 1.).abs() < 1e-9 { return; }
    let sea = (draft.sea_level + 1024.) * raw_per_meter(draft);
    for h in heights {
        if f64::from(*h) < sea {
            *h = (sea + (f64::from(*h) - sea) * scale).clamp(0., 65535.) as u16;
        }
    }
}
fn blend_strength(after:&mut [u16], before:&[u16], strength:u8) {
    let weight = u32::from(strength);
    for (h,&old) in after.iter_mut().zip(before) {
        *h=((u32::from(*h)*weight+u32::from(old)*(100-weight)+50)/100) as u16;
    }
}
/// All automatic changes share one source stage, before author strokes and bake.
fn condition_coast(heights:&mut[u16],draft:&Draft,sea:f64) {
    if *draft==super::map_editor::defaults(draft.generation.seed) {return;}
    let side=(heights.len() as f64).sqrt() as usize;
    let rpm=raw_per_meter(draft);
    if draft.generation.native_heights && (draft.generation.mode == "grayscale"
        || (draft.generation.mode == "baked" && draft.generation.processing.is_some())) {
        sc_map::gray_coast::condition(heights,side,draft.side_meters,sea,rpm,draft.generation.coast());
        return;
    }
    let before=heights.to_vec();
    sc_map::ocean_depth::condition(heights,side,draft.side_meters,sea,rpm);
    let ceiling=draft.generation.max_elevation.and_then(|z|sc_map::native_height::from_world(z-(draft.sea_level-sea)).ok());
    sc_map::coastal_land::condition(heights,side,draft.side_meters,sea,rpm,ceiling);
    sc_map::coastal_balance::preserve_land_lods(&before,heights,side,draft.side_meters,sea,rpm);
    blend_strength(heights,&before,draft.generation.coast());
}
/// Native normalized sample heights; source algorithm parameters remain independent.
pub(super) fn native_base(root: &std::path::Path, draft: &Draft) -> Result<Terrain,String> {
    let (width,height)=dims(draft)?;
    let source=if matches!(draft.generation.mode.as_str(), "grayscale" | "baked") {
        let bytes=std::fs::read(crate::mod_flow::safe_path(root,&draft.generation.asset)?).map_err(|e|e.to_string())?;
        sc_map::native_height::import(&bytes,draft.side_meters,draft.sea_level)?
    } else if draft.generation.mode == "noise" {
        let side=width.min(2048);
        let heights=if let Some(settings) = draft.generation.landform {
            settings.generate(draft.generation.seed,side,draft.generation.base,draft.generation.amplitude)
        } else if draft.generation.realistic {
            sc_map::procedural::landscape(draft.generation.seed,side,draft.generation.base,draft.generation.amplitude)
        } else if let Some(settings)=&draft.generation.noise {
            sc_map::procedural::source_field(settings,draft.generation.seed,draft.generation.frequency,side,draft.generation.processing.is_none())?
                .into_iter().map(sc_map::native_height::encode).collect()
        } else {
            Terrain::noise(side,draft.side_meters,0.,draft.generation.seed,512.,draft.generation.frequency)?
                .heights.into_iter().map(|v| sc_map::native_height::encode((f64::from(v)-16384.)/32768.)).collect()
        };
        Terrain {side,side_meters:draft.side_meters,sea_level:draft.sea_level,heights}
    } else {return Err("mapEditor.terrainRequired".into());};
    let mut source = source;
    let view = draft.generation.gray_view.filter(|_| draft.generation.mode == "grayscale");
    let full_peak = view.filter(|v| v.coast.is_none() && draft.generation.max_elevation.is_some())
        .and_then(|_| source.heights.iter().copied().max());
    if let Some(view) = view {
        view.crop(&mut source);
    }
    // Resample and fit maximum elevation in full f64 precision before u16 quantization
    // so large 8K / 16K / 32K maps do not suffer double-quantization stair-stepping.
    let mut heights = if draft.generation.mode != "baked" {
        let mut field_f64 = sc_map::plains::resample_heights_f64(&source.heights, source.side, width, height);
        if let Some(c) = super::map_gray::coast(draft) {
            for v in &mut field_f64 { *v = c.map(*v); }
        } else if let Some(maximum) = draft.generation.max_elevation {
            let target = sc_map::native_height::from_world(maximum)?;
            let peak = full_peak.map(f64::from).unwrap_or_else(|| field_f64.iter().copied().fold(0.0f64, f64::max));
            if peak > 0.0 {
                let scale = f64::from(target) / peak;
                for v in &mut field_f64 {
                    *v = (*v * scale).clamp(0.0, 65535.0);
                }
            }
        }
        field_f64
            .into_iter()
            .map(|v| v.round().clamp(0.0, 65535.0) as u16)
            .collect()
    } else {
        resample(&source, width, height)
    };
    if draft.generation.processing.is_none() && matches!(draft.generation.mode.as_str(), "grayscale" | "baked") && draft.generation.flatten_plains {
        if draft.generation.mode == "grayscale" {
            sc_map::plains::smooth_plains(&mut heights, width, raw_per_meter(draft));
        }
        // Calibrate first: a later height fit would amplify road-scale variation again.
        sc_map::plateaus::level_near_flat(&mut heights, width, draft.side_meters,
            draft.sea_level - draft.generation.offset, raw_per_meter(draft));
    }
    Ok(Terrain {side:width,side_meters:draft.side_meters,sea_level:draft.sea_level,heights})
}

#[cfg(test)]
mod imported_plateau_tests {
    #[test]
    fn plateau_native_preview_and_compiled_field_match_and_setting_roundtrips() {
        let root=std::env::temp_dir().join("plateau-shared-field");
        std::fs::create_dir_all(&root).unwrap();
        let mut image=image::ImageBuffer::<image::Luma<u16>,Vec<u16>>::new(64,64);
        for (x,y,pixel) in image.enumerate_pixels_mut() {
            *pixel=image::Luma([sc_map::native_height::from_world(-800.+(x as f64/4.).sin()*0.8+(y as f64/5.).sin()*0.3).unwrap()]);
        }
        image.save(root.join("input.png")).unwrap();
        let mut draft=crate::mod_flow::map_editor::defaults(53);
        draft.side_meters=2048.;draft.cities[0].size=2048.;draft.routes.clear();
        draft.generation.mode="grayscale".into();draft.generation.native_heights=true;
        draft.generation.asset="input.png".into();draft.generation.flatten_plains=true;
        let base=super::native_base(&root,&draft).unwrap();
        let compiled=super::height_field(&root,&draft).unwrap();
        assert_eq!(base.heights,compiled,"preview and build must share the same platform samples");
        assert!(compiled[128*256+80..128*256+160].iter().all(|&v|v==compiled[128*256+80]));
        let document=serde_json::to_value(&draft).unwrap();
        assert_eq!(document["generation"]["flattenPlains"],true);
        let decoded:crate::mod_flow::map_editor::Draft=serde_json::from_value(document).unwrap();
        assert!(decoded.generation.flatten_plains);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod automatic_ocean_tests {
    use super::*;
    #[test]
    fn automatic_ocean_is_default_persists_and_preserves_dry_land() {
        let mut draft=super::super::map_editor::defaults(523);
        assert!(draft.generation.auto_water_depth);
        draft.sea_level=-200.;draft.side_meters=2048.;draft.generation.native_heights=true;
        let n=256;let rpm=raw_per_meter(&draft);
        let raw=|z:f64|((z+1024.)*rpm).round() as u16;
        let mut heights:Vec<_>=(0..n*n).map(|i|raw(if i%n<128 {-190.}else{-210.})).collect();
        let before=heights.clone();
        apply_relief_scale(&mut heights,&draft);
        for y in 0..n {for x in 0..128 {assert!(heights[y*n+x]>=before[y*n+x]);}}
        assert!(f64::from(heights[128*n+240])/rpm-1024.< -250.);
        let once=heights.clone();apply_relief_scale(&mut heights,&draft);assert_eq!(heights,once);
        draft.generation.auto_water_depth=false;
        let json=serde_json::to_value(&draft).unwrap();assert_eq!(json["generation"]["autoWaterDepth"],false);
        assert!(!serde_json::from_value::<Draft>(json).unwrap().generation.auto_water_depth);
    }
}

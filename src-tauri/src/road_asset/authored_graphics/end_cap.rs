use super::{END_CAP, OFFSET, SCALE, START_CAP, SWEEP_OFFSET, TAGS, composition, mesh, set_last};
use crate::road_asset::{authored::Layout, draft::StripKind};
use dbpf::{OverlayEntry, ResourceId};
use sc_properties::{PropertyFile, Value};

const ERROR: &str = "road_draft_end_cap_missing";
const STEPS: usize = 24;

type Edges = [f32; 2];

fn arc(edges: Edges, step: usize) -> [f32; 3] {
    if step == 0 {
        return [edges[0], 0.0, 0.0];
    }
    if step == STEPS {
        return [edges[1], 0.0, 0.0];
    }
    let middle = (edges[0] + edges[1]) * 0.5;
    let radius = (edges[1] - edges[0]) * 0.5;
    if step == STEPS / 2 {
        return [middle, radius, 0.0];
    }
    let (sin, cos) = (step as f32 / STEPS as f32 * std::f32::consts::PI).sin_cos();
    [middle - radius * cos, radius * sin, 0.0]
}

fn repeats(outer: Edges, inner: Edges, period: f32) -> f32 {
    (((outer[1] - outer[0]) + (inner[1] - inner[0])) * std::f32::consts::FRAC_PI_4 / period)
        .round()
        .max(1.0)
}

fn sidewalk_ring(outer: Edges, inner: Edges, surface: &mesh::Surface) -> mesh::SurfaceMesh {
    let mut geometry = mesh::SurfaceMesh::new();
    let count = repeats(outer, inner, surface.period);
    // Native cap D112341B pairs both tile edges at the same angle.
    geometry.strip((0..=STEPS).map(|step| {
        let along = step as f32 / STEPS as f32 * count;
        (
            [arc(outer, step), arc(inner, step)],
            surface.uv.map(|uv| [uv[0], along]),
        )
    }));
    geometry
}

// Each longitudinal strip must meet its own cap surface at the mouth.
struct CapPart<'a> {
    surface: &'a mesh::Surface,
    geometry: mesh::SurfaceMesh,
}

fn band_limits(band: &crate::road_asset::authored::Band) -> Edges {
    [
        band.position - band.width * 0.5,
        band.position + band.width * 0.5,
    ]
}

// Concentric arcs join corresponding distances across both halves. Cutting
// both halves at the union of their strip boundaries also welds the apex
// when the two verges have different widths or numbers of strips.
fn append_zone<'a>(
    parts: &mut Vec<CapPart<'a>>,
    outer: Edges,
    inner: Edges,
    plan: &Layout,
    surfaces: &'a [mesh::Surface],
) -> Result<(), String> {
    if outer == inner {
        return Ok(());
    }
    let widths = [inner[0] - outer[0], outer[1] - inner[1]];
    let edges_at = |t: f32| {
        if t == 1.0 {
            inner
        } else {
            [outer[0] + t * widths[0], outer[1] - t * widths[1]]
        }
    };
    let mut cuts = vec![0.0, 1.0];
    for band in &plan.bands {
        for x in band_limits(band) {
            for side in 0..2 {
                if widths[side] == 0.0 {
                    continue;
                }
                let t = (x - outer[side]) / (inner[side] - outer[side]);
                if t > 0.0 && t < 1.0 {
                    cuts.push(t);
                }
            }
        }
    }
    cuts.sort_by(f32::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() <= f32::EPSILON);
    // Keep the exact closing boundary even after removing a rounding sliver.
    *cuts.last_mut().ok_or(ERROR)? = 1.0;
    for pair in cuts.windows(2) {
        let from = edges_at(pair[0]);
        let to = edges_at(pair[1]);
        for side in 0..2 {
            // A zero-width tip takes the opposite side's material.
            let sample_side = if widths[side] == 0.0 { 1 - side } else { side };
            let x = (from[sample_side] + to[sample_side]) * 0.5;
            let (i, band) = plan
                .bands
                .iter()
                .enumerate()
                .find(|(_, band)| {
                    let [l, r] = band_limits(band);
                    x >= l && x <= r
                })
                .ok_or(ERROR)?;
            let surface = &surfaces[i];
            let u_at = |x: f32| {
                let t = ((x - band_limits(band)[0]) / band.width).clamp(0.0, 1.0);
                surface.uv[0][0] + t * (surface.uv[1][0] - surface.uv[0][0])
            };
            let us = [u_at(from[sample_side]), u_at(to[sample_side])];
            let count = repeats(from, to, surface.period);
            let group = if let Some(part) = parts
                .iter()
                .position(|p| p.surface.shares_material(surface))
            {
                part
            } else {
                parts.push(CapPart {
                    surface,
                    geometry: mesh::SurfaceMesh::new(),
                });
                parts.len() - 1
            };
            let begin = side * STEPS / 2;
            parts[group]
                .geometry
                .strip((begin..=begin + STEPS / 2).map(|step| {
                    let distance = if side == 0 { step } else { STEPS - step };
                    let v = surface.uv[0][1]
                        + distance as f32 / STEPS as f32
                            * count
                            * (surface.uv[1][1] - surface.uv[0][1]);
                    ([arc(from, step), arc(to, step)], us.map(|u| [u, v]))
                }));
        }
    }
    Ok(())
}

pub(super) fn append(
    target: &mut PropertyFile,
    donor: &PropertyFile,
    plan: &Layout,
    surfaces: &[mesh::Surface],
    appearance: u32,
    required: bool,
    reserve: &mut impl FnMut(ResourceId) -> Result<(), &'static str>,
) -> Result<Vec<OverlayEntry>, String> {
    let mut rows = [None; 2];
    let offsets = composition::column(donor, SWEEP_OFFSET)?;
    for (index, tag) in composition::column(donor, TAGS)?.iter().enumerate() {
        let Value::Key(tag) = tag else {
            return Err(ERROR.into());
        };
        let side = match tag.instance {
            START_CAP => 0,
            END_CAP => 1,
            _ => continue,
        };
        let Some(Value::Float(offset)) = offsets.get(index) else {
            return Err(ERROR.into());
        };
        if rows[side].is_none_or(|(_, best): (usize, f32)| best.abs() < offset.abs()) {
            rows[side] = Some((index, *offset));
        }
    }
    if !required && rows == [None, None] {
        return Ok(Vec::new());
    }
    let [Some(start), Some(end)] = rows else {
        return Err(ERROR.into());
    };
    let lane = |kind| matches!(kind, StripKind::Forward | StripKind::Backward);
    let first = plan
        .bands
        .iter()
        .position(|band| lane(band.kind))
        .ok_or(ERROR)?;
    let last = plan
        .bands
        .iter()
        .rposition(|band| lane(band.kind))
        .ok_or(ERROR)?;
    let [left, .., right] = plan.bands.as_slice() else {
        return Err(ERROR.into());
    };
    let outside = [
        left.position - left.width / 2.0,
        right.position + right.width / 2.0,
    ];
    let mut verge = [
        left.position + left.width / 2.0,
        right.position - right.width / 2.0,
    ];
    let paved = [
        plan.bands[first].position - plan.bands[first].width / 2.0,
        plan.bands[last].position + plan.bands[last].width / 2.0,
    ];
    let depth = (outside[1] - outside[0]) / 2.0;
    // A sidewalk can border a lane directly. Deriving adjacent edges from
    // different strip centers may introduce a rounding difference.
    if (verge[0] - paved[0]).abs() < 1e-5 {
        verge[0] = paved[0];
    }
    if (verge[1] - paved[1]).abs() < 1e-5 {
        verge[1] = paved[1];
    }
    if !(depth > 0.0
        && outside[0] < verge[0]
        && verge[0] <= paved[0]
        && paved[0] < paved[1]
        && paved[1] <= verge[1]
        && verge[1] < outside[1])
    {
        return Err(ERROR.into());
    }
    // Keep the native tiled sidewalk ring and its verified seam-to-seam UVs.
    let walk = CapPart {
        surface: &surfaces[0],
        geometry: sidewalk_ring(outside, verge, &surfaces[0]),
    };
    let mut parts = Vec::new();
    append_zone(&mut parts, verge, paved, plan, surfaces)?;
    let middle = (paved[0] + paved[1]) * 0.5;
    append_zone(&mut parts, paved, [middle; 2], plan, surfaces)?;
    let mut entries = Vec::new();
    for (index, part) in std::iter::once(walk).chain(parts).enumerate() {
        let id = mesh::id(appearance, "end-cap", index);
        entries.extend(part.geometry.encode(
            id,
            part.surface,
            mesh::SweepBounds::EndCapDepth(depth),
            reserve,
        )?);
        for (row, sweep) in [start, end] {
            let Some(Value::Vector3([_, sy, sz])) = composition::column(donor, SCALE)?.get(row)
            else {
                return Err(ERROR.into());
            };
            let Some(Value::Vector3([_, y, z])) = composition::column(donor, OFFSET)?.get(row)
            else {
                return Err(ERROR.into());
            };
            if *sy == 0.0 || *y == 0.0 || sweep == 0.0 {
                return Err(ERROR.into());
            }
            mesh::append(target, donor, row, id)?;
            set_last(
                target,
                OFFSET,
                Value::Vector3([0.0, y.signum() * depth, *z]),
            )?;
            set_last(target, SCALE, Value::Vector3([1.0, sy.signum(), *sz]))?;
            set_last(target, SWEEP_OFFSET, Value::Float(sweep.signum() * depth))?;
            set_last(target, 0x0955_882D, Value::Bool(false))?;
            set_last(target, 0x0955_882E, Value::Bool(false))?;
        }
    }
    Ok(entries)
}

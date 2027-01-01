//! Light clusters for Studio and the package viewer. A model and its Lot
//! share the same metre coordinates. Build a small XY index once rather
//! than scanning every light for every covered MSAA sample during orbit.
use super::*;
use glam::Mat3;

type Row = [f32; 4];
type Lamp = [Row; 4];
const SIDE: usize = 16;
// Model render bundles reference this storage directly. Keep the buffer alive
// for the whole session, including transitions from zero to many lamps. Bound
// the index to four memberships per maximum scene unit, plus bin padding.
const LIMIT: usize = crate::document::MAX_SCENE_UNITS;
const LIVE_ROWS: usize = 1 + 2 * SIDE * SIDE + 5 * LIMIT;

fn grid_side(count: usize) -> usize {
    let mut side = SIDE;
    while count * side * side > 4 * LIMIT {
        side /= 2;
    }
    side
}

// overlays.ts buildRealLightUnit, lineLightPass.ts setLineLight.
fn lamp(unit: &crate::document::Unit, row: &serde_json::Value) -> Option<Lamp> {
    let value = |key: &str| {
        row[key]
            .as_f64()
            .map(|v| v as f32)
            .filter(|v| v.is_finite())
    };
    let axis = Mat3::from_cols_array(&unit.basis).y_axis;
    let outer = value("outerRadius");
    let length = value("length").or(outer).unwrap_or(4.).max(0.5);
    let inner = value("innerRadius");
    let radius = outer.unwrap_or(4.).max(1.);
    let mut direction = axis.normalize_or_zero();
    let mut color = Vec3::from_array(std::array::from_fn(|i: usize| {
        row["color"][i].as_f64().unwrap_or(1.) as f32
    }));
    color *= value("diffuse").unwrap_or(1.).max(0.);
    if color.max_element() <= 0. || !color.is_finite() || !unit.position.is_finite() {
        return None;
    }
    let (kind, reach, range, edge, core) = match row["lightType"].as_str() {
        Some("Line") => {
            let radius = outer.unwrap_or(0.5 * length).max(0.1);
            let span = axis.length() * length;
            if span <= 1e-6 {
                return None;
            }
            let inner = inner.unwrap_or(0.).clamp(0., radius);
            (2., radius, span, radius * radius, inner * inner)
        }
        Some("Spot") => {
            let angle = radius.atan2(length).min(1.45);
            let inner = inner.map_or(0.5 * angle, |r| {
                r.clamp(0., radius).atan2(length).min(angle)
            });
            (1., length, length, angle.cos(), inner.cos())
        }
        _ => {
            direction = Vec3::ZERO;
            (0., radius, radius, 0., 0.)
        }
    };
    if !direction.is_finite() || !range.is_finite() {
        return None;
    }
    Some([
        unit.position.extend(reach * reach).to_array(),
        direction.extend(range).to_array(),
        color.extend(kind).to_array(),
        [edge, core, 0., 0.],
    ])
}

fn packed(doc: &Document) -> Vec<Row> {
    let Content::Scene { units, json, .. } = &doc.content else {
        return vec![[0.; 4]];
    };
    let lights: Vec<_> = units
        .iter()
        .filter(|u| u.family == "lights")
        .filter_map(|u| lamp(u, &json["units"][u.index]))
        .collect();
    if lights.is_empty() {
        return vec![[0.; 4]];
    }
    let side = grid_side(lights.len());
    let scale = side as f32 / doc.extent.max(0.001);
    let bin = |x: f32| ((x * scale + 0.5 * side as f32) as usize).min(side - 1);
    let mut bins = vec![Vec::new(); side * side];
    // All positions are clamped into the edge bins, not clipped against
    // the footprint. Props and lighting may extend past the Lot border.
    let mut rows = vec![[0.; 4]; 1 + side * side];
    rows[0] = [side as f32, scale, 0., 0.];
    for light in lights {
        let p = Vec3::from_slice(&light[0]);
        let end = if light[2][3] == 2. {
            p + Vec3::from_slice(&light[1]) * light[1][3]
        } else {
            p
        };
        let r = Vec3::splat(light[0][3].sqrt());
        let lo = p.min(end) - r;
        let hi = p.max(end) + r;
        for y in bin(lo.y)..=bin(hi.y) {
            for x in bin(lo.x)..=bin(hi.x) {
                bins[y * side + x].push(rows.len() as f32);
            }
        }
        rows.extend(light);
    }
    for (cell, lights) in bins.iter().enumerate() {
        rows[cell + 1] = [rows.len() as f32, lights.len() as f32, 0., 0.];
        for group in lights.chunks(4) {
            let mut ids = [0.; 4];
            ids[..group.len()].copy_from_slice(group);
            rows.push(ids);
        }
    }
    rows
}

pub(super) fn upload(gpu: &Gpu, doc: &Document, live: bool) -> Result<w::Buffer> {
    let d = &gpu.device;
    if live {
        let size = (LIVE_ROWS * std::mem::size_of::<Row>()) as u64;
        ensure!(
            size <= d.limits().max_storage_buffer_binding_size as u64,
            "input.size"
        );
        let buffer = d.create_buffer(&w::BufferDescriptor {
            label: Some("Studio light clusters"),
            size,
            usage: w::BufferUsages::STORAGE | w::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        refresh(gpu, doc, &buffer)?;
        return Ok(buffer);
    }
    let rows = if matches!(&doc.content, Content::Scene{json,..} if json["packagePreview"]==true) {
        packed(doc)
    } else {
        vec![[0.; 4]]
    };
    let contents = bytemuck::cast_slice(&rows);
    ensure!(
        contents.len() <= d.limits().max_storage_buffer_binding_size as usize,
        "input.size"
    );
    Ok(d.create_buffer_init(&w::util::BufferInitDescriptor {
        label: Some("Asset light clusters"),
        contents,
        usage: w::BufferUsages::STORAGE,
    }))
}

pub(super) fn refresh(gpu: &Gpu, doc: &Document, buffer: &w::Buffer) -> Result<u64> {
    let rows = packed(doc);
    let bytes = bytemuck::cast_slice(&rows);
    ensure!(bytes.len() as u64 <= buffer.size(), "input.size");
    // An empty scene writes a zero header so stale clusters are unreachable.
    gpu.queue.write_buffer(buffer, 0, bytes);
    Ok(bytes.len() as u64)
}

#[cfg(test)]
mod tests {
    #[test]
    fn studio_light_index_fits_live_storage() {
        use super::*;
        for n in 1..=LIMIT {
            let cells = grid_side(n).pow(2);
            let worst = 1 + cells + 4 * n + cells * n.div_ceil(4);
            assert!(worst <= LIVE_ROWS);
        }
    }
}

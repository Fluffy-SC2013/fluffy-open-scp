//! Read-only region package access. Coordinates and full extents are in metres.
pub use dbpf::{Package, ResourceId};
use sc_properties::{Kind, Value};
pub use sc_properties::{
    PropertyFile,
    region_3d::{
        RegionTemplate, assembled_ed, assembled_height, parse_region_templates, plot_table,
    },
    region_map::RegionSummary,
    region_state::{StateCurve, StateUnit, read_state},
};

pub const HEIGHT_SIDE: usize = 4096;
pub const ED_SIDE: usize = 2048;

fn descriptor(package: &Package, group: u32) -> Option<PropertyFile> {
    let entry = package.entry(ResourceId {
        type_id: 0x00b1_b104,
        group,
        instance: 0x51e7_a18d,
    })?;
    PropertyFile::parse(&package.read(entry).ok()?).ok()
}

fn visible(props: &PropertyFile) -> Option<u32> {
    match props.get(0x5e3d_16df)?.kind {
        Kind::Scalar(Value::Int32(v)) if (2048..=32768).contains(&v) && v % 2048 == 0 => {
            Some(v as u32)
        }
        _ => None,
    }
}

/// Report the declared width. Missing or invalid descriptors have no inferred size.
pub fn region_visible_size(package: &Package, group: u32) -> Option<u32> {
    visible(&descriptor(package, group)?)
}

/// World elevation from the native float property, without height quantization.
pub fn sea_level(package: &Package, group: u32) -> Option<f32> {
    match descriptor(package, group)?.get(0x0e16_be1a)?.kind {
        Kind::Scalar(Value::Float(z)) if z.is_finite() => Some(z),
        _ => None,
    }
}

#[derive(Debug)]
pub struct HeightField {
    pub samples: Vec<u16>,
    pub side: usize,
    pub visible_meters: Option<u32>,
    pub sea_level: Option<f32>,
}

/// Full 32768 m field, 8 m per sample. The visible window is centered.
pub fn height_field(package: &Package, group: u32) -> Option<HeightField> {
    Some(HeightField {
        samples: assembled_height(package, group)?,
        side: HEIGHT_SIDE,
        visible_meters: region_visible_size(package, group),
        sea_level: sea_level(package, group),
    })
}

#[derive(Debug)]
pub struct EdLayers {
    pub groundwater: Vec<u8>,
    pub forest: Vec<u8>,
    pub soil: Vec<u8>,
}

/// Three 2048-square row-major channels, 16 m per cell.
pub fn ed_layers(package: &Package, group: u32) -> Option<EdLayers> {
    let (groundwater, forest, soil) = assembled_ed(package, group)?;
    Some(EdLayers {
        groundwater,
        forest,
        soil,
    })
}

#[derive(Debug, PartialEq)]
pub struct CityPlot {
    pub uid: String,
    pub group: u32,
    pub x: f32,
    pub y: f32,
    /// Full width and height. Retail CityList rows use the standard 2048 m box.
    pub extent: [f32; 2],
}

/// Extract a custom city script's PlayArea width and height when present.
pub fn play_area_extent(script: &PropertyFile) -> Option<[f32; 2]> {
    let value = match &script.get(0x07e0_ac05)?.kind {
        Kind::Scalar(v) => v,
        Kind::Array(v) if v.len() == 1 => &v[0],
        _ => return None,
    };
    let Value::BoundingBox { min, max } = value else {
        return None;
    };
    let size = [max[0] - min[0], max[1] - min[1]];
    size.iter()
        .all(|x| x.is_finite() && *x > 0.)
        .then_some(size)
}

/// Read a specific CityList table. Use the numeric region name (decimal string),
/// not its hashed terrain group. Supply the matching simulation script for
/// custom city sizes. A supplied script must have a valid PlayArea.
pub fn city_plots(
    package: &Package,
    region_name: &str,
    script: Option<&PropertyFile>,
) -> Option<Vec<CityPlot>> {
    let group = sc_properties::region_3d::fnv1_lower(&format!("00000000_citylist_{region_name}"))
        | 0x8000_0000;
    let entry = package.entry(ResourceId {
        type_id: 0x00b1_b104,
        group,
        instance: 0x2b9c_480c,
    })?;
    let table = PropertyFile::parse(&package.read(entry).ok()?).ok()?;
    let extent = match script {
        Some(p) => play_area_extent(p)?,
        None => [sc_properties::play_area::CITY_HALF_EXTENT * 2.; 2],
    };
    plots(&table, extent)
}

fn plots(table: &PropertyFile, extent: [f32; 2]) -> Option<Vec<CityPlot>> {
    let uids = table.get(0x0543_bc96)?.array()?;
    let groups = table.get(0x16b7_b1ef)?.array()?;
    let xy = table.get(0xf01d_e4b1)?.array()?;
    if uids.len() != groups.len() || groups.len() != xy.len() {
        return None;
    }
    uids.iter()
        .zip(groups)
        .zip(xy)
        .map(|((u, g), p)| {
            let (Value::String8(uid), Value::UInt32(group), Value::Vector2([x, y])) = (u, g, p)
            else {
                return None;
            };
            (x.is_finite() && y.is_finite()).then(|| CityPlot {
                uid: uid.clone(),
                group: *group,
                x: *x,
                y: *y,
                extent,
            })
        })
        .collect()
}

fn transform_static_vector(unit: &StateUnit, v: [f32; 3]) -> [f32; 3] {
    let r = &unit.rotation;
    std::array::from_fn(|i| unit.scale * (r[i] * v[0] + r[3 + i] * v[1] + r[6 + i] * v[2]))
}

#[cfg(test)]
#[test]
fn static_unit_axes_rotate_and_scale_local_xyz() {
    let unit = StateUnit {
        id: 1,
        graphics_group: 0,
        graphics_state: 0,
        position: [100.0, 200.0, 300.0],
        scale: 2.0,
        rotation: [0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
    };
    assert_eq!(
        transform_static_vector(&unit, [2.0, 3.0, 4.0]),
        [-6.0, 4.0, 8.0]
    );
}

/// Rebuild the authored path segments carried by a static Unit property.
///
/// Region EGBs store only the resulting world splines.  The retail bootstrap
/// starts from the Unit's `0x0CAA680D` points, `0x0CB00ED8` tangents,
/// `0x0CAA6841` point pairs and `0x0CC8FE7A` path-entry keys, then applies the
/// Unit transform to points and its linear part to tangents.
pub fn curves_from_static_unit(
    prop: &sc_properties::PropertyFile,
    unit: &StateUnit,
) -> Vec<StateCurve> {
    let vecs = |hash: u32| -> Vec<[f32; 3]> {
        prop.get(hash)
            .and_then(|p| p.array())
            .into_iter()
            .flatten()
            .filter_map(|v| match v {
                sc_properties::Value::Vector3(x) => Some(*x),
                _ => None,
            })
            .collect()
    };
    let ints: Vec<usize> = prop
        .get(0x0CAA_6841)
        .and_then(|p| p.array())
        .into_iter()
        .flatten()
        .filter_map(|v| match v {
            sc_properties::Value::Int32(x) if *x >= 0 => Some(*x as usize),
            _ => None,
        })
        .collect();
    let entries: Vec<u32> = prop
        .get(0x0CC8_FE7A)
        .and_then(|p| p.array())
        .into_iter()
        .flatten()
        .filter_map(|v| match v {
            sc_properties::Value::Key(k) => Some(k.instance),
            _ => None,
        })
        .collect();
    let points = vecs(0x0CAA_680D);
    let tangents = vecs(0x0CB0_0ED8);
    let tangent = |v| transform_static_vector(unit, v);
    let transform = |v| -> [f32; 3] {
        let delta = tangent(v);
        std::array::from_fn(|i| unit.position[i] + delta[i])
    };
    let mut out = Vec::new();
    for i in 0..entries.len() {
        let (Some(&a), Some(&b)) = (ints.get(i * 2), ints.get(i * 2 + 1)) else {
            break;
        };
        let (Some(&pa), Some(&pb), Some(&ta), Some(&tb)) = (
            points.get(a),
            points.get(b),
            tangents.get(a),
            tangents.get(b),
        ) else {
            continue;
        };
        let p0 = transform(pa);
        let p3 = transform(pb);
        let t0 = tangent(ta);
        let t1 = tangent(tb);
        out.push(StateCurve {
            entry_id: entries[i],
            path: i,
            controls: [
                p0,
                [p0[0] + t0[0], p0[1] + t0[1], p0[2] + t0[2]],
                [p3[0] - t1[0], p3[1] - t1[1], p3[2] - t1[2]],
                p3,
            ],
        });
    }
    out
}

/// List terrain groups. Prefer actual CityList rows over counting descriptor
/// references, which include an extra reference in retail terrain packages.
pub fn list_regions(package: &Package) -> Vec<RegionSummary> {
    let mut regions = sc_properties::region_map::list_regions(package);
    for region in &mut regions {
        if let Some(rows) = city_plots(package, &region.numeric_id, None) {
            region.plot_count = rows.len();
        }
    }
    regions
}

#[test]
fn declared_size_is_not_a_fallback() {
    for size in [2048i32, 4096, 8192, 16384, 32768, 0, 8193, -2048] {
        let mut bytes = vec![0, 0, 0, 1, 0x5e, 0x3d, 0x16, 0xdf, 0, 9, 0, 0];
        bytes.extend(size.to_be_bytes());
        let props = PropertyFile::parse(&bytes).unwrap();
        assert_eq!(
            visible(&props),
            matches!(size, 2048 | 4096 | 8192 | 16384 | 32768).then_some(size as u32)
        );
    }
}

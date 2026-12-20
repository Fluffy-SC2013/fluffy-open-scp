//! generic_lot: keep the mask independent of the metric tile atlas.
//! Each tile is a separate array layer so mip filtering never crosses cells.
use super::{lot_albedo::*, saved_units::value, *};
use crate::properties::{LotEditorDocument, Value};
use std::sync::Arc;
pub(super) struct Material {
    pub atlas: Option<Arc<SurfacePixels>>,
    pub data: [[f32; 4]; 10],
}
impl Material {
    pub fn new(doc: &LotEditorDocument, size: [f32; 2], atlas: Option<Arc<SurfacePixels>>) -> Self {
        let mut data = [[0.; 4]; 10];
        let period = match value(&doc.properties, 0xccb7fd0) {
            Some(Value::Vector2(v)) if v.iter().all(|x| x.is_finite() && *x > 0.) => *v,
            _ => [8.; 2],
        };
        let colors = lot_colors(doc).0;
        let (border, width, normal) = lot_borders(doc);
        let linear = |b: u8| {
            let x = b as f32 / 255.;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        for i in 0..4 {
            let [r, g, b, a] = colors[i];
            data[i] = [linear(r), linear(g), linear(b), a as f32];
            let [r, g, b] = border[i];
            data[4 + i] = [linear(r), linear(g), linear(b), normal[i] as f32];
        }
        data[8] = width;
        data[9] = [
            size[0] / period[0],
            size[1] / period[1],
            lot_base_tile(doc).0 as f32,
            0.,
        ];
        Self { atlas, data }
    }
}
pub(super) fn upload(
    device: &Device,
    queue: &Queue,
    atlas: Option<&SurfacePixels>,
    normal: bool,
) -> TextureView {
    let fallback = SurfacePixels {
        width: 4,
        height: 4,
        rgba: if normal {
            [128, 128, 255, 255].repeat(16)
        } else {
            [92, 113, 100, 255].repeat(16)
        },
    };
    let source = atlas
        .filter(|a| a.width >= 4 && a.height >= 4)
        .unwrap_or(&fallback);
    let mut pixels = vec![];
    let mut levels = 1;
    for i in 0..16 {
        let (w, h, cell) = extract_atlas_cell(source, i).unwrap();
        let (n, chain) = super::daylight::linear_mips(&cell, w, h);
        levels = n;
        pixels.extend(chain);
    }
    let tex = device.create_texture_with_data(
        queue,
        &TextureDescriptor {
            label: Some("lot tile array"),
            size: Extent3d {
                width: source.width / 4,
                height: source.height / 4,
                depth_or_array_layers: 16,
            },
            mip_level_count: levels,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: if normal {
                TextureFormat::Rgba8Unorm
            } else {
                TextureFormat::Rgba8UnormSrgb
            },
            usage: TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        util::TextureDataOrder::LayerMajor,
        &pixels,
    );
    tex.create_view(&Default::default())
}

#[test]
fn material_period_is_in_metres() {
    use crate::properties::{Kind, PropType, Property, PropertyFile};
    for (period, expected) in [([8., 4.], [24., 24.]), ([0., 0.], [24., 12.])] {
        let mut f = PropertyFile::default();
        f.values.push(Property {
            hash: 0xccb7fd0,
            prop_type: PropType::Vector2,
            kind: Kind::Scalar(Value::Vector2(period)),
            encoding: Default::default(),
        });
        let d = LotEditorDocument::from_property_file(f);
        let material = Material::new(&d, [192., 96.], None);
        assert_eq!(material.data[9][..2], expected);
    }
}
#[test]
fn mip_chain_never_borrows_an_adjacent_tile() {
    let a = SurfacePixels {
        width: 8,
        height: 8,
        rgba: (0..64).flat_map(|i| [i / 16 * 4 + i % 8 / 2; 4]).collect(),
    };
    for i in 0..16 {
        let (w, h, tile) = extract_atlas_cell(&a, i).unwrap();
        let (n, data) = super::daylight::linear_mips(&tile, w, h);
        assert_eq!(n, 2);
        assert_eq!(data, [i as u8; 20]);
    }
}

//! roadAppearanceScene.ts, roadPreviewGround.ts: reuse map sweep geometry.
use super::*;
use base64::Engine;
use sc_properties::{
    map_assets::RoadAssets,
    region_bootstrap::StaticLayers,
    region_state::{StateCurve, StateSource},
};
use service::map_panel::Region3DDto;
#[allow(dead_code)]
#[path = "../studio_tools/region/assets.rs"]
mod geometry;

fn ground(assets: &RoadAssets, id: u32) -> f32 {
    use glam::{EulerRot, Mat3};
    let Some(sweeps) = assets.sweeps.get(&id) else {
        return 0.;
    };
    if !sweeps
        .iter()
        .any(|s| s.stack_to_ground && !s.relative_to_ground)
    {
        return 0.;
    }
    let (mut road, mut foot, mut top) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY);
    for s in sweeps {
        let Some(m) = assets.models.get(&s.model) else {
            continue;
        };
        let [x, y, z] = s.rotation.map(f32::to_radians);
        let mat = Mat3::from_euler(EulerRot::ZYX, z, y, x)
            * Mat3::from_diagonal(if s.instance {
                Vec3::splat(s.scale[0])
            } else {
                s.scale.into()
            });
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for xyz in m.positions.chunks_exact(3) {
            let z = (mat * Vec3::from_slice(xyz)).z + s.offset[2];
            lo = lo.min(z);
            hi = hi.max(z)
        }
        if s.relative_to_ground {
            foot = foot.max(hi)
        } else if s.stack_to_ground {
            top = top.min(hi)
        } else {
            road = road.min(lo)
        }
    }
    let anchor = if road.is_finite() { road } else { top };
    if anchor.is_finite() && foot.is_finite() {
        (anchor - foot).min(0.)
    } else {
        0.
    }
}
pub(in crate::ui::shell::packages) fn document(assets: RoadAssets, id: u32) -> anyhow::Result<document::Document> {
    let source = StateSource {
        site: "0".into(),
        origin: [0.; 2],
        bounds: None,
        maps: vec![],
        curves: vec![StateCurve {
            entry_id: id,
            path: 0,
            controls: [
                [-64., -20., 0.],
                [-21., -20., 0.],
                [21., 20., 0.],
                [64., 20., 0.],
            ],
        }],
    };
    let dto = Region3DDto {
        static_layers: Some(StaticLayers {
            sources: vec![source],
            regional_units: vec![],
            template: String::new(),
            cities: vec![],
        }),
        height_bias: ground(&assets, id),
        road_assets: Some(assets),
        origin_world: (-256., -256.),
        size: 512,
        meters_per_pixel: 1.,
        height_div: 1.,
        height_png_base64: String::new(),
        ground_png_base64: String::new(),
        terrain_textures: Default::default(),
        water_foam_png_base64: None,
        water_params: None,
        forest_models: vec![],
        static_status: String::new(),
        static_error: None,
        water_z: 0.,
        desert: false,
        biome: "",
        display_name: None,
        display_name_en: None,
        plots: vec![],
        brushes: vec![],
    };
    let flat = image::RgbaImage::new(512, 512);
    let terrain = geometry::Surface {
        dto: &dto,
        heights: &flat,
        eco: &flat,
    };
    let mut vertices = vec![];
    let mut parts = vec![];
    let mut radius = 0f32;
    let mut budget = 0usize;
    for (png, batch) in terrain.roads() {
        anyhow::ensure!(
            vertices.len() + batch.indices.len() <= 6_000_000,
            "mesh.size"
        );
        let start = vertices.len() as u32;
        let mut uv = vec![];
        for i in batch.indices {
            let [x, y, z, a, b, c, u, v] = batch.vertices[i as usize];
            let pos = Vec3::new(x, y, z) / 192.;
            radius = radius.max(pos.length());
            vertices.push(document::Vertex {
                pos: pos.into(),
                normal: [a, b, c],
                color: [0.6; 3],
            });
            uv.push([u, v]);
        }
        let material = batch
            .model_id
            .and_then(|id| dto.road_assets.as_ref()?.prop_materials.get(&id));
        let texture = if let Some(maps) = material {
            budget += maps.diffuse.len() + maps.auxiliary_bytes();
            anyhow::ensure!(budget <= 512 * 1024 * 1024, "texture.size");
            Some(document::Diffuse {
                vehicle: Some(maps.clone()),
                image: maps.diffuse.clone(),
                uv,
            })
        } else if png.is_empty() {
            None
        } else {
            let bytes = base64::engine::general_purpose::STANDARD.decode(png)?;
            let image = image::load_from_memory(&bytes)?.into_rgba8();
            budget += image.len();
            anyhow::ensure!(budget <= 512 * 1024 * 1024, "texture.size");
            Some(document::Diffuse {
                vehicle: None,
                image: Arc::new(image),
                uv,
            })
        };
        parts.push(document::Part {
            range: start..vertices.len() as u32,
            texture,
            facade: None,
        });
    }
    anyhow::ensure!(!vertices.is_empty(), "road_appearance_empty");
    Ok(document::Document {
        name: format!("0x{id:08X}"),
        size: [1, 1],
        content: Content::Mesh(document::Model {
            vertices,
            parts,
            radius,
            colored: 0,
        }),
        extent: 192.,
        scale: 1.,
        sea: 0.,
        limit: 0,
        lot: None,
        lot_atlas: None,
        raster_id: None,
    })
}
impl Studio {
    pub(super) fn preview_road(&mut self, cx: &mut Context<Self>) {
        let Some((id, t)) = self.shell.browser.selected() else {
            return;
        };
        let gpu = self.gpu.clone();
        let label = self.language.t("道路外观", "Road appearance");
        self.load_preview(
            false,
            None,
            cx,
            move |a| {
                let instance = t.instance;
                let assets = a.block_on(service::road_appearance_preview::read_road_appearance(
                    &a.state, id, t,
                ))?;
                let depth = -ground(&assets, instance);
                let count = assets
                    .unsupported_components
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len();
                let doc = document(assets, instance).map_err(support::invalid)?;
                let mut panel =
                    model::Panel::from_doc(gpu, doc, label.into()).map_err(support::invalid)?;
                panel.road_status = Some((depth, count));
                Ok(panel)
            },
            |s, m, _| s.shell.browser.deck.model = Some(m),
        )
    }
}

#[cfg(test)]
#[path = "road_pixels.rs"]
mod pixels;

//! map-editor-routes.ts::editorRoadData feeds the same regional model pass
//! as the saved map. A live revision owns its complete set of junctions.
use super::super::{assets::RoadSurface, authored::Sources};
use super::{Geometry, Gpu, Scene, Vec2, decode, w};
use crate::edit::Editor;
use openscp_project::MapTransport;
use sc_properties::{
    map_assets::{RoadAssets, RoadInstance},
    region_state::{StateCurve, StateSource},
};
use std::{collections::HashMap, sync::Arc, thread::JoinHandle};

#[derive(Default)]
struct Materials {
    art: Option<Arc<RoadAssets>>,
    views: HashMap<(bool, u32), w::TextureView>,
}

pub(super) struct RoadStream {
    sources: Sources,
    revision: Option<u64>,
    materials: Materials,
    pub(super) mask: Arc<[u8]>,
    job: Option<JoinHandle<(Materials, Vec<Geometry>, Arc<[u8]>)>>,
}
impl RoadStream {
    pub(super) fn new(sources: Sources) -> Self {
        Self {
            sources,
            mask: Arc::default(),
            revision: None,
            materials: Materials::default(),
            job: None,
        }
    }
    pub(super) fn pending(&self) -> bool {
        self.job.is_some()
    }
}

fn editor_data(roads: &MapTransport, art: &RoadAssets) -> (StateSource, Vec<RoadInstance>) {
    let mut curves = vec![];
    for (path, route) in roads.routes.iter().enumerate() {
        let entry_id = route.entry_id;
        // Internal 128 m sockets belong to the model. Water paths remain
        // overlays. Neither may be extruded into a second road.
        if !art.ribbons.contains_key(&entry_id) && !art.sweeps.contains_key(&entry_id) {
            continue;
        }
        for pair in route.vertices.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if a == b {
                continue;
            }
            let mix = |t: f32| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
            curves.push(StateCurve {
                entry_id,
                path,
                controls: [a, mix(1. / 3.), mix(2. / 3.), b],
            });
        }
    }
    let instances = art
        .instances
        .iter()
        .flat_map(|template| {
            roads.exits.iter().map(move |exit| RoadInstance {
                property: template.property,
                model: template.model,
                scale: template.scale,
                rotation: exit.rotation,
                position: exit.position,
            })
        })
        .collect();
    (
        StateSource {
            site: "0".into(),
            origin: [0.; 2],
            bounds: None,
            maps: vec![],
            curves,
        },
        instances,
    )
}

/// Reuse the region's vegetation exclusion rule without editing authored
/// forest resources. The network carries the three sockets of each junction.
fn road_mask(roads: &MapTransport, origin: Vec2, span: f32) -> Arc<[u8]> {
    use sc_map::transport::*;
    let n = (span / 16.).round() as usize;
    let mut mask = vec![0; n * n];
    for route in &roads.routes {
        if matches!(
            route.entry_id,
            SHIPPING_MAIN | SHIPPING_SHORE | RAIL_TUNNEL | HIGHWAY_TUNNEL
        ) {
            continue;
        }
        for pair in route.vertices.windows(2) {
            let grid = |p: [f32; 3]| (Vec2::new(p[0], p[1]) - origin) / 16.;
            let (a, b) = (grid(pair[0]), grid(pair[1]));
            let steps = (a.distance(b) * 2.).ceil().clamp(1., 4. * n as f32) as u32;
            for j in 0..=steps {
                let [x, y] = a
                    .lerp(b, j as f32 / steps as f32)
                    .floor()
                    .as_ivec2()
                    .to_array();
                if x >= 0 && y >= 0 && x < n as i32 && y < n as i32 {
                    mask[y as usize * n + x as usize] = 1;
                }
            }
        }
    }
    mask.into()
}
impl Scene {
    pub(super) fn refresh_roads(&mut self, ed: &Editor, data: &[u16]) {
        let Some(stream) = self.road_stream.as_mut() else {
            return;
        };
        let revision = ed.transport_revision();
        if let Some(job) = stream.job.as_ref() {
            if !job.is_finished() {
                return;
            }
            if let Ok((materials, geometry, mask)) = stream.job.take().unwrap().join() {
                stream.materials = materials;
                if stream.revision == Some(revision) {
                    self.tiles.refresh_road_tiles(&stream.mask, &mask);
                    stream.mask = mask;
                    self.roads = geometry;
                }
            }
        }
        if stream.revision == Some(revision) {
            return;
        }
        let Some(network) = ed.map_transport_shared() else {
            self.roads.clear();
            stream.revision = None;
            return;
        };
        stream.revision = Some(revision);
        if !network.routes.iter().any(|r| {
            sc_map::transport::is_highway_entry(r.entry_id)
                || sc_map::transport::is_rail_entry(r.entry_id)
                || r.entry_id == sc_map::interchange::CITY_ROAD
        }) && network.exits.is_empty()
        {
            self.roads.clear();
            self.tiles.refresh_road_tiles(&stream.mask, &[]);
            stream.mask = Arc::default();
            return;
        }
        let (origin, span, side, div, bias) = (
            self.origin,
            self.span,
            self.samples,
            self.height_div,
            self.height_bias,
        );
        let data = data.to_vec();
        let layout = self.road_layout.clone();
        let gpu = self.gpu.clone();
        let sources = stream.sources.clone();
        let mut materials = std::mem::take(&mut stream.materials);
        // At most one asset/mesh job in flight per scene. Never wait on the
        // window thread; a newer edit supersedes a result before it is shown.
        stream.job = Some(std::thread::spawn(move || {
            let art = materials.art.get_or_insert_with(|| sources.roads());
            let (source, instances) = editor_data(&network, art);
            let surface = RoadSurface {
                origin,
                span,
                live: true,
                sample: &|p| {
                    let grid = ((p - origin) * (side as f32 / span))
                        .clamp(Vec2::ZERO, Vec2::splat((side - 1) as f32));
                    let [x, y] = grid.as_uvec2().to_array().map(|v| v as usize);
                    let row = |j: usize| {
                        let a = data[j * side + x] as f32;
                        a + (data[j * side + (x + 1).min(side - 1)] as f32 - a) * grid.x.fract()
                    };
                    let a = row(y);
                    (a + (row((y + 1).min(side - 1)) - a) * grid.y.fract()) / div + bias
                },
            };
            let geometry = surface
                .roads(art, &[source], &instances)
                .into_iter()
                .filter_map(|(png, batch)| {
                    let key = (batch.model_id.is_some(), batch.texture_id);
                    let view = match materials.views.entry(key) {
                        std::collections::hash_map::Entry::Occupied(slot) => slot.get().clone(),
                        std::collections::hash_map::Entry::Vacant(slot) => {
                            let image = decode(png).ok()?;
                            slot.insert(gpu.color_mips(image.dimensions(), &image))
                                .clone()
                        }
                    };
                    Geometry::new(&gpu, &layout, batch, view)
                })
                .collect();
            let mask = road_mask(&network, origin, span);
            (materials, geometry, mask)
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{document::Content, edit::Tool, gpu::Painter};
    use serde_json::json;
    use std::path::PathBuf;

    #[test]
    #[ignore = "requires a map project, original game assets and GPU"]
    fn native_road_texture_and_live_interchange() {
        let root = PathBuf::from(std::env::var_os("OPENSCP_CITYBOX_PROJECT").unwrap());
        let mut ed = Editor::new(crate::document::open_project(&root, true).unwrap());
        let Content::Height { data, .. } = &mut ed.doc.content else {
            unreachable!()
        };
        data.fill(((ed.doc.sea + 1024. + 32.) * ed.doc.scale) as u16);
        ed.edit_settings(|d| {
            d["routes"]=json!([
                {"id":"h","kind":"highway","vertices":[[-900.,0.,0.],[2300.,0.,0.]],"snapToGround":true,"manualElevation":true},
                {"id":"r","kind":"rail","vertices":[[-4096.,-180.,0.],[4096.,-180.,0.]],"snapToGround":true,"manualElevation":true}
            ]);
            d["highwayExits"]=json!([]);
        }).unwrap();
        ed.map_layers = [false, false, false, true];
        ed.camera.frame_map(&ed.doc);
        ed.camera.yaw = 0.;
        ed.camera.pitch = 0.38;
        ed.camera.zoom = 21.;
        ed.camera.pivot = glam::Vec3::Z * 32. / ed.doc.extent;
        let gpu = pollster::block_on(Gpu::new()).unwrap();
        let format = w::TextureFormat::Bgra8UnormSrgb;
        let mut painter = Painter::new(&gpu, format, &ed).unwrap();
        let texture = gpu.device.create_texture(&w::TextureDescriptor {
            label: None,
            size: w::Extent3d {
                width: 1280,
                height: 768,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format,
            usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target = texture.create_view(&Default::default());
        let mut render = |ed: &mut Editor, name: &str| {
            let (revision, input) = ed.begin_transport().unwrap();
            let result = input.compile().unwrap();
            assert_eq!(result.warning, None);
            assert_eq!(result.exits.len(), ed.map().unwrap().exits().count());
            ed.finish_transport(revision, Ok(result));
            let start = std::time::Instant::now();
            loop {
                painter.draw(&gpu, ed, [1280, 768], &target).unwrap();
                if !painter.map_streaming() {
                    break;
                }
                assert!(start.elapsed().as_secs() < 60, "mesh/tiles timeout");
                std::thread::sleep(std::time::Duration::from_millis(6));
            }
            let scene = painter.map_scene();
            let stream = scene.road_stream.as_ref().unwrap();
            let art = stream.materials.art.as_ref().unwrap();
            assert!(
                art.instances
                    .iter()
                    .any(|r| r.property == sc_map::interchange::UNIT)
            );
            let (_, instances) = editor_data(ed.map_transport().unwrap(), art);
            assert_eq!(instances.len(), ed.map().unwrap().exits().count());
            for id in [
                sc_map::transport::HIGHWAY_GROUND,
                sc_map::transport::RAIL_GROUND,
                sc_map::interchange::CITY_ROAD,
            ] {
                assert!(
                    art.ribbons.contains_key(&id) || art.sweeps.contains_key(&id),
                    "{id:08X}"
                );
            }
            eprintln!(
                "{name}: {} batches, {} instances, {:?}",
                scene.road_count(),
                instances.len(),
                start.elapsed()
            );
            assert!(scene.road_count() >= 2);
            let mut pixels = image::RgbaImage::from_raw(
                1280,
                768,
                crate::tests::read_frame(&gpu, &texture, texture.size()),
            )
            .unwrap();
            for p in pixels.pixels_mut() {
                p.0.swap(0, 2)
            }
            if let Some(dir) = std::env::var_os("OPENSCP_EDGE_SHOTS") {
                pixels
                    .save(PathBuf::from(dir).join(format!("{name}.png")))
                    .unwrap();
            }
            (pixels, scene.road_count())
        };
        let (before, n) = render(&mut ed, "roads");
        // Distance along the extended carriageway is not the fraction of
        // the user's much shorter first control segment.
        ed.tool = Tool::Route;
        ed.route.lane = 0;
        ed.map_sidebar.placing_exit = true;
        ed.route_pointer(Vec2::ZERO, Vec2::new(1280., 768.), true)
            .unwrap();
        let (placed, k) = render(&mut ed, "junction");
        let placement = &ed.map_transport().unwrap().exits[0];
        assert!(
            placement.position[0].abs() < 0.1,
            "{:?}",
            placement.position
        );
        assert!(k > n && before != placed);
        ed.edit_settings(|d| d["highwayExits"][0]["side"] = json!("right"))
            .unwrap();
        let (flipped, _) = render(&mut ed, "flipped");
        assert!(placed != flipped);
        ed.edit_settings(|d| d["highwayExits"] = json!([])).unwrap();
        let (removed, count) = render(&mut ed, "removed");
        assert_eq!(n, count);
        assert!(before == removed);
        ed.map_layers[0] = true;
        use crate::ui::map_palette::WorkTool;
        ed.map_sidebar.great_work = Some(WorkTool::Place);
        ed.map_sidebar.placing_exit = false;
        let view = Vec2::new(1280., 768.);
        let target = glam::Vec3::new(-120., 180., 32.) / ed.doc.extent;
        let pos = ed.camera.matrix(view).project_point3(target).truncate();
        ed.route_pointer(pos, view, true).unwrap();
        assert!(
            Vec2::from(ed.map().unwrap().great_works()[0]).distance(Vec2::new(-120., 180.))
                < 0.1
        );
        let original = ed.map().unwrap().great_works()[0];
        ed.camera.zoom = 2.4;
        let place = |ed: &mut Editor, x, y| {
            let target = glam::Vec3::new(x, y, 32.) / ed.doc.extent;
            let pos = ed.camera.matrix(view).project_point3(target).truncate();
            ed.route_pointer(pos, view, true).unwrap();
        };
        place(&mut ed, 1350., -430.);
        assert_eq!(ed.map().unwrap().great_works().len(), 2);
        ed.map_sidebar.great_work = Some(WorkTool::Move(1));
        place(&mut ed, 1570., -580.);
        let sites = ed.map().unwrap().great_works();
        assert_eq!(sites.len(), 2);
        assert_eq!(sites[0], original);
        assert!(Vec2::from(sites[1]).distance(Vec2::new(1570., -580.)) < 0.1);
        let (site, _) = render(&mut ed, "great-work");
        assert_eq!(
            ed.map_transport().unwrap().routes.iter()
                .filter(|r| r.entry_id == sc_map::great_works::ACCESS).count(), 2
        );
        assert!(
            site.pixels()
                .filter(|p| p[0] > 140 && p[1] < 120 && p[2] > 140)
                .count()
                > 50
        );
        ed.history(false);
        assert_eq!(ed.map().unwrap().great_works().len(), 2);
        ed.history(false);
        assert_eq!(ed.map().unwrap().great_works(), &[original]);
        ed.history(false);
        assert!(ed.map().unwrap().great_works().is_empty());
    }
}

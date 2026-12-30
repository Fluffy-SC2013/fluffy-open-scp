//! A project supplies writable height and ecology views to the regional scene.
//! No PNG round trip, readback, or separate terrain/vegetation pipelines.
use super::super::{assets::place_forest, authored};
use super::{Forest, Frame, Geometry, Gpu, Scene, Vec2, cast_slice, forest_atlas::Tile, w};
use crate::{
    document::{Content, Document},
    edit::{Editor, Rect},
};
use anyhow::Result;
use glam::{Mat4, Vec3};
use openscp_project::MapProject;
use std::{path::Path, sync::atomic::AtomicBool, time::Duration};

const METRES: f32 = 2048.;
const CELLS: u32 = 256;
const TREES: u32 = 64 * 64;

pub(super) struct Tiles {
    n: u32,
    visible: Vec<bool>,
    order: Vec<u32>,
    last_wave: Duration,
    #[cfg(test)]
    sample: Option<(usize, [f32; 4])>,
}
impl Tiles {
    pub(super) fn new(span: f32) -> Self {
        let n = (span / METRES).round().max(1.) as u32;
        Self {
            n,
            visible: vec![true; (n * n) as usize],
            order: Vec::new(),
            last_wave: Duration::ZERO,
            #[cfg(test)]
            sample: None,
        }
    }
    pub(super) fn visible(&self, id: u32) -> bool {
        self.visible[id as usize]
    }
    pub(super) fn pending(&self) -> bool {
        !self.order.is_empty()
    }
    fn start(&mut self) {
        self.visible.fill(false);
        let n = self.n;
        self.order = (0..n * n).collect();
        self.order.sort_by_key(|i| {
            let d = |x: u32| (2 * x + 1).abs_diff(n).pow(2);
            std::cmp::Reverse(d(i % n) + d(i / n))
        });
    }
    fn pop(&mut self, side: u32) -> Option<Rect> {
        let id = self.order.pop()?;
        self.visible[id as usize] = true;
        let x = (id % self.n) * CELLS;
        let y = (id / self.n) * CELLS;
        // One texel of overlap for the stitched edge, one more for normals.
        let lo_x = x.saturating_sub(1);
        let lo_y = y.saturating_sub(1);
        Some(Rect {
            x: lo_x,
            y: lo_y,
            w: (x + CELLS + 2).min(side) - lo_x,
            h: (y + CELLS + 2).min(side) - lo_y,
        })
    }
}

pub(super) fn species(
    d: &w::Device,
    origin: Vec2,
    span: f32,
    tree: Option<Geometry>,
    far: Option<Geometry>,
) -> Forest {
    let n = (span / METRES).round().max(1.) as u32;
    let tiles = (0..n * n)
        .map(|i| {
            let center =
                origin + (Vec2::new((i % n) as f32, (i / n) as f32) + Vec2::splat(0.5)) * METRES;
            Tile::new(center.extend(0.), 0..0)
        })
        .collect();
    let instances = d.create_buffer(&w::BufferDescriptor {
        label: Some("Editable forest tiles"),
        size: u64::from(n * n * TREES) * 16,
        usage: w::BufferUsages::VERTEX | w::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    Forest {
        tree,
        far,
        tiles,
        instances,
    }
}

impl Scene {
    pub(crate) fn project_assets(
        map: &MapProject,
        dir: Option<&Path>,
    ) -> openscp_app::map_panel::Region3DDto {
        authored::assets_with_game_data(map, dir)
    }
    pub(crate) fn project(
        gpu: &Gpu,
        map: &MapProject,
        input: &w::Texture,
        eco: &w::Texture,
        format: w::TextureFormat,
        assets: Option<openscp_app::map_panel::Region3DDto>,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        let dto = if map.field_image().is_none() {
            authored::bare(map)
        } else if let Some(assets) = assets {
            assets
        } else {
            authored::assets(map)
        };
        let mut scene = Self::build(gpu, &dto, &[0; 4], cancel, Some((input, eco)), format)?;
        if map.field_image().is_none() {
            scene.live.as_mut().unwrap().start();
        }
        Ok(scene)
    }
    pub(crate) fn continue_tiles(&mut self, other: &mut Self) {
        self.live = other.live.take();
    }
    pub(crate) fn next_tile(&mut self) -> Option<Rect> {
        self.live.as_mut()?.pop(self.samples as u32)
    }
    pub(crate) fn streaming(&self) -> bool {
        self.live.as_ref().is_some_and(Tiles::pending)
    }
    pub(crate) fn tick(&mut self) -> bool {
        let now = self.start.elapsed();
        let Some(tiles) = self.live.as_mut() else {
            return false;
        };
        if now.saturating_sub(tiles.last_wave) < Duration::from_secs_f32(1. / 30.) {
            return false;
        }
        tiles.last_wave = now;
        true
    }
    pub(crate) fn update_trees(&mut self, doc: &Document, dirty: Rect) {
        let Content::Height {
            data,
            project: Some(map),
            ..
        } = &doc.content
        else {
            return;
        };
        self.replant(map, data, dirty)
    }
    pub(crate) fn replant(&mut self, map: &MapProject, data: &[u16], dirty: Rect) {
        if self.forest.is_empty() {
            return;
        }
        let Some((width, fields)) = map.field_image() else {
            return;
        };
        let tiles = self.live.as_mut().unwrap();
        let n = tiles.n;
        let coord = |p: Vec2, side: u32| {
            let [x, y] = ((p - self.origin) * (side as f32 / self.span))
                .as_uvec2()
                .min(glam::UVec2::splat(side - 1))
                .to_array();
            (y * side + x) as usize
        };
        let mut cells = vec![Vec::new(); self.forest.len()];
        // Gradient sampling spans 16 metres beyond the dirty rectangle.
        for y in dirty.y.saturating_sub(2) / CELLS..=((dirty.y + dirty.h + 2) / CELLS).min(n - 1) {
            for x in
                dirty.x.saturating_sub(2) / CELLS..=((dirty.x + dirty.w + 2) / CELLS).min(n - 1)
            {
                let i = y * n + x;
                let origin = self.origin + Vec2::new(x as f32, y as f32) * METRES;
                for batch in &mut cells {
                    batch.clear();
                }
                place_forest(
                    origin,
                    METRES.min(self.span),
                    self.sea,
                    &mut cells,
                    |p| fields[coord(p, width) * 4 + 1] as f32 / 255.,
                    |p| {
                        data[coord(p, self.samples as u32)] as f32 / self.height_div
                            + self.height_bias
                    },
                );
                for (species, v) in self.forest.iter_mut().zip(&cells) {
                    let start = i * TREES;
                    let z = v.iter().map(|p| p[2]).sum::<f32>() / v.len().max(1) as f32;
                    species.tiles[i as usize].update(z, start..start + v.len() as u32);
                    #[cfg(test)]
                    if v.len() > tiles.sample.map_or(0, |(len, _)| len) {
                        tiles.sample = Some((v.len(), v[v.len() / 2]));
                    }
                    if !v.is_empty() {
                        self.gpu.queue.write_buffer(
                            &species.instances,
                            u64::from(start) * 16,
                            cast_slice(v),
                        );
                    }
                }
            }
        }
    }
    pub(crate) fn paint_project(
        &mut self,
        pass: &mut w::RenderPass<'_>,
        ed: &Editor,
        params: &[f32],
    ) {
        let sea = Vec3::Z * ed.doc.sea;
        self.sea = ed.doc.sea;
        let transform =
            Mat4::from_scale(Vec3::splat(1. / self.span)) * Mat4::from_translation(-sea);
        let matrix = Mat4::from_cols_slice(&params[..16]) * transform;
        let eye = ed.camera.eye().truncate() * self.span + sea;
        let resource = ed.channel.checked_sub(1).map(|v| v as usize);
        self.render(
            pass,
            Frame {
                matrix,
                eye,
                zoom: (ed.camera.zoom / 0.92).max(0.01),
                layers: [
                    ed.map_layers[0],
                    ed.map_layers[2] && resource.is_none(),
                    ed.map_layers[1] && resource.is_none(),
                    ed.map_layers[3],
                ],
                resource,
                opacity: 0.8,
                tint: Some(params[32..35].try_into().unwrap()),
                brush: params[24..28].try_into().unwrap(),
                time: self.live.as_ref().unwrap().last_wave.as_secs_f32(),
            },
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires OPENSCP_CITYBOX_PROJECT with trees, game package sources and a graphics adapter"]
    fn studio_map_editor_native_forest() {
        let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_CITYBOX_PROJECT").unwrap());
        let mut ed = Editor::new(crate::document::open_project(&root, true).unwrap());
        ed.camera.frame_map(&ed.doc);
        let gpu = pollster::block_on(Gpu::new()).unwrap();
        let format = w::TextureFormat::Bgra8UnormSrgb;
        gpu.precompile_canvas();
        let mut painter = crate::gpu::Painter::new(&gpu, format, &ed).unwrap();
        assert!(
            !painter.canvas_grid_compiled(),
            "project maps must skip the standalone Lot shader"
        );
        let scene = painter.map_scene();
        assert!(!scene.forest.is_empty());
        assert!(
            scene
                .forest
                .iter()
                .all(|s| s.tree.is_some() && s.far.is_some())
        );
        let count = scene
            .forest
            .iter()
            .flat_map(|s| &s.tiles)
            .map(|t| t.instances.len())
            .sum::<usize>();
        let (_, tree) = scene
            .live
            .as_ref()
            .unwrap()
            .sample
            .expect("no trees placed");
        let texture = gpu.device.create_texture(&w::TextureDescriptor {
            label: None,
            size: w::Extent3d {
                width: 1920,
                height: 1080,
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
        ed.map_layers = [false, false, true, false];
        let mut render = |ed: &mut Editor| {
            painter.draw(&gpu, ed, [1920, 1080], &target).unwrap();
            let mut pixels = image::RgbaImage::from_raw(
                1920,
                1080,
                crate::tests::read_frame(&gpu, &texture, texture.size()),
            )
            .unwrap();
            for p in pixels.pixels_mut() {
                p.0.swap(0, 2)
            }
            pixels
        };
        // Capture the normal project preview as well as the isolated forest comparisons.
        if let Some(dir) = std::env::var_os("OPENSCP_EDGE_SHOTS") {
            let camera = ed.camera;
            ed.map_layers = [false, true, true, true];
            for (label, zoom, pitch, yaw) in [
                ("overview", 0.92, 0.83, -0.36),
                ("landscape", 2.6, 1.03, -0.45),
                ("valley", 4.2, 1.18, 0.62),
            ] {
                ed.camera.zoom = zoom;
                ed.camera.pitch = pitch;
                ed.camera.yaw = yaw;
                render(&mut ed)
                    .save(Path::new(&dir).join(format!("editor-{label}.png")))
                    .unwrap();
            }
            ed.camera = camera;
            ed.map_layers = [false, false, true, false];
        }
        for view in ["far", "near"] {
            if view == "near" {
                ed.camera.pivot =
                    (Vec3::from_slice(&tree[..3]) - Vec3::Z * ed.doc.sea) / ed.doc.extent;
                ed.camera.zoom = 48.;
                ed.camera.pitch = 1.15;
            }
            ed.map_layers[2] = true;
            let on = render(&mut ed);
            ed.map_layers[2] = false;
            let off = render(&mut ed);
            let changed = on
                .pixels()
                .zip(off.pixels())
                .filter(|(a, b)| a != b)
                .count();
            eprintln!("project {view}: {count} native trees, {changed} forest pixels");
            if let Some(dir) = std::env::var_os("OPENSCP_EDGE_SHOTS") {
                on.save(std::path::Path::new(&dir).join(format!("editor-{view}.png")))
                    .unwrap();
            }
            assert!(changed > 10);
            ed.map_layers[2] = true;
            assert!(render(&mut ed) == on);
        }
    }

    #[test]
    fn studio_map_streams_central_tiles_first_and_finishes_all_borders() {
        let mut tiles = Tiles::new(8192.);
        tiles.start();
        assert_eq!(tiles.order.len(), 16);
        let mut coverage = vec![false; 1024 * 1024];
        for i in 0..16 {
            let r = tiles.pop(1024).unwrap();
            if i < 4 {
                assert!(r.x >= 255 && r.y >= 255 && r.x < 768 && r.y < 768);
            }
            for y in r.y..r.y + r.h {
                coverage[(y * 1024 + r.x) as usize..(y * 1024 + r.x + r.w) as usize].fill(true);
            }
            assert_eq!(tiles.visible.iter().filter(|x| **x).count(), i + 1);
        }
        assert!(coverage.iter().all(|v| *v));
        assert!(!tiles.pending());
    }
}

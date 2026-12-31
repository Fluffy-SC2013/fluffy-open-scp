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

use super::tiles::{METRES, Tiles};
const CELLS: u32 = 256;
const TREES: u32 = 64 * 64;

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
        label: Some("Region forest tiles"),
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
    ) -> (openscp_app::map_panel::Region3DDto, authored::Sources) {
        (
            authored::assets_with_game_data(map, dir),
            authored::Sources::for_map(map, dir),
        )
    }
    pub(crate) fn project(
        gpu: &Gpu,
        map: &MapProject,
        input: &w::Texture,
        eco: &w::Texture,
        format: w::TextureFormat,
        assets: Option<(openscp_app::map_panel::Region3DDto, authored::Sources)>,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        let (dto, sources) = if map.field_image().is_none() {
            (authored::bare(map), None)
        } else {
            let (dto, sources) = assets.unwrap_or_else(|| Self::project_assets(map, None));
            (dto, Some(sources))
        };
        let mut scene = Self::build(gpu, &dto, vec![0; 4], cancel, Some((input, eco)), format)?;
        scene.road_stream = sources.map(super::project_roads::RoadStream::new);
        Ok(scene)
    }
    pub(crate) fn continue_tiles(&mut self, other: &mut Self) {
        self.tiles.inherit_heights(&mut other.tiles);
    }
    pub(crate) fn streaming(&self) -> bool {
        self.tiles.pending() || self.road_stream.as_ref().is_some_and(|s| s.pending())
    }
    pub(crate) fn tick(&mut self) -> bool {
        let now = self.start.elapsed();
        let tiles = &mut self.tiles;
        if now.saturating_sub(tiles.last_wave) < Duration::from_secs_f32(1. / 30.) {
            return false;
        }
        tiles.last_wave = now;
        true
    }
    fn map_matrix(&self, matrix: Mat4, sea: f32) -> Mat4 {
        matrix
            * (Mat4::from_scale(Vec3::splat(1. / self.span))
                * Mat4::from_translation(-Vec3::Z * sea))
    }
    fn project_source<'a>(
        &self,
        data: &'a [u16],
        fields: Option<(u32, &'a [u8])>,
        sea: f32,
    ) -> ProjectSource<'a> {
        ProjectSource {
            data,
            fields,
            road_mask: self
                .road_stream
                .as_ref()
                .map(|s| s.mask.clone())
                .unwrap_or_default(),
            side: self.samples as u32,
            origin: self.origin,
            span: self.span,
            scale: self.height_div,
            bias: self.height_bias,
            sea,
        }
    }
    pub(crate) fn stream_project(
        &mut self,
        ed: &Editor,
        view: Vec2,
        input: &w::Texture,
        eco: &w::Texture,
    ) -> u64 {
        let Content::Height {
            project: Some(map),
            data,
            ..
        } = &ed.doc.content
        else {
            return 0;
        };
        self.sea = ed.doc.sea;
        self.refresh_roads(ed, data);
        self.select_tiles(self.map_matrix(ed.camera.matrix(view), self.sea));
        let mut bytes = 0;
        let fields = map.field_image();
        let source = self.project_source(data, fields, self.sea);
        self.tiles.batch(|tiles, id, height| {
            if height {
                bytes += super::tiles::upload(
                    &self.gpu,
                    input,
                    cast_slice(data),
                    2,
                    tiles.rect(id, input.width()),
                );
            }
            if let Some((side, pixels)) = fields {
                bytes += super::tiles::upload(&self.gpu, eco, pixels, 4, tiles.rect(id, side));
                source.plant(&self.gpu, tiles, &mut self.forest, id);
            }
        });
        bytes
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
        let source = self.project_source(data, map.field_image(), doc.sea);
        let n = self.tiles.n;
        // Gradient sampling spans 16 metres beyond the dirty rectangle.
        for y in dirty.y.saturating_sub(2) / CELLS..=((dirty.y + dirty.h + 2) / CELLS).min(n - 1) {
            for x in
                dirty.x.saturating_sub(2) / CELLS..=((dirty.x + dirty.w + 2) / CELLS).min(n - 1)
            {
                let id = y * n + x;
                if self.tiles.resident(id) {
                    source.plant(&self.gpu, &mut self.tiles, &mut self.forest, id);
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
        let matrix = self.map_matrix(Mat4::from_cols_slice(&params[..16]), self.sea);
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
                time: self.tiles.last_wave.as_secs_f32(),
            },
        );
    }
}
struct ProjectSource<'a> {
    road_mask: std::sync::Arc<[u8]>,
    side: u32,
    data: &'a [u16],
    fields: Option<(u32, &'a [u8])>,
    origin: Vec2,
    span: f32,
    scale: f32,
    bias: f32,
    sea: f32,
}
impl ProjectSource<'_> {
    fn plant(&self, gpu: &Gpu, tiles: &mut Tiles, forest: &mut [Forest], id: u32) {
        let Some((width, fields)) = self.fields else {
            return;
        };
        let coord = |p: Vec2, side: u32| {
            let [x, y] = ((p - self.origin) * (side as f32 / self.span))
                .as_uvec2()
                .min(glam::UVec2::splat(side - 1))
                .to_array();
            (y * side + x) as usize
        };
        let origin = self.origin + Vec2::new((id % tiles.n) as f32, (id / tiles.n) as f32) * METRES;
        plant_tile(gpu, tiles, forest, id, |cells| {
            place_forest(
                origin,
                METRES.min(self.span),
                self.sea,
                cells,
                |p| {
                    let cell = ((p - self.origin) / 16.).as_ivec2();
                    if super::tiles::near_road(
                        &self.road_mask,
                        (self.span / 16.) as i32,
                        cell.x,
                        cell.y,
                    ) {
                        return -1.;
                    }
                    fields[coord(p, width) * 4 + 1] as f32 / 255.
                },
                |p| self.data[coord(p, self.side)] as f32 / self.scale + self.bias,
            );
        });
    }
}

pub(super) fn plant_tile(
    gpu: &Gpu,
    _tiles: &mut Tiles,
    forest: &mut [Forest],
    id: u32,
    fill: impl FnOnce(&mut [Vec<[f32; 4]>]),
) {
    if forest.is_empty() {
        return;
    }
    let mut cells = vec![Vec::new(); forest.len()];
    fill(&mut cells);
    for (species, v) in forest.iter_mut().zip(&cells) {
        let start = id * TREES;
        let z = v.iter().map(|p| p[2]).sum::<f32>() / v.len().max(1) as f32;
        species.tiles[id as usize].update(z, start..start + v.len() as u32);
        #[cfg(test)]
        if v.len() > _tiles.sample.map_or(0, |(len, _)| len) {
            _tiles.sample = Some((v.len(), v[v.len() / 2]));
        }
        if !v.is_empty() {
            gpu.queue
                .write_buffer(&species.instances, u64::from(start) * 16, cast_slice(v));
        }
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
        assert!(scene.streaming());
        assert!(
            scene
                .forest
                .iter()
                .flat_map(|s| &s.tiles)
                .all(|t| t.instances.is_empty())
        );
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
        painter.draw(&gpu, &mut ed, [1920, 1080], &target).unwrap();
        assert!(painter.map_streaming());
        while painter.map_streaming() {
            painter.draw(&gpu, &mut ed, [1920, 1080], &target).unwrap();
        }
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
        let (_, tree) = scene.tiles.sample.expect("no trees placed");
        ed.map_layers = [false, false, true, false];
        let mut render = |ed: &mut Editor| {
            painter.draw(&gpu, ed, [1920, 1080], &target).unwrap();
            while painter.map_streaming() {
                painter.draw(&gpu, ed, [1920, 1080], &target).unwrap();
            }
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
}

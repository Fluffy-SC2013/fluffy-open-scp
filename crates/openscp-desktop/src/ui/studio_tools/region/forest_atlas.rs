//! map-native-assets.ts::nativeTreeAssets, map-vegetation.ts::vegetationTiles.
//! One atlas per species. Near trees and camera-facing quads share a single
//! instance buffer and the same 2048 m tile selection.
use super::{Batch, DEPTH, Geometry, Gpu, cast_slice, upload, w};
use glam::Vec3;

pub(super) struct Tile {
    center: Vec3,
    pub(super) instances: std::ops::Range<u32>,
    far: bool,
}
impl Tile {
    pub(super) fn new(center: Vec3, instances: std::ops::Range<u32>) -> Self {
        Self {
            center,
            instances,
            far: false,
        }
    }
    pub(super) fn update(&mut self, z: f32, instances: std::ops::Range<u32>) {
        self.center.z = z;
        self.instances = instances;
    }
    pub(super) fn use_far_zoom(&mut self, eye: Vec3, zoom: f32) -> bool {
        // THREE.LOD adds the second mesh at 1800 m with 0.15 hysteresis.
        let threshold = zoom * if self.far { 1800. * (1. - 0.15) } else { 1800. };
        self.far = self.center.distance_squared(eye) >= threshold * threshold;
        self.far
    }
}
pub(super) struct Bounds {
    center: Vec3,
    width: f32,
    height: f32,
}
impl Bounds {
    pub(super) fn new(mesh: &Batch) -> Option<Self> {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for v in &mesh.vertices {
            let p = Vec3::from_slice(v);
            min = min.min(p);
            max = max.max(p);
        }
        let size = max - min;
        let width = size.x.max(size.y) * 1.45;
        let height = size.z * 1.05;
        (size.is_finite() && width > 0. && height > 0.).then_some(Self {
            center: (min + max) * 0.5,
            width,
            height,
        })
    }
    pub(super) fn bake(
        &self,
        gpu: &Gpu,
        group: &w::BindGroup,
        material: &w::BindGroupLayout,
        pipeline: &w::RenderPipeline,
        tree: &Geometry,
    ) -> Option<Geometry> {
        let device = &gpu.device;
        let size = w::Extent3d {
            width: 256,
            height: 256,
            depth_or_array_layers: 1,
        };
        let make = |format, levels, usage| {
            device.create_texture(&w::TextureDescriptor {
                label: Some("Regional tree atlas"),
                size,
                mip_level_count: levels,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let atlas = make(
            w::TextureFormat::Rgba8Unorm,
            size.max_mips(w::TextureDimension::D2),
            w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::TEXTURE_BINDING,
        );
        let surface = atlas.create_view(&w::TextureViewDescriptor {
            mip_level_count: Some(1),
            ..Default::default()
        });
        let depth =
            make(DEPTH, 1, w::TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default());
        // THREE's local (x,z,-y) tree, seen from (+100,0,+100).
        let params = [
            (self.center.x + self.center.y) * std::f32::consts::FRAC_1_SQRT_2,
            self.center.z,
            2. / self.width,
            2. / self.height,
        ];
        let placement = upload(device, w::BufferUsages::VERTEX, cast_slice(&params));
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("Bake native tree"),
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &surface,
                    depth_slice: None,
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color::TRANSPARENT),
                        store: w::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(w::Operations {
                        load: w::LoadOp::Clear(1.),
                        store: w::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            tree.draw(&mut pass, &placement, 0..1);
        }
        gpu.finish_region_atlas(&mut encoder, &atlas);
        gpu.queue.submit([encoder.finish()]);
        let mut quad = Batch::default();
        for (u, v) in [(0., 0.), (1., 0.), (0., 1.), (1., 1.)] {
            quad.vertices.push([
                (u - 0.5) * self.width,
                self.center.z + (0.5 - v) * self.height,
                0.,
                0.,
                0.,
                1.,
                u,
                v,
            ]);
        }
        quad.indices = vec![0, 2, 1, 1, 2, 3];
        Geometry::new(gpu, material, quad, atlas.create_view(&Default::default()))
    }
}
#[test]
fn studio_map_native_tree_sizes_and_lod_hysteresis() {
    let mut tree = Batch::default();
    assert!(Bounds::new(&tree).is_none());
    tree.vertices = vec![
        [-4., -6., 2., 0., 0., 1., 0., 0.],
        [4., 6., 22., 0., 0., 1., 0., 0.],
    ];
    let b = Bounds::new(&tree).unwrap();
    assert!((b.width - 17.4).abs() < 1e-4);
    assert!((b.height - 21.).abs() < 1e-4);
    assert_eq!(b.center.z, 12.);
    let mut tile = Tile::new(Vec3::ZERO, 0..10);
    for (meters, far) in [
        (1700., false),
        (1800., true),
        (1650., true),
        (1529., false),
        (20000., true),
    ] {
        assert_eq!(tile.use_far_zoom(Vec3::X * meters, 1.), far);
    }
}

//! Local-space directional occlusion. Line references are SimCity-dev-ida.c.
use super::*;
use crate::restoration::Batch;
use std::array::from_fn;
type P = [f32; 3];

struct Volume {
    origin: P,
    width: P,
    dims: [usize; 3],
    pixels: Vec<[u8; 4]>,
}

// kTriangleSamples (175261): square-root map of the base 2/3 Halton sequence.
fn samples() -> [[f32; 2]; 1024] {
    fn radical(mut n: usize, base: usize) -> f32 {
        let mut value = 0.;
        let mut scale = 1.;
        while n > 0 {
            scale /= base as f32;
            value += (n % base) as f32 * scale;
            n /= base;
        }
        value
    }
    from_fn(|i| {
        let r = radical(i + 1, 3).sqrt();
        [radical(i + 1, 2) * r, 1. - r]
    })
}
fn sign(o: usize, k: usize) -> f32 {
    if o & (1 << k) == 0 { 1. } else { -1. }
}

// RasteriseTriangleToDirW (857890-858038). Area and normals are in voxel space.
fn raster(grid: &mut [[f32; 8]], dims: [usize; 3], [a, b, c]: [P; 3], seq: &[[f32; 2]]) {
    let normal: P = from_fn(|k| {
        let i = (k + 1) % 3;
        let j = (k + 2) % 3;
        ((b[i] - a[i]) * (c[j] - a[j]) - (b[j] - a[j]) * (c[i] - a[i])) * 0.5
    });
    let area = normal.iter().map(|v| v * v).sum::<f32>().sqrt();
    if area <= 1e-6 {
        return;
    }
    let weights: [f32; 8] = from_fn(|o| {
        let d = normal
            .iter()
            .enumerate()
            .map(|(k, v)| v * sign(o, k))
            .sum::<f32>();
        if d > 1e-6 {
            d * (0.57735026 / area)
        } else {
            0.
        }
    });
    for &[u, v] in seq.iter().take(4 * (area.ceil().min(256.) as usize)) {
        let [x, y, z]: [usize; 3] =
            from_fn(|k| (a[k] * u + b[k] * v + c[k] * (1. - u - v)).floor() as usize);
        if x < dims[0] && y < dims[1] && z < dims[2] {
            let cell = &mut grid[x + dims[0] * (y + dims[1] * z)];
            for o in 0..8 {
                cell[o] = cell[o].max(weights[o]);
            }
        }
    }
}

// AOSweep8 (857235-857548), sScale3=1/3, sDiagonal3=1 (170151-2).
// Incoming flux is stored before adding this cell's own coverage.
fn sweep(grid: &mut [[f32; 8]], [w, h, d]: [usize; 3]) {
    let mut flux = vec![0.; grid.len()];
    for o in 0..8 {
        let rev = |i: usize, n: usize, k: usize| if o & (1 << k) == 0 { i } else { n - 1 - i };
        for z in 0..d {
            for y in 0..h {
                for x in 0..w {
                    let i = x + w * (y + h * z);
                    let j = rev(x, w, 0) + w * (rev(y, h, 1) + h * rev(z, d, 2));
                    let a = if x > 0 { flux[i - 1] } else { 0. };
                    let b = if y > 0 { flux[i - w] } else { 0. };
                    let c = if z > 0 { flux[i - w * h] } else { 0. };
                    let incoming = ((a * (1. - b * c) + b + c) / 3.0_f32).min(1.);
                    let occ = grid[j][o];
                    flux[i] = occ + (1. - occ) * incoming;
                    grid[j][o] = incoming;
                }
            }
        }
    }
}
// FillDirAOFromDirW8 and TaperVolume (856504-856789), logical RGBA.
fn encode(grid: &[[f32; 8]], [w, h, d]: [usize; 3]) -> Vec<[u8; 4]> {
    let mut edge = 0;
    let mut pixels: Vec<_> = grid
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let weight = f.iter().sum::<f32>() * 0.125;
            let dir: P = from_fn(|k| f.iter().enumerate().map(|(o, v)| v * sign(o, k)).sum());
            let len = dir.iter().map(|v| v * v).sum::<f32>().sqrt() + 1e-8;
            let [r, g, b] = dir.map(|v| ((v / len * weight + 1.) * 127.5) as u8);
            let alpha = (weight * 255.) as u8;
            let (x, y, z) = (i % w, (i / w) % h, i / (w * h));
            if x == 0 || x + 1 == w || y == 0 || y + 1 == h || z == 0 || z + 1 == d {
                edge = edge.max(alpha);
            }
            [r, g, b, alpha]
        })
        .collect();
    let floor = edge.min(128);
    for p in &mut pixels {
        p[3] = (p[3].saturating_sub(floor) as f32 * (255. / (255 - floor) as f32)) as u8;
    }
    pixels
}
fn build(batch: &Batch, seq: &[[f32; 2]], [eps, cell, max]: P) -> Option<Volume> {
    // ComputeBBox and FindCellsForBBox (858187,857625).
    let extent = batch.local.extent;
    let half: P = from_fn(|k| {
        extent[k]
            + if eps > 0. {
                (extent[(k + 1) % 3] * extent[(k + 2) % 3] / (std::f32::consts::PI * eps)).sqrt()
            } else {
                0.
            }
    });
    if half.iter().any(|x| !x.is_finite() || *x <= 0.) {
        return None;
    }
    let width = half.map(|x| 2. * x);
    let origin: P = from_fn(|k| batch.local.center[k] - half[k]);
    let dims = width.map(|s| {
        ((s / cell).ceil().clamp(1., 64.) as usize)
            .next_power_of_two()
            .min(max.clamp(1., 64.) as usize)
    });
    let points: Vec<P> = batch
        .vertices
        .iter()
        .map(|v| from_fn(|k| (v[k] - origin[k]) / width[k] * dims[k] as f32))
        .collect();
    let mut grid = vec![[0.; 8]; dims.iter().product()];
    for t in batch.indices.as_chunks::<3>().0 {
        raster(&mut grid, dims, t.map(|i| points[i as usize]), seq);
    }
    sweep(&mut grid, dims);
    Some(Volume {
        origin,
        width,
        dims,
        pixels: encode(&grid, dims),
    })
}

pub(super) struct Volumes {
    pub stock: bool,
    pipeline: RenderPipeline,
    draws: Vec<(BindGroup, u32)>,
    pub result: TextureView,
}
fn volume_target(stock: bool) -> ColorTargetState {
    // 843BA4BD and 85DCBD3A both write only lightScalar.g. The
    // 7000005C shader exists but has no material in the retail tables.
    let format = if stock {
        TextureFormat::Rgba8Unorm
    } else {
        TextureFormat::Rgba16Float
    };
    ColorTargetState {
        format,
        write_mask: if stock {
            ColorWrites::GREEN
        } else {
            ColorWrites::ALL
        },
        blend: Some(BlendState {
            color: BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor: if stock {
                    BlendFactor::OneMinusSrcAlpha
                } else {
                    BlendFactor::One
                },
                operation: BlendOperation::Add,
            },
            alpha: BlendComponent {
                src_factor: BlendFactor::Zero,
                dst_factor: BlendFactor::OneMinusSrcAlpha,
                operation: BlendOperation::Add,
            },
        }),
    }
}
impl Volumes {
    pub fn new(
        device: &Device,
        queue: &Queue,
        shader: &ShaderModule,
        frame: &Buffer,
        depth: &TextureView,
        input: &TextureView,
        view: &Overview,
        saved: &SavedBuildings,
        size: [u32; 2],
    ) -> Self {
        let stock = saved.bounce_tint.is_none();
        let target = volume_target(stock);
        let format = target.format;
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("directional volume decals"),
            layout: None,
            vertex: VertexState {
                module: shader,
                entry_point: Some("volume_vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(FragmentState {
                module: shader,
                entry_point: Some(if stock {
                    "volume_fs"
                } else {
                    "volume_bounce_fs"
                }),
                compilation_options: Default::default(),
                targets: &[Some(target)],
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let layout = pipeline.get_bind_group_layout(0);
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let seq = samples();
        let mut draws = Vec::new();
        let mut bytes = 0;
        // Keep the scratch grids bounded even for many unique meshes.
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8);
        // A mesh can be shared by graphics units with different voxel settings.
        let mut fields = Vec::new();
        for batch in &view.batches {
            let mut variants = std::collections::BTreeMap::new();
            for instance in &batch.instances {
                let params = saved.ao.get(&instance.key).map_or([0.1, 1., 64.], |v| v.0);
                variants
                    .entry(params.map(f32::to_bits))
                    .or_insert_with(Vec::new)
                    .push(instance);
            }
            for (key, instances) in variants {
                fields.push((batch, key.map(f32::from_bits), instances));
            }
        }
        for group in fields.chunks(workers) {
            let baked = std::thread::scope(|s| {
                let jobs: Vec<_> = group
                    .iter()
                    .map(|&(b, params, _)| {
                        let samples = &seq;
                        s.spawn(move || build(b, samples, params))
                    })
                    .collect();
                jobs.into_iter()
                    .map(|j| j.join().unwrap())
                    .collect::<Vec<_>>()
            });
            for ((_, _, instances), field) in group.iter().zip(baked) {
                let Some(v) = field else { continue };
                let mut boxes = Vec::new();
                for i in instances {
                    boxes.extend(i.matrix);
                    let tuning = saved.ao.get(&i.key).map_or([1., 1., 2.], |v| v.1);
                    for row in [
                        v.origin,
                        v.width,
                        tuning,
                        saved.bounce_tint.unwrap_or([1.; 3]),
                    ] {
                        boxes.extend(row);
                        boxes.push(0.);
                    }
                }
                if boxes.is_empty() {
                    continue;
                }
                let models = device.create_buffer_init(&util::BufferInitDescriptor {
                    label: Some("volume transforms"),
                    usage: BufferUsages::STORAGE,
                    contents: bytemuck::cast_slice(&boxes),
                });
                let [width, height, depth_or_array_layers] = v.dims.map(|n| n as u32);
                bytes += v.pixels.len() * 4;
                let texture = device
                    .create_texture_with_data(
                        queue,
                        &TextureDescriptor {
                            label: Some("DirW8"),
                            size: Extent3d {
                                width,
                                height,
                                depth_or_array_layers,
                            },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: TextureDimension::D3,
                            format: TextureFormat::Rgba8Unorm,
                            usage: TextureUsages::TEXTURE_BINDING,
                            view_formats: &[],
                        },
                        util::TextureDataOrder::LayerMajor,
                        bytemuck::cast_slice(&v.pixels),
                    )
                    .create_view(&Default::default());
                let group = device.create_bind_group(&BindGroupDescriptor {
                    label: Some("volume"),
                    layout: &layout,
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: BindingResource::TextureView(input),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: BindingResource::TextureView(depth),
                        },
                        BindGroupEntry {
                            binding: 2,
                            resource: frame.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 11,
                            resource: models.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 12,
                            resource: BindingResource::TextureView(&texture),
                        },
                        BindGroupEntry {
                            binding: 13,
                            resource: BindingResource::Sampler(&sampler),
                        },
                    ],
                });
                draws.push((group, instances.len() as u32));
            }
        }
        eprintln!(
            "ao_volumes={} bytes={} configured={}",
            draws.len(),
            bytes,
            saved.ao.len()
        );
        Self {
            pipeline,
            draws,
            stock,
            result: super::sunlight::target(device, size[0], size[1], format),
        }
    }
    pub fn encode(&self, encoder: &mut CommandEncoder) {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("volume bounce and visibility"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &self.result,
                resolve_target: None,
                depth_slice: None,
                ops: Operations {
                    load: LoadOp::Clear(if self.stock {
                        Color::WHITE
                    } else {
                        Color::BLACK
                    }),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        for (group, count) in &self.draws {
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..4, 0..*count);
        }
    }
}

#[test]
fn octant_sweep_propagates_outward() {
    let mut grid = [[0.; 8]; 27];
    grid[13][0] = 1.;
    sweep(&mut grid, [3; 3]);
    assert_eq!(grid[13][0], 0.);
    assert_eq!(grid[14][0], 1. / 3.);
    assert_eq!(grid[12][0], 0.);
    assert_eq!(grid[17][0], 2. / 9.);
    let mut f = [[0.; 8]; 27];
    f[13] = [1., 0., 1., 0., 1., 0., 1., 0.];
    assert_eq!(encode(&f, [3; 3])[13], [191, 127, 127, 127]);
    f[0] = [0.25; 8];
    assert_eq!(encode(&f, [3; 3])[0][3], 0);
}
#[test]
fn triangle_samples_and_orientation() {
    let seq = samples();
    for (i, [a, b]) in [[0.288675, 0.42265], [0.204124, 0.183503], [0.25, 0.666667]]
        .into_iter()
        .enumerate()
    {
        assert!((seq[i][0] - a).abs() < 1e-6 && (seq[i][1] - b).abs() < 1e-6);
    }
    let mut grid = [[0.; 8]; 8];
    raster(
        &mut grid,
        [2; 3],
        [[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]],
        &seq,
    );
    assert!(grid[0][0] > 0.57);
    assert_eq!(grid[0][4], 0.);
}

#[test]
fn retail_ao_preserves_direct_and_attenuates_green() {
    let target = volume_target(true);
    assert_eq!(target.format, TextureFormat::Rgba8Unorm);
    assert_eq!(target.write_mask, ColorWrites::GREEN);
    let blend = target.blend.unwrap().color;
    assert_eq!(blend.src_factor, BlendFactor::One);
    assert_eq!(blend.dst_factor, BlendFactor::OneMinusSrcAlpha);
    assert_eq!(blend.operation, BlendOperation::Add);
    let custom = volume_target(false);
    assert_eq!(custom.format, TextureFormat::Rgba16Float);
    assert_eq!(custom.blend.unwrap().color.dst_factor, BlendFactor::One);
}

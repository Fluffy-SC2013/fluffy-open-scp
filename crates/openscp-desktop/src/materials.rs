use super::*;
use crate::document::{Diffuse, Model, Part};
use openscp_app::package_service::native_render::Maps;

#[cfg(test)]
#[path = "car_quality.rs"]
mod car_quality;
#[cfg(test)]
#[path = "facade_quality.rs"]
mod quality;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Diffuse,
    Facade,
    Vehicle,
}

pub(super) struct Pipeline {
    pipeline: w::RenderPipeline,
    layout: w::BindGroupLayout,
    sampler: w::Sampler,
}
impl Pipeline {
    pub(super) fn new(gpu: &Gpu, shared: &Pipelines, kind: Kind) -> Self {
        let samples = shared.samples == 4
            && kind == Kind::Facade
            && gpu
                .adapter
                .get_downlevel_capabilities()
                .flags
                .contains(w::DownlevelFlags::MULTISAMPLED_SHADING);
        Self::build(&gpu.device, shared, kind, samples)
    }
    fn build(device: &w::Device, shared: &Pipelines, kind: Kind, sample_shading: bool) -> Self {
        let facade = kind == Kind::Facade;
        let format = shared.format;
        let global = &shared.layout;
        let shader = if facade {
            // MSAA by itself still shades one point per pixel. On supported
            // adapters evaluate the four fractional window/brick samples.
            // Remove sample interpolation before parsing on downlevel hosts.
            let source = include_str!("facade.wgsl");
            if sample_shading {
                model_shader(device, source)
            } else {
                model_shader(
                    device,
                    &source.replace("@interpolate(perspective, sample)", ""),
                )
            }
        } else if kind == Kind::Vehicle {
            model_shader(
                device,
                concat!(
                    include_str!("view.wgsl"),
                    "\n",
                    include_str!("vehicle.wgsl")
                ),
            )
        } else {
            shared.shader.clone()
        };
        let (label, count) = match kind {
            Kind::Facade => ("RW4 building4", 8),
            Kind::Vehicle => ("RW4 vehicle", 7),
            Kind::Diffuse => ("RW4 diffuse", 2),
        };
        let inputs = (0..count)
            .map(|binding| w::BindGroupLayoutEntry {
                binding,
                visibility: w::ShaderStages::FRAGMENT,
                ty: if binding == 1 {
                    w::BindingType::Sampler(w::SamplerBindingType::Filtering)
                } else if binding == 7 {
                    w::BindingType::Buffer {
                        ty: w::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    }
                } else {
                    w::BindingType::Texture {
                        sample_type: w::TextureSampleType::Float {
                            filterable: !facade || binding != 2,
                        },
                        view_dimension: w::TextureViewDimension::D2,
                        multisampled: false,
                    }
                },
                count: None,
            })
            .collect::<Vec<_>>();
        let layout = device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: Some(label),
            entries: &inputs,
        });
        let diffuse_attrs = w::vertex_attr_array![2=>Float32x2];
        let facade_attrs = w::vertex_attr_array![2=>Float32x4,3=>Float32x2,4=>Float32x3];
        let sampler = device.create_sampler(&w::SamplerDescriptor {
            address_mode_u: w::AddressMode::Repeat,
            address_mode_v: w::AddressMode::Repeat,
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            mipmap_filter: w::MipmapFilterMode::Linear,
            anisotropy_clamp: if facade { 16 } else { 8 },
            ..Default::default()
        });
        let pipeline_layout = device.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &[Some(global), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pipeline_layout),
            vertex: w::VertexState {
                module: &shader,
                entry_point: Some(if facade {
                    "facade_vertex"
                } else {
                    "diffuse_vertex"
                }),
                compilation_options: Default::default(),
                buffers: &[
                    w::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: w::VertexStepMode::Vertex,
                        attributes: &w::vertex_attr_array![0=>Float32x3,1=>Float32x3],
                    },
                    w::VertexBufferLayout {
                        array_stride: if facade {
                            std::mem::size_of::<[f32; 9]>() as u64
                        } else {
                            8
                        },
                        step_mode: w::VertexStepMode::Vertex,
                        attributes: if facade {
                            &facade_attrs
                        } else {
                            &diffuse_attrs
                        },
                    },
                ],
            },
            fragment: Some(w::FragmentState {
                module: &shader,
                entry_point: Some(match kind {
                    Kind::Facade => "facade_pixel",
                    Kind::Vehicle => "vehicle_pixel",
                    Kind::Diffuse => "diffuse_pixel",
                }),
                compilation_options: w::PipelineCompilationOptions {
                    constants: if sample_shading {
                        &[("footprint_scale", 0.5)]
                    } else {
                        &[]
                    },
                    ..Default::default()
                },
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            multisample: w::MultisampleState {
                count: shared.samples,
                ..Default::default()
            },
            depth_stencil: Some(w::DepthStencilState {
                format: w::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(w::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            layout,
            sampler,
        }
    }
    fn upload(&self, gpu: &Gpu, diffuse: &Diffuse, mips: &mut mipmaps::Batch<'_>) -> w::BindGroup {
        let device = &gpu.device;
        let layout = &self.layout;
        let sampler = &self.sampler;
        let image = &diffuse.image;
        let texture = mips.upload(
            image.dimensions(),
            w::TextureFormat::Rgba8UnormSrgb,
            image.as_raw(),
        );
        device.create_bind_group(&w::BindGroupDescriptor {
            label: Some("RW4 diffuse"),
            layout,
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: w::BindingResource::TextureView(&texture),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::Sampler(sampler),
                },
            ],
        })
    }
    fn bind_vehicle(
        &self,
        gpu: &Gpu,
        maps: &openscp_app::package_service::native_render::Vehicle,
        cache: &mut ViewCache,
        mips: &mut mipmaps::Batch<'_>,
        uploaded: &mut u64,
    ) -> w::BindGroup {
        let mut view = map_loader(gpu, cache, mips, uploaded);
        let textures = [
            view(Some(&maps.diffuse), true, true, [0; 4]),
            view(maps.normal.as_ref(), false, true, [128; 4]),
            view(maps.specular.as_ref(), false, true, [0; 4]),
            view(maps.control.as_ref(), false, true, [0, 0, 255, 255]),
            view(maps.cabin.as_ref(), true, true, [0; 4]),
            view(maps.palette.as_ref(), true, false, [0; 4]),
        ];
        let entries = textures
            .iter()
            .zip([0, 2, 3, 4, 5, 6])
            .map(|(v, binding)| w::BindGroupEntry {
                binding,
                resource: w::BindingResource::TextureView(v),
            })
            .chain([w::BindGroupEntry {
                binding: 1,
                resource: w::BindingResource::Sampler(&self.sampler),
            }])
            .collect::<Vec<_>>();
        gpu.device.create_bind_group(&w::BindGroupDescriptor {
            label: Some("RW4 vehicle"),
            layout: &self.layout,
            entries: &entries,
        })
    }
    fn bind_facade(
        &self,
        gpu: &Gpu,
        maps: &Maps,
        cache: &mut ViewCache,
        mips: &mut mipmaps::Batch<'_>,
        uploaded: &mut u64,
    ) -> w::BindGroup {
        let bytes = bytemuck::cast_slice(&maps.params);
        *uploaded += bytes.len() as u64;
        let params = map_view(gpu, (maps.columns, 4), w::TextureFormat::Rgba32Float, bytes);
        let mut view = map_loader(gpu, cache, mips, uploaded);
        let tint = view(Some(&maps.tint), false, true, [0; 4]);
        let normal = view(maps.normal.as_ref(), false, true, [128, 128, 255, 255]);
        let shader = view(maps.shader.as_ref(), false, true, [0, 0, 0, 255]);
        let palette = view(Some(&maps.palette), true, false, [0; 4]);
        let interior = view(maps.interior.as_ref(), true, true, [0; 4]);
        drop(view);
        // Resolve once when the material is cached. Keep the six source
        // slots and the RW4 parameter table untouched, including flat maps
        // that still supply gloss and window data through their B/A channels.
        let has_height = maps
            .shader
            .as_ref()
            .is_some_and(|map| relief_has_height(map.as_raw()));
        let capabilities = gpu
            .device
            .create_buffer_init(&w::util::BufferInitDescriptor {
                label: Some("Building4 material capabilities"),
                contents: bytemuck::cast_slice(&[u32::from(has_height), 0, 0, 0]),
                usage: w::BufferUsages::UNIFORM,
            });
        *uploaded += 16;
        let entries = [&tint, &params, &normal, &shader, &palette, &interior]
            .into_iter()
            .zip([0, 2, 3, 4, 5, 6])
            .map(|(view, binding)| w::BindGroupEntry {
                binding,
                resource: w::BindingResource::TextureView(view),
            })
            .chain([
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::Sampler(&self.sampler),
                },
                w::BindGroupEntry {
                    binding: 7,
                    resource: capabilities.as_entire_binding(),
                },
            ])
            .collect::<Vec<_>>();
        gpu.device.create_bind_group(&w::BindGroupDescriptor {
            label: Some("RW4 facade"),
            layout: &self.layout,
            entries: &entries,
        })
    }
}

// render/plan/relief.ts reliefHasHeight. At least 1% of the red
// channel must be above 23/255. Stop at the first qualifying count.
fn relief_has_height(rgba: &[u8]) -> bool {
    let minimum = (rgba.len() / 4).div_ceil(100);
    minimum > 0
        && rgba
            .chunks_exact(4)
            .filter(|p| p[0] > 23)
            .nth(minimum - 1)
            .is_some()
}

type ViewCache = HashMap<(Option<*const image::RgbaImage>, bool, bool, [u8; 4]), w::TextureView>;

fn map_loader<'a>(
    gpu: &'a Gpu,
    cache: &'a mut ViewCache,
    mips: &'a mut mipmaps::Batch<'_>,
    uploaded: &'a mut u64,
) -> impl FnMut(Option<&Arc<image::RgbaImage>>, bool, bool, [u8; 4]) -> w::TextureView + 'a {
    // Separate sRGB colors from linear control maps. Palette alpha and
    // interior alpha are numeric data even when the RGB channels are sRGB.
    move |image: Option<&Arc<image::RgbaImage>>, srgb: bool, filter: bool, fallback: [u8; 4]| {
        let key = (image.map(Arc::as_ptr), srgb, filter, fallback);
        cache
            .entry(key)
            .or_insert_with(|| {
                let (dims, data) = image
                    .map(|i| (i.dimensions(), i.as_raw().as_slice()))
                    .unwrap_or(((1, 1), &fallback));
                *uploaded += data.len() as u64;
                let format = if srgb {
                    w::TextureFormat::Rgba8UnormSrgb
                } else {
                    w::TextureFormat::Rgba8Unorm
                };
                if filter {
                    mips.upload(dims, format, data)
                } else {
                    map_view(gpu, dims, format, data)
                }
            })
            .clone()
    }
}

fn map_view(gpu: &Gpu, size: (u32, u32), format: w::TextureFormat, data: &[u8]) -> w::TextureView {
    gpu.device
        .create_texture_with_data(
            &gpu.queue,
            &w::TextureDescriptor {
                label: Some("RW4 texture"),
                size: w::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format,
                usage: w::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            w::util::TextureDataOrder::LayerMajor,
            data,
        )
        .create_view(&Default::default())
}

fn coordinates(part: &Part) -> &[u8] {
    if let Some(layer) = &part.facade {
        bytemuck::cast_slice(&layer.vertices)
    } else if let Some(layer) = &part.texture {
        bytemuck::cast_slice(&layer.uv)
    } else {
        &[]
    }
}

// Each model owns one immutable draw list, including material and UV bindings.
// Camera movement updates only the global uniform. White mode bypasses the
// bundle and draws the very same position and normal buffer in one call.
pub(super) fn record(
    gpu: &Gpu,
    pipelines: &Pipelines,
    model: &Model,
    vertices: &w::Buffer,
    bindings: &w::BindGroup,
    instances: std::ops::Range<u32>,
    uploaded: &mut u64,
    animated_uv: Option<&mut Option<w::Buffer>>,
) -> Option<stats::Recorded> {
    // One flat upload keeps all UV slices alive until the encoder finishes.
    let size = model
        .parts
        .iter()
        .map(|p| coordinates(p).len() as u64)
        .sum::<u64>();
    if size == 0 {
        return None;
    }
    let uv = gpu.device.create_buffer(&w::BufferDescriptor {
        label: Some("RW4 UV"),
        size,
        usage: w::BufferUsages::VERTEX
            | if animated_uv.is_some() {
                w::BufferUsages::COPY_DST
            } else {
                w::BufferUsages::empty()
            },
        mapped_at_creation: true,
    });
    {
        let mut bytes = uv.slice(..).get_mapped_range_mut();
        let mut offset = 0;
        for data in model
            .parts
            .iter()
            .map(coordinates)
            .filter(|d| !d.is_empty())
        {
            bytes
                .slice(offset..offset + data.len())
                .copy_from_slice(data);
            offset += data.len()
        }
    }
    uv.unmap();
    if let Some(out) = animated_uv {
        *out = Some(uv.clone());
    }
    *uploaded += size;
    let mut offset = 0u64;
    let mut encoder = gpu
        .device
        .create_render_bundle_encoder(&w::RenderBundleEncoderDescriptor {
            label: Some("RW4 model"),
            color_formats: &[Some(pipelines.format)],
            depth_stencil: Some(w::RenderBundleDepthStencil {
                format: w::TextureFormat::Depth32Float,
                depth_read_only: false,
                stencil_read_only: true,
            }),
            sample_count: pipelines.samples,
            multiview: None,
        });
    // Avoid hashing large images. Repeated resources in adjacent parts
    // are byte-checked, with bounded history per dimension.
    let mut images: HashMap<(u32, u32), Vec<(&[u8], w::BindGroup)>> = HashMap::new();
    let mut facades = HashMap::new();
    let mut vehicles = HashMap::new();
    let mut maps = ViewCache::new();
    let mut mips = mipmaps::Batch::new(gpu, pipelines);
    let mut stats = FrameStats {
        geometries: 1,
        ..Default::default()
    };
    encoder.set_bind_group(0, bindings, &[]);
    for part in &model.parts {
        let range = part.range.clone();
        let start = u64::from(range.start) * std::mem::size_of::<Vertex>() as u64;
        encoder.set_vertex_buffer(0, vertices.slice(start..));
        let program;
        if let Some(layer) = &part.facade {
            program = Program::Facade;
            let material = pipelines
                .facade
                .get_or_init(|| Pipeline::new(gpu, pipelines, Kind::Facade));
            let binding = facades.entry(Arc::as_ptr(&layer.maps)).or_insert_with(|| {
                material.bind_facade(gpu, &layer.maps, &mut maps, &mut mips, uploaded)
            });
            encoder.set_pipeline(&material.pipeline);
            encoder.set_bind_group(1, &*binding, &[]);
            encoder.set_vertex_buffer(1, uv.slice(offset..));
            offset += coordinates(part).len() as u64;
        } else if let Some(car) = part.texture.as_ref().and_then(|t| t.vehicle.as_ref()) {
            program = Program::Vehicle;
            let material = pipelines
                .vehicle
                .get_or_init(|| Pipeline::new(gpu, pipelines, Kind::Vehicle));
            let binding = vehicles
                .entry(Arc::as_ptr(car))
                .or_insert_with(|| material.bind_vehicle(gpu, car, &mut maps, &mut mips, uploaded));
            encoder.set_pipeline(&material.pipeline);
            encoder.set_bind_group(1, &*binding, &[]);
            encoder.set_vertex_buffer(1, uv.slice(offset..));
            offset += coordinates(part).len() as u64;
        } else if let Some(layer) = &part.texture {
            program = Program::Diffuse;
            let material = pipelines
                .diffuse
                .get_or_init(|| Pipeline::new(gpu, pipelines, Kind::Diffuse));
            let same_size = images.entry(layer.image.dimensions()).or_default();
            let bytes = layer.image.as_raw().as_slice();
            let binding = if let Some((_, binding)) = same_size
                .iter()
                .rev()
                .find(|(candidate, _)| *candidate == bytes)
            {
                binding.clone()
            } else {
                stats.textures += 1;
                let binding = material.upload(gpu, layer, &mut mips);
                if same_size.len() == 8 {
                    same_size.remove(0);
                }
                same_size.push((bytes, binding.clone()));
                *uploaded += bytes.len() as u64;
                binding
            };
            encoder.set_pipeline(&material.pipeline);
            encoder.set_bind_group(1, &binding, &[]);
            encoder.set_vertex_buffer(1, uv.slice(offset..));
            offset += layer.uv.len() as u64 * 8;
        } else {
            program = Program::Mesh;
            encoder.set_pipeline(&pipelines.mesh);
        }
        stats.count(program, range.len(), instances.len());
        encoder.draw(0..range.end - range.start, instances.clone());
    }
    mips.finish();
    stats.textures += maps.len();
    Some(stats::Recorded {
        commands: encoder.finish(&w::RenderBundleDescriptor {
            label: Some("RW4 model"),
        }),
        stats,
    })
}

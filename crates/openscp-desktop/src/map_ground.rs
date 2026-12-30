//! Material pass for a live authored heightfield. The editable height and resource
//! textures remain on the existing incremental upload path.
use super::*;
// terrain-material.ts fallbackPalette, keyed by the package's cubemap rather
// than inferred from average grass. Hardware sRGB mips preserve original sizes.
pub(crate) struct Palette {
    pub(crate) faces: [u32; 4],
    pub(crate) forest: u32,
    pub(crate) mix: f32,
    pub(crate) gain: f32,
}
pub(crate) fn palette(name: &str) -> Palette {
    let (faces, forest, mix, gain) = match name {
        "desert" => (
            [0x9a714a, 0xc69e66, 0x9f6440, 0xb8905b],
            0x7a5e3d,
            0.16,
            1.45,
        ),
        "tropical" => (
            [0x5c6d42, 0x2e6d2c, 0x4b5e3d, 0xdcc089],
            0x1f5222,
            0.62,
            1.28,
        ),
        "coastal" => (
            [0x7a6955, 0x3b6538, 0x606a58, 0xb39d76],
            0x294930,
            0.58,
            1.32,
        ),
        "delta" => (
            [0x6f5842, 0x69773c, 0x8a8d8b, 0x9f845c],
            0x5c6630,
            0.55,
            1.25,
        ),
        _ => ([0xac946d, 0x58813f, 0xb7a07b, 0xc5b588], 0x395c38, 0.6, 1.),
    };
    Palette {
        faces,
        forest,
        mix,
        gain,
    }
}
pub(crate) fn linear_color(color: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| {
        let c = ((color >> s) & 255) as f32 / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    })
}

pub(super) struct Ground {
    pipeline: w::RenderPipeline,
    faces: w::BindGroup,
    canopy: w::RenderPipeline,
    tree_cells: u32,
    lake: w::RenderPipeline,
    start: std::time::Instant,
    last_wave: std::time::Duration,
    pub(super) water_time: f32,
}
impl Ground {
    pub(super) fn new(gpu: &Gpu, base: &Pipelines, doc: &Document) -> Option<Self> {
        let Content::Height {
            project: Some(map), ..
        } = &doc.content
        else {
            return None;
        };
        let d = &gpu.device;
        let biome = sc_map::authored_environment::Biome::parse(map.biome()).unwrap_or_default();
        let app = map
            .terrain_app()
            .and_then(|path| dbpf::Package::open(path).ok());
        let images = app
            .as_ref()
            .map(|pkg| {
                use sc_properties::region_3d::{terrain_cubemap_pngs, terrain_detail_pngs};
                if biome == sc_map::authored_environment::Biome::Temperate {
                    terrain_detail_pngs(pkg)
                } else {
                    terrain_cubemap_pngs(pkg, biome.diffuse_cubemap())
                        .unwrap_or_else(|| terrain_detail_pngs(pkg))
                }
            })
            .unwrap_or_default();
        let mut palette = palette(map.biome());
        let maps = ["dirt", "grass", "cliff", "sand"].map(|id| {
            if let Some(pixels) = images
                .get(id)
                .and_then(|v| image::load_from_memory(v).ok())
                .map(|v| v.to_rgba8())
            {
                return gpu.color_mips(pixels.dimensions(), pixels.as_raw());
            }
            if id == "grass" {
                palette.gain = 1.;
            }
            let slot = match id {
                "grass" => 1,
                "cliff" => 2,
                "sand" => 3,
                _ => 0,
            };
            let [_, r, g, b] = palette.faces[slot].to_be_bytes();
            gpu.color_mips((1, 1), &[r, g, b, 255])
        });
        let foam = app
            .as_ref()
            .and_then(openscp_app::map_panel::water_foam_png)
            .and_then(|bytes| image::load_from_memory(&bytes).ok())
            .map(|image| {
                let image = image.to_rgba8();
                gpu.color_mips(image.dimensions(), image.as_raw())
            })
            .unwrap_or_else(|| gpu.color_mips((1, 1), &[0; 4]));
        let shader = model_shader(
            d,
            concat!(
                include_str!("view.wgsl"),
                "\n",
                include_str!("terrain_material.wgsl"),
                "\n",
                include_str!("map_water.wgsl"),
                "\n",
                include_str!("map_ground.wgsl")
            ),
        );
        let tex = |binding| w::BindGroupLayoutEntry {
            binding,
            visibility: w::ShaderStages::FRAGMENT,
            ty: w::BindingType::Texture {
                sample_type: w::TextureSampleType::Float { filterable: true },
                view_dimension: w::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = d.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: Some("Map faces"),
            entries: &[
                tex(2),
                tex(3),
                tex(4),
                tex(5),
                tex(8),
                w::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: w::ShaderStages::FRAGMENT,
                    ty: w::BindingType::Sampler(w::SamplerBindingType::Filtering),
                    count: None,
                },
                w::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: w::ShaderStages::FRAGMENT,
                    ty: w::BindingType::Buffer {
                        ty: w::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let wrap = d.create_sampler(&w::SamplerDescriptor {
            address_mode_u: w::AddressMode::Repeat,
            address_mode_v: w::AddressMode::Repeat,
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            mipmap_filter: w::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let [r, g, b] = linear_color(palette.forest);
        let values = [r, g, b, palette.mix, palette.gain, 0., 0., 0.];
        let color = d.create_buffer_init(&w::util::BufferInitDescriptor {
            label: None,
            usage: w::BufferUsages::UNIFORM,
            contents: bytemuck::cast_slice(&values),
        });
        let slot = |i: usize| w::BindGroupEntry {
            binding: i as u32 + 2,
            resource: w::BindingResource::TextureView(&maps[i]),
        };
        let faces = d.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[
                slot(0),
                slot(1),
                slot(2),
                slot(3),
                w::BindGroupEntry {
                    binding: 8,
                    resource: w::BindingResource::TextureView(&foam),
                },
                w::BindGroupEntry {
                    binding: 6,
                    resource: w::BindingResource::Sampler(&wrap),
                },
                w::BindGroupEntry {
                    binding: 7,
                    resource: color.as_entire_binding(),
                },
            ],
        });
        let pipeline_layout = d.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&base.layout), Some(&layout)],
            immediate_size: 0,
        });
        let make_pipeline = |label, vertex, fragment, topology| {
            d.create_render_pipeline(&w::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: w::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: w::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                multisample: w::MultisampleState {
                    count: base.samples,
                    ..Default::default()
                },
                depth_stencil: Some(w::DepthStencilState {
                    format: w::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(vertex != "live_lake"),
                    depth_compare: Some(w::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                fragment: Some(w::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(w::ColorTargetState {
                        format: base.format,
                        blend: (vertex == "live_lake").then_some(w::BlendState::ALPHA_BLENDING),
                        write_mask: w::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make_pipeline(
            "Authored terrain",
            "grid",
            "authored_land",
            w::PrimitiveTopology::TriangleStrip,
        );
        let canopy = make_pipeline(
            "Authored forest",
            "live_canopy",
            "live_leaves",
            w::PrimitiveTopology::TriangleList,
        );
        let lake = make_pipeline(
            "Authored water",
            "live_lake",
            "live_waves",
            w::PrimitiveTopology::TriangleStrip,
        );
        let tree_cells = ((map.meters() / 32.) as u32).pow(2);
        Some(Self {
            pipeline,
            faces,
            canopy,
            tree_cells,
            lake,
            start: std::time::Instant::now(),
            last_wave: Default::default(),
            water_time: 0.,
        })
    }
    pub(super) fn tick(&mut self) -> bool {
        let now = self.start.elapsed();
        if now.saturating_sub(self.last_wave) < std::time::Duration::from_secs_f32(1. / 30.) {
            return false;
        }
        self.water_time = now.as_secs_f32() * 5.;
        self.last_wave = now;
        true
    }
    pub(super) fn draw_lake(&self, pass: &mut w::RenderPass<'_>, show_water: bool) {
        pass.set_pipeline(&self.lake);
        pass.draw(0..4, 0..1 + u32::from(show_water));
    }
    pub(super) fn draw_canopy(&self, pass: &mut w::RenderPass<'_>) {
        pass.set_pipeline(&self.canopy);
        pass.draw(0..12, 0..self.tree_cells);
    }
    pub(super) fn bind(&self, pass: &mut w::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(1, &self.faces, &[]);
    }
}

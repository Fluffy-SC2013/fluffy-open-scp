//! Fixed daylight for static city shots. Rebuild cascades after scene changes.
//! Reuse the material passes for cutouts (notably tree cards and facade alpha).
use super::{
    presentation::{FullscreenPass, fullscreen},
    *,
};

type Matrix = [f32; 16];
type Vec3 = [f32; 3];
fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(v: Vec3) -> Vec3 {
    let len = dot(v, v).sqrt();
    v.map(|x| x / len)
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub(super) fn frame(m: &Matrix) -> [Vec3; 4] {
    let row = |i: usize| [m[i], m[4 + i], m[8 + i]];
    let [r, u, f] = [0, 1, 3].map(|i| {
        let a = row(i);
        a.map(|x| x / dot(a, a))
    });
    let eye = std::array::from_fn(|k| -m[12] * r[k] - m[13] * u[k] - m[15] * f[k]);
    [r, u, f, eye]
}
fn shadow_matrix(center: Vec3, span: f32, map_size: u32) -> Matrix {
    let f = unit([0.96, 0.24, -0.70]);
    let r = unit(cross(f, [0., 0., 1.]));
    let u = cross(r, f);
    // Align orthographic origin to the light-space texel grid (matching retail
    // 0x0079F043) so sub-texel camera pans never swim rooftop shadow edges.
    let texel = span / map_size.max(1) as f32;
    let snap = |axis: Vec3| {
        let proj = dot(center, axis);
        (proj / texel).floor() * texel
    };
    let origin = [snap(r), snap(u), dot(center, f)];
    let mut m = [0.; 16];
    for (i, axis) in [r, u, f].into_iter().enumerate() {
        let scale = if i == 2 { 1. / 8192. } else { 2. / span };
        for k in 0..3 {
            m[k * 4 + i] = axis[k] * scale;
        }
        m[12 + i] = -origin[i] * scale + if i == 2 { 0.5 } else { 0. };
    }
    m[15] = 1.;
    m
}
/// Daytime film settings. The EGB does not provide the renderer's
/// elapsed weather phases, so sample each sine wave at its midpoint.
#[derive(Clone, Copy)]
pub(super) struct FilmProfile {
    pub(super) sky: [f32; 4],
    density: [f32; 2],
    falloff: [f32; 2],
    pollution_scale: [f32; 2],
    exposure: f32,
}
impl Default for FilmProfile {
    fn default() -> Self {
        Self {
            sky: [2.5, 0.9, 1.6, 0.8],
            density: [0.075, 0.175],
            falloff: [2.5, 1.75],
            pollution_scale: [1., 1.5],
            exposure: 2.5,
        }
    }
}
pub(super) const DAY_PROFILE: crate::ResourceId = crate::ResourceId {
    type_id: 0xb1b104,
    group: 0x40200100,
    instance: 0x2c09938c,
};
impl FilmProfile {
    pub(super) fn read(packs: &[crate::package::Package]) -> Self {
        let id = DAY_PROFILE;
        let Some(doc) = super::lots::Sources(packs)
            .read(id)
            .and_then(|b| crate::properties::PropertyFile::parse(&b).ok())
        else {
            return Self::default();
        };
        let d = Self::default();
        let get = |hash, default| {
            super::saved_units::number(&doc, hash)
                .filter(|n| (0.0..=100.).contains(n))
                .unwrap_or(default)
        };
        Self {
            sky: [
                get(0xc0f4a6d, d.sky[0]),
                get(0xc1acb7b, d.sky[1]) * get(0xc1acb6e, 1.),
                get(0xe8a9a7c, d.sky[2]),
                get(0xe8a9a84, d.sky[3]),
            ],
            density: [get(0xec6ef00, d.density[0]), get(0xec6ef11, d.density[1])],
            falloff: [get(0xec6ef33, d.falloff[0]), get(0xec6ef20, d.falloff[1])],
            pollution_scale: [
                get(0xee05b21, d.pollution_scale[0]),
                get(0xee05b30, d.pollution_scale[1]),
            ],
            exposure: get(0xd673b20, d.exposure),
        }
    }
    fn weather(self, p: f32, phase: [f32; 2]) -> [f32; 4] {
        let lerp = |[a, b]: [f32; 2], f: f32| a + (b - a) * f;
        let density =
            lerp(self.density, 0.5 + 0.5 * phase[0].sin()) * lerp(self.pollution_scale, p);
        [
            density,
            lerp(self.falloff, 0.5 + 0.5 * phase[1].sin()),
            2.5,
            0.001,
        ]
    }
}
#[test]
fn weather_scales_only_the_ground_density() {
    let profile = FilmProfile::default();
    let clear = profile.weather(0., [0.; 2]);
    assert_eq!(clear, [0.125, 2.125, 2.5, 0.001]);
    assert_eq!(profile.weather(1., [0.; 2]), [0.1875, 2.125, 2.5, 0.001]);
}

/// Deferred target. Stock uses RG visibility with alpha tag 2048.
/// The optional bounce path stores RGB and two packed 5-bit factors.
pub fn light_target(device: &Device, width: u32, height: u32) -> TextureView {
    target(device, width, height, TextureFormat::Rgba16Float)
}
pub(super) fn target(
    device: &Device,
    width: u32,
    height: u32,
    format: TextureFormat,
) -> TextureView {
    target_with_usage(device, width, height, format, TextureUsages::empty())
}
pub(super) fn target_with_usage(
    device: &Device,
    width: u32,
    height: u32,
    format: TextureFormat,
    extra: TextureUsages,
) -> TextureView {
    device
        .create_texture(&TextureDescriptor {
            label: Some("deferred lighting"),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | extra,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// The cinematic path keeps highlights in linear FP16 until the SDR resolve.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum DaylightLook {
    #[default]
    Original,
    Cinematic,
    /// Miniature photography with depth-dependent focus and daylight materials.
    TiltShift,
}
impl DaylightLook {
    /// Use for both CityPass and its scene attachment. The examples resolve to sRGB.
    pub fn scene_format(self) -> TextureFormat {
        match self {
            Self::Original => TextureFormat::Rgba8UnormSrgb,
            Self::Cinematic | Self::TiltShift => TextureFormat::Rgba16Float,
        }
    }
}

pub struct Sunlight {
    pub(super) lens: Option<super::tilt_shift::Lens>,
    pub(super) shift_uv: [f32; 2],
    map_overview: bool,
    volumes: Option<super::ao_volume::Volumes>,
    gather: Option<FullscreenPass>,
    reversed: bool,
    profile: FilmProfile,
    pub(super) pass: FullscreenPass,
    uniforms: Buffer,
    matrices: [Matrix; 3],
    pollution: f32,
}
impl Sunlight {
    /// Center the high-resolution cascade on the final camera position.
    /// Call before setting the first perspective camera for the shot.
    pub fn bake(
        device: &Device,
        queue: &Queue,
        city: &CityPass,
        input: &TextureView,
        depth: &TextureView,
        last: &Matrix,
        _sea: f32,
    ) -> Self {
        Self::bake_lit(device, queue, city, input, depth, last, None)
    }
    pub fn bake_lit(
        device: &Device,
        queue: &Queue,
        city: &CityPass,
        input: &TextureView,
        depth: &TextureView,
        last: &Matrix,
        lighting: Option<&TextureView>,
    ) -> Self {
        Self::bake_scene(device, queue, city, input, depth, last, lighting, None)
    }
    /// Supply static inspection geometry to bake per-model directional fields.
    pub fn bake_scene(
        device: &Device,
        queue: &Queue,
        city: &CityPass,
        input: &TextureView,
        depth: &TextureView,
        last: &Matrix,
        lighting: Option<&TextureView>,
        scene: Option<(&Overview, &SavedBuildings, [u32; 2])>,
    ) -> Self {
        Self::bake_scene_with_look(
            device,
            queue,
            city,
            input,
            depth,
            last,
            lighting,
            scene,
            DaylightLook::Original,
        )
    }
    /// Original resolves to the CityPass format. Cinematic and TiltShift resolve
    /// to Rgba8UnormSrgb. Use CityPass::upload_daylight with the same look.
    pub fn bake_scene_with_look(
        device: &Device,
        queue: &Queue,
        city: &CityPass,
        input: &TextureView,
        depth: &TextureView,
        last: &Matrix,
        lighting: Option<&TextureView>,
        scene: Option<(&Overview, &SavedBuildings, [u32; 2])>,
        look: DaylightLook,
    ) -> Self {
        let center = frame(last)[3];
        let miniature = look == DaylightLook::TiltShift;
        let map_size = city.shadow_side;
        let matrices = [
            shadow_matrix(center, 640., map_size),
            shadow_matrix(center, 6000., map_size),
            shadow_matrix(center, 1920., map_size),
        ];
        let size = Extent3d {
            width: map_size,
            height: map_size,
            depth_or_array_layers: 1,
        };
        let make = |format, usage| {
            device
                .create_texture(&TextureDescriptor {
                    label: Some("sun cascade"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let scratch = make(city.format, TextureUsages::RENDER_ATTACHMENT);
        let bake = |m: Matrix| {
            let view = make(
                TextureFormat::Depth32Float,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            );
            let mut draw = m;
            if city.reversed {
                for i in [2, 6, 10, 14] {
                    draw[i] = m[i + 1] - m[i];
                }
            }
            city.set_camera(queue, &draw);
            let mut enc = device.create_command_encoder(&Default::default());
            {
                let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
                    label: Some("static shadow map"),
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: &scratch,
                        resolve_target: None,
                        depth_slice: None,
                        ops: Operations {
                            load: LoadOp::Clear(Color::BLACK),
                            store: StoreOp::Discard,
                        },
                    })],
                    depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                        view: &view,
                        depth_ops: Some(Operations {
                            load: LoadOp::Clear(if city.reversed { 0. } else { 1. }),
                            store: StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                city.draw(&mut pass);
            }
            queue.submit([enc.finish()]);
            view
        };
        let shadows = [bake(matrices[0]), bake(matrices[1])];
        // Only the native miniature path pays for the intermediate map.
        let middle = miniature.then(|| bake(matrices[2]));
        let cinematic = look != DaylightLook::Original;
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("sunlight"),
            source: ShaderSource::Wgsl(
                format!(
                    "const cinematic = {cinematic};\nconst miniature = {miniature};\n{}",
                    concat!(
                        include_str!("sky.wgsl"),
                        include_str!("cinematic.wgsl"),
                        include_str!("sunlight.wgsl"),
                        include_str!("indirect.wgsl"),
                        include_str!("volume.wgsl")
                    )
                )
                .into(),
            ),
        });
        let lens = miniature.then(|| super::tilt_shift::Lens::new(device, input.texture().size()));
        let output = if miniature {
            TextureFormat::Rgba16Float
        } else if cinematic {
            TextureFormat::Rgba8UnormSrgb
        } else {
            city.format
        };
        let pipeline = fullscreen(device, &shader, output, "sun and atmosphere");
        let uniforms = device.create_buffer(&BufferDescriptor {
            label: Some("daylight frame"),
            size: 304,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            compare: Some(if city.reversed {
                CompareFunction::GreaterEqual
            } else {
                CompareFunction::LessEqual
            }),
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let sky = super::sky_table::SkyTable::new(
            device,
            queue,
            city.profile.sky[0] + 10. * city.pollution,
        );
        let [table, filter, ranges] = sky.entries();
        let common = [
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
                resource: uniforms.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 3,
                resource: BindingResource::TextureView(&shadows[0]),
            },
            BindGroupEntry {
                binding: 4,
                resource: BindingResource::TextureView(&shadows[1]),
            },
            BindGroupEntry {
                binding: 5,
                resource: BindingResource::Sampler(&sampler),
            },
            BindGroupEntry {
                binding: 14,
                resource: BindingResource::TextureView(middle.as_ref().unwrap_or(&shadows[1])),
            },
        ];
        let bind = |pipeline: &RenderPipeline, entries: &[BindGroupEntry]| {
            device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries,
            })
        };
        let fallback = light_target(device, 1, 1);
        let volumes = scene
            .filter(|_| lighting.is_some())
            .map(|(view, saved, size)| {
                super::ao_volume::Volumes::new(
                    device, queue, &shader, &uniforms, depth, input, view, saved, size,
                )
            });
        let gather = lighting.map(|_| {
            let pipeline = super::presentation::fullscreen_entry(
                device,
                &shader,
                TextureFormat::Rgba16Float,
                "directional occlusion",
                "gather",
            );
            let mut entries = common.to_vec();
            entries.push(BindGroupEntry {
                binding: 10,
                resource: BindingResource::TextureView(
                    volumes.as_ref().map_or(&fallback, |v| &v.result),
                ),
            });
            let group = bind(&pipeline, &entries);
            FullscreenPass { pipeline, group }
        });

        let mut entries = common.to_vec();
        entries.extend([
            table,
            filter,
            ranges,
            BindGroupEntry {
                binding: 6,
                resource: BindingResource::TextureView(lighting.unwrap_or(&fallback)),
            },
        ]);
        let group = bind(&pipeline, &entries);
        Self {
            lens,
            map_overview: false,
            shift_uv: [0.; 2],
            volumes,
            gather,
            pass: FullscreenPass { pipeline, group },
            uniforms,
            matrices,
            reversed: city.reversed,
            profile: city.profile,
            pollution: city.pollution,
        }
    }
    /// Keep the tilt-shift palette but show the entire map in focus, without
    /// aerial haze. Set before gathering and encoding the frame.
    pub fn set_map_overview(&mut self, enabled: bool) {
        self.map_overview = enabled && self.lens.is_some();
    }
    pub fn encode(
        &self,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        output: &TextureView,
        camera: &Matrix,
        near: f32,
        far: f32,
    ) {
        self.update(queue, camera, near, far);
        if let Some(lens) = &self.lens {
            self.pass.encode(encoder, &lens.scene);
            if self.map_overview {
                lens.overview.encode(encoder, output);
            } else {
                lens.resolve(encoder, output);
            }
        } else {
            self.pass.encode(encoder, output);
        }
    }
    /// Gather from the opaque prepass, then redraw with the same camera.
    pub fn gather(
        &self,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        output: &TextureView,
        camera: &Matrix,
        near: f32,
        far: f32,
    ) {
        self.gather_stages(queue, encoder, output, camera, near, far, None)
    }
    pub(super) fn gather_stages(
        &self,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        output: &TextureView,
        camera: &Matrix,
        near: f32,
        far: f32,
        timing: Option<(&QuerySet, u32)>,
    ) {
        self.update(queue, camera, near, far);
        if let Some(v) = &self.volumes {
            v.encode(encoder);
        }
        if let Some((q, i)) = timing {
            encoder.write_timestamp(q, i);
        }
        self.gather
            .as_ref()
            .expect("bake_lit requires lighting target")
            .encode(encoder, output)
    }
    fn update(&self, queue: &Queue, camera: &Matrix, near: f32, far: f32) {
        let mut data = [0f32; 76];
        for (i, axis) in frame(camera).into_iter().enumerate() {
            data[i * 4..i * 4 + 3].copy_from_slice(&axis);
        }
        data[3] = if self.map_overview { 1. } else { 0. };
        data[7] = self.shift_uv[0];
        data[11] = self.shift_uv[1];
        // eye.w selects lightScalar.g rather than experimental RGBA bounce.
        data[15] = if self.volumes.as_ref().is_some_and(|v| v.stock) {
            1.
        } else {
            0.
        };
        data[16..32].copy_from_slice(&self.matrices[0]);
        data[32..48].copy_from_slice(&self.matrices[1]);
        data[48..52].copy_from_slice(&[
            if self.reversed { -1. / near } else { 1. / near },
            1. / far,
            self.profile.exposure,
            self.pollution,
        ]);
        data[52..56].copy_from_slice(&self.profile.sky);
        data[56..60].copy_from_slice(&self.profile.weather(self.pollution, [0.; 2]));
        data[60..76].copy_from_slice(&self.matrices[2]);
        queue.write_buffer(&self.uniforms, 0, bytemuck::cast_slice(&data));
    }
}
#[test]
fn recovers_camera_and_centers_sun() {
    let eye = [806., -291., -800.];
    let m = PerspectiveCamera {
        eye,
        target: [858., -349., -786.],
        vertical_fov_degrees: 48.,
        roll_degrees: 15.,
    }
    .matrix(16. / 9., 1., 50000.)
    .unwrap();
    let axes = frame(&m);
    for i in 0..3 {
        assert!((axes[3][i] - eye[i]).abs() < 0.001);
    }
    let s = shadow_matrix(eye, 640., 4096);
    let texel_ndc = 2. / 4096.;
    for i in 0..3 {
        let center = dot([s[i], s[4 + i], s[8 + i]], eye) + s[12 + i];
        if i == 2 {
            assert!((center - 0.5).abs() < 1e-5);
        } else {
            assert!(center >= -1e-5 && center <= texel_ndc + 1e-5);
        }
    }
}

#[test]
fn shadow_matrix_snaps_to_texel_grid_on_subtexel_pan() {
    let f = unit([0.96, 0.24, -0.70]);
    let r = unit(cross(f, [0., 0., 1.]));
    let u = cross(r, f);
    let texel = 640. / 4096.;
    let base = [100., -200., -500.];
    let p_r = (dot(base, r) / texel).floor() * texel;
    let p_u = (dot(base, u) / texel).floor() * texel;
    let p_f = dot(base, f);
    let aligned = std::array::from_fn(|k| {
        r[k] * (p_r + 0.2 * texel) + u[k] * (p_u + 0.2 * texel) + f[k] * p_f
    });
    let shifted_small = std::array::from_fn(|k| aligned[k] + r[k] * (0.4 * texel));
    let shifted_step = std::array::from_fn(|k| aligned[k] + r[k] * texel);
    let a = shadow_matrix(aligned, 640., 4096);
    let b = shadow_matrix(shifted_small, 640., 4096);
    let c = shadow_matrix(shifted_step, 640., 4096);
    assert_eq!(a[12], b[12]);
    assert_eq!(a[13], b[13]);
    assert!(((a[12] - c[12]) - 2. / 4096.).abs() < 1e-6);
}

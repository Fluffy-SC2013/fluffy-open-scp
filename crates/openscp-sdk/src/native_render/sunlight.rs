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
fn frame(m: &Matrix) -> [Vec3; 4] {
    let row = |i: usize| [m[i], m[4 + i], m[8 + i]];
    let [r, u, f] = [0, 1, 3].map(|i| {
        let a = row(i);
        a.map(|x| x / dot(a, a))
    });
    let eye = std::array::from_fn(|k| -m[12] * r[k] - m[13] * u[k] - m[15] * f[k]);
    [r, u, f, eye]
}
fn shadow_matrix(center: Vec3, span: f32) -> Matrix {
    let f = unit([0.96, 0.24, -0.70]);
    let r = unit(cross(f, [0., 0., 1.]));
    let u = cross(r, f);
    let mut m = [0.; 16];
    for (i, axis) in [r, u, f].into_iter().enumerate() {
        let scale = if i == 2 { 1. / 8192. } else { 2. / span };
        for k in 0..3 {
            m[k * 4 + i] = axis[k] * scale;
        }
        m[12 + i] = -dot(center, axis) * scale + if i == 2 { 0.5 } else { 0. };
    }
    m[15] = 1.;
    m
}
pub struct Sunlight {
    pass: FullscreenPass,
    uniforms: Buffer,
    matrices: [Matrix; 2],
    pollution: f32,
    sea: f32,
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
        sea: f32,
    ) -> Self {
        let center = frame(last)[3];
        let matrices = [shadow_matrix(center, 640.), shadow_matrix(center, 6000.)];
        let size = Extent3d {
            width: 4096.min(device.limits().max_texture_dimension_2d),
            height: 4096.min(device.limits().max_texture_dimension_2d),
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
        let shadows = matrices.map(|m| {
            let view = make(
                TextureFormat::Depth32Float,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            );
            city.set_camera(queue, &m);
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
                            load: LoadOp::Clear(1.),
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
        });
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("sunlight"),
            source: ShaderSource::Wgsl(
                concat!(include_str!("sky.wgsl"), include_str!("sunlight.wgsl")).into(),
            ),
        });
        let pipeline = fullscreen(device, &shader, city.format, "sun and atmosphere");
        let uniforms = device.create_buffer(&BufferDescriptor {
            label: Some("daylight frame"),
            size: 208,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            compare: Some(CompareFunction::LessEqual),
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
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
            ],
        });
        Self {
            pass: FullscreenPass { pipeline, group },
            uniforms,
            matrices,
            sea,
            pollution: city.pollution,
        }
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
        let mut data = [0f32; 52];
        for (i, axis) in frame(camera).into_iter().enumerate() {
            data[i * 4..i * 4 + 3].copy_from_slice(&axis);
        }
        data[16..32].copy_from_slice(&self.matrices[0]);
        data[32..48].copy_from_slice(&self.matrices[1]);
        data[48..52].copy_from_slice(&[1. / near, 1. / far, self.sea, self.pollution]);
        queue.write_buffer(&self.uniforms, 0, bytemuck::cast_slice(&data));
        self.pass.encode(encoder, output)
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
    let s = shadow_matrix(eye, 640.);
    for i in 0..3 {
        let center = dot([s[i], s[4 + i], s[8 + i]], eye) + s[12 + i];
        assert!((center - if i == 2 { 0.5 } else { 0. }).abs() < 1e-5);
    }
}

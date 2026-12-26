//! Regional water plane. Reuse the land triangulation to interpolate
//! the bed under each wet triangle and let the depth test clip the shoreline.
use super::*;
use wgpu::util::DeviceExt;
pub(super) struct Water {
    pipeline: RenderPipeline,
    group: BindGroup,
    bed: Buffer,
    pub(super) level: Buffer,
    foam: Texture,
    count: u32,
}
fn wet(grid: &[[f32; 3]], sea: f32) -> Vec<[f32; 3]> {
    let n = grid.len().isqrt();
    let mut out = Vec::new();
    if n < 2 || n * n != grid.len() || grid[0][0] >= grid[1][0] || grid[0][1] >= grid[n][1] {
        return out;
    }
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            let i = y * n + x;
            for ids in [[i, i + 1, i + n], [i + 1, i + 1 + n, i + n]] {
                if ids.iter().any(|&j| grid[j][2] < sea) {
                    out.extend(ids.map(|j| grid[j]))
                }
            }
        }
    }
    out
}
impl Water {
    pub(super) fn tune(&self, queue: &Queue, mat: &TerrainMaterial) {
        let size = self.foam.size();
        let empty;
        let pixels = match mat.foam.as_deref() {
            Some(data) => data,
            None => {
                empty = vec![0; 256 * 256 * 4];
                &empty
            }
        };
        queue.write_texture(
            self.foam.as_image_copy(),
            pixels,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(1024),
                rows_per_image: None,
            },
            size,
        );
        let params = mat.water.as_ref();
        let power = params.and_then(|p| p.specular_power).unwrap_or(500.);
        let scale = params.and_then(|p| p.specular_scale).unwrap_or(11.);
        queue.write_buffer(&self.level, 4, bytemuck::cast_slice(&[power, scale]));
    }
    pub(super) fn new(
        city: &CityPass,
        device: &Device,
        queue: &Queue,
        sea: f32,
        saved: &SavedBuildings,
        sky: Option<&super::sky_table::SkyTable>,
    ) -> Result<Option<Self>, &'static str> {
        let points = wet(&city.resident.terrain, sea);
        if points.is_empty() {
            return Ok(None);
        }
        if points.len() as u64 * 12 > device.limits().max_buffer_size {
            return Err("water mesh budget");
        }
        let buffer = |contents: &[u8]| {
            device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("water"),
                contents,
                usage: BufferUsages::VERTEX,
            })
        };
        let pipeline =
            CityPass::make_pipeline(device, city.format, "water", city.reversed, city.miniature);
        let foam = device.create_texture(&TextureDescriptor {
            label: Some("beach_foam"),
            size: Extent3d {
                width: 256,
                height: 256,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8UnormSrgb,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = foam.create_view(&Default::default());
        let sampler = device.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let profile = [
            saved.profile.sky[0],
            saved.profile.sky[1],
            saved.air_pollution,
            0.,
        ];
        let atmosphere = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("water sky"),
            contents: bytemuck::bytes_of(&profile),
            usage: BufferUsages::UNIFORM,
        });
        let fallback;
        let sky = match sky {
            Some(s) => s,
            None => {
                fallback =
                    super::sky_table::SkyTable::new(device, queue, profile[0] + 10. * profile[2]);
                &fallback
            }
        };
        let mut entries = vec![
            BindGroupEntry {
                binding: 0,
                resource: city.camera.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(&view),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::Sampler(&sampler),
            },
            BindGroupEntry {
                binding: 3,
                resource: atmosphere.as_entire_binding(),
            },
        ];
        entries.extend(sky.entries());
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("water"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        Ok(Some(Self {
            foam,
            pipeline,
            group,
            bed: buffer(bytemuck::cast_slice(&points)),
            level: device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("regional sea level and highlights"),
                contents: bytemuck::cast_slice(&[[sea, 500., 11., 0.]; 4]),
                usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            }),
            count: points.len() as u32,
        }))
    }
}
impl CityPass {
    pub(super) fn draw_water(&self, pass: &mut RenderPass<'_>) {
        if let Some(w) = self.daylight.as_ref().and_then(|d| d.water.as_ref()) {
            pass.set_pipeline(&w.pipeline);
            pass.set_bind_group(0, &w.group, &[]);
            pass.set_vertex_buffer(0, w.bed.slice(..));
            pass.set_vertex_buffer(1, w.level.slice(..));
            pass.draw(0..w.count, 0..1);
        }
    }
}
#[test]
fn only_wet_triangles_retain_bed_elevations() {
    let grid = [[0., 0., -2.], [8., 0., 1.], [0., 8., 1.], [8., 8., 3.]];
    assert!(wet(&grid, -2.).is_empty());
    assert_eq!(wet(&grid, 0.), grid[..3]);
    assert_eq!(wet(&grid, 2.).len(), 6);
}

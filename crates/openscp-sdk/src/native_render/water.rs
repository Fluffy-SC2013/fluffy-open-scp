//! Regional water plane. Reuse the land triangulation to interpolate
//! the bed under each wet triangle and let the depth test clip the shoreline.
use super::*;
use wgpu::util::DeviceExt;
pub(super) struct Water {
    pipeline: RenderPipeline,
    group: BindGroup,
    bed: Buffer,
    level: Buffer,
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
        let params = mat.water.as_ref();
        let power = params.and_then(|p| p.specular_power).unwrap_or(500.);
        let scale = params.and_then(|p| p.specular_scale).unwrap_or(11.);
        queue.write_buffer(&self.level, 4, bytemuck::cast_slice(&[power, scale]));
    }
    pub(super) fn new(
        city: &CityPass,
        device: &Device,
        sea: f32,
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
        let (pipeline, group) =
            CityPass::geometry_pipeline(device, &city.camera, city.format, "water", city.reversed);
        Ok(Some(Self {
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

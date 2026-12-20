//! Density preview following map-fields.ts and map-vegetation.ts. The ED
//! channel describes coverage, not a serialized list of individual trees.
use super::{
    LotLayer, RoadLayer, TerrainMaterial,
    lot_props::{TREES, model},
    lots::Sources,
};
use crate::package::Package;

fn random(x: i32, y: i32, salt: u32) -> f32 {
    let h = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263) ^ salt;
    let h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) >> 8) as f32 / 16777216.
}
impl LotLayer {
    /// Populate after clipping roads and lots on the full 8 km inspection grid.
    pub fn add_forest(
        &mut self,
        packs: &[Package],
        mat: &TerrainMaterial,
        grid: &[[f32; 3]],
        sea: f32,
        roads: Option<&RoadLayer>,
    ) -> Result<usize, &'static str> {
        if !mat.has_eco() {
            return Ok(0);
        }
        let n = 1024;
        if grid.len() != n * n
            || grid[0][..2] != [-4096., -4096.]
            || grid[n * n - 1][..2] != [4088., 4088.]
        {
            return Err("expected native 8 km grid");
        }
        let mut occupied = vec![false; n * n];
        let mut mark = |t: [[f32; 5]; 3]| {
            let range = |k: usize| {
                let v = t.map(|p| ((p[k] + 4096.) / 8.) as usize);
                v.into_iter().min().unwrap().saturating_sub(1)
                    ..=v.into_iter().max().unwrap().saturating_add(1).min(n - 1)
            };
            for y in range(1) {
                for x in range(0) {
                    occupied[y * n + x] = true;
                }
            }
        };
        for b in &self.batches {
            for t in b.indices.chunks_exact(3) {
                mark([0, 1, 2].map(|i| b.vertices[t[i] as usize]))
            }
        }
        if let Some(roads) = roads {
            for t in roads.ground_triangles() {
                mark(t)
            }
        }
        let mut groups = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        for y in -128..128 {
            for x in -128..128 {
                let r = |k| random(x, y, k);
                let wx = x as f32 * 32. + 4. + 24. * r(1);
                let wy = y as f32 * 32. + 4. + 24. * r(2);
                let field = |v: f32| ((v + 16384.) / 16.) as usize;
                let density = mat.eco[4 * (field(wx) + 2048 * field(wy)) + 1];
                if r(3) >= density as f32 / 255. {
                    continue;
                }
                let u = (wx + 4096.) / 8.;
                let v = (wy + 4096.) / 8.;
                if u >= 1023. || v >= 1023. {
                    continue;
                }
                let i = v as usize * n + u as usize;
                if occupied[i] {
                    continue;
                }
                let (a, b, c, u, v) = if u.fract() + v.fract() <= 1. {
                    (i, i + 1, i + n, u.fract(), v.fract())
                } else {
                    (i + n + 1, i + n, i + 1, 1. - u.fract(), 1. - v.fract())
                };
                let z = grid[a][2];
                let dx = grid[b][2] - z;
                let dy = grid[c][2] - z;
                let z = z + dx * u + dy * v;
                if z <= sea + 3. || dx.hypot(dy) > 8. * 0.65 {
                    continue;
                }
                let s = 0.2 + 0.1 * r(9);
                let (sin, cos) = (r(8) * std::f32::consts::TAU).sin_cos();
                groups[(r(7) * 4.) as usize].push([
                    cos * s,
                    sin * s,
                    0.,
                    0.,
                    -sin * s,
                    cos * s,
                    0.,
                    0.,
                    0.,
                    0.,
                    s,
                    0.,
                    wx,
                    wy,
                    z,
                    1.,
                ]);
            }
        }
        let mut count = 0;
        for (id, transforms) in TREES.into_iter().zip(groups) {
            if !transforms.is_empty()
                && let Some(b) = model(&Sources(packs), id)
            {
                count += transforms.len();
                self.props.push((b, transforms));
            }
        }
        self.prop_count += count;
        Ok(count)
    }
}

//! cTerrainForest2::Init / BuildImpostorBuffers and region ED. The ED
//! channel describes coverage, not a serialized list of individual trees.
use super::{
    LotLayer, RoadLayer, TerrainMaterial,
    lot_props::{TREES, model},
    lots::Sources,
};
use crate::package::Package;

use crate::properties::{PropertyFile, Value};
// map_panel::region_3d and sc_map::authored_environment::Biome::tree_model_ids.
// The regional property takes precedence even for a familiar diffuse cubemap.
pub(super) fn tree_models(props: &PropertyFile, cube: u32) -> Vec<u32> {
    let ids: Vec<_> = props
        .get(0x10189300)
        .and_then(|p| p.array())
        .into_iter()
        .flatten()
        .filter_map(|v| match v {
            Value::Key(k) if k.instance != 0 => Some(k.instance),
            _ => None,
        })
        .take(4)
        .collect();
    if !ids.is_empty() {
        return ids;
    }
    match cube {
        0x4071e8af => [0x395bdbf2, 0xabad48b2, 0xbf980da1, 0xe2c395b1],
        0x511f7359 => [0xef33fbce, 0x4c6fddfb, 0x5043649c, 0xcb7a59c9],
        _ => TREES,
    }
    .to_vec()
}

// Swarm::cHaltonSequence3::set. Recompute digits to avoid accumulated drift.
fn radical(mut n: u32, base: u32) -> f32 {
    let inv = 1. / base as f32;
    let mut f = inv;
    let mut x = 0.;
    while n != 0 {
        x += (n % base) as f32 * f;
        n /= base;
        f *= inv;
    }
    x
}
const SAMPLES: u32 = 20000;
fn candidate(index: u32) -> [f32; 3] {
    let n = 0xd6f8 + index;
    [radical(n, 2), radical(n, 3), radical(n, 5)]
}
// treeParticleStandardTransformVS: alpha is the packed sample index,
// and the fractional part of the type encodes size variation.
fn tree_scale(density: u8, rank: u8, variation: f32) -> Option<f32> {
    if density <= rank {
        return None;
    }
    let size = (density - rank) as f32 / 255.;
    Some(0.3 + (0.9 - 0.3) * size + variation * 0.05)
}
#[test]
fn density_threshold_and_scale() {
    assert_eq!(tree_scale(20, 20, 0.8), None);
    assert!((tree_scale(255, 0, 0.5).unwrap() - 0.925).abs() < 1e-6);
    assert!(tree_scale(21, 20, 0.).unwrap() < 0.31);
}
impl LotLayer {
    /// Populate after clipping roads and lots on the native inspection grid.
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
        let n = grid.len().isqrt();
        let half = n as f32 * 4.;
        if !matches!(n, crate::visual::city::STOCK_GROUND_SIDE | 1024)
            || grid.len() != n * n
            || grid[0][..2] != [-half; 2]
            || grid[n * n - 1][..2] != [half - 8.; 2]
        {
            return Err("expected native stock or authored grid");
        }
        let field_side = mat.eco_side();
        if field_side < n / 2 {
            return Err("regional field smaller than forest");
        }
        let mut occupied = vec![false; n * n];
        let mut mark = |t: [[f32; 5]; 3]| {
            let range = |k: usize| {
                let v = t.map(|p| ((p[k] + half) / 8.) as usize);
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
        let mut groups = vec![Vec::new(); mat.tree_models.len()];
        if groups.is_empty() {
            return Ok(0);
        }
        // DrawLayer repeats the same unit-square buffer on 2048 m tiles.
        let tiles = n / 256;
        for index in 0..SAMPLES {
            let [x, y, kind] = candidate(index);
            let species = kind * groups.len() as f32;
            let rank = ((index as f32 / SAMPLES as f32) * 255.) as u8;
            for tile in 0..tiles * tiles {
                let wx = (x + (tile % tiles) as f32 - tiles as f32 * 0.5) * 2048.;
                let wy = (y + (tile / tiles) as f32 - tiles as f32 * 0.5) * 2048.;
                let field = |v: f32| ((v + field_side as f32 * 8.) / 16.) as usize;
                let density = mat.eco[4 * (field(wx) + field_side * field(wy)) + 1];
                let Some(s) = tree_scale(density, rank, species.fract()) else {
                    continue;
                };
                let u = (wx + half) / 8.;
                let v = (wy + half) / 8.;
                if u >= (n - 1) as f32 || v >= (n - 1) as f32 {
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
                // Normal.xy magnitude from the local height gradient.
                let slope = dx.hypot(dy);
                if z < sea + 1.4 || slope / slope.hypot(8.) >= 0.65 {
                    continue;
                }
                let (sin, cos) = (kind * std::f32::consts::TAU).sin_cos();
                groups[species as usize].push([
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
        for (id, transforms) in mat.tree_models.iter().copied().zip(groups) {
            if !transforms.is_empty()
                && let Some(b) = model(&Sources(packs), id)
            {
                count += transforms.len();
                self.props.push((b, transforms, true));
            }
        }
        self.prop_count += count;
        Ok(count)
    }
}

#[test]
fn forest_sequence_and_biomes() {
    assert_eq!(radical(5, 2), 0.625);
    assert_eq!(
        candidate(0)[0],
        (0xd6f8u32.reverse_bits() as f32) / 4294967296.
    );
    assert_eq!(
        tree_models(&PropertyFile::default(), 0x4071e8af)[0],
        0x395bdbf2
    );
    assert_ne!(tree_models(&PropertyFile::default(), 0x511f7359), TREES);
}

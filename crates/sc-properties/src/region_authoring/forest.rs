use super::{CoastalRegion, ECO_SIDE, HIGHWAY_X, SEA};
use crate::region_map::SHARED_ED_GRID;
use std::collections::HashMap;

pub(super) const FOREST: u32 = 0x1d52be3e;
const FIELD: usize = 2048;
const START: usize = (FIELD - ECO_SIDE) / 2;

pub(super) struct Forest {
    pub city: Vec<i32>,
    pub tiles: HashMap<u32, Vec<u8>>,
}

impl Forest {
    pub fn new(seed: u32, region: &CoastalRegion) -> Result<Self, String> {
        let mut field = vec![0u8; FIELD * FIELD];
        let mut city = Vec::with_capacity(ECO_SIDE * ECO_SIDE);
        for (index, &height) in region.ground.iter().enumerate() {
            let x = index % ECO_SIDE;
            let y = index / ECO_SIDE;
            let wx = x as i32 * 16 + 8 - 4096;
            let offset = (START + y) * FIELD + START + x;
            // Beach tree line from the stock terrain shader. Reserve the
            // authored highway and parallel R2 rail corridor in city space.
            let allowed = height as f32 > (SEA as f32 + 1024.0 + 1.4) * 32.0
                && (wx - HIGHWAY_X).abs() > 24
                && (wx - (HIGHWAY_X + 64)).abs() > 16;
            let density = if allowed {
                let wy = y as i32 * 16 + 8 - 4096;
                let (x, y) = (f64::from(wx), f64::from(wy));
                let woodland = super::perlin(seed ^ 0x464f5245, x / 720.0, y / 720.0);
                let edge = super::perlin(seed ^ 0x53544544, x / 160.0, y / 160.0);
                (255.0 * super::smooth(((woodland + 0.35 * edge + 0.10) / 0.8).clamp(0.0, 1.0)))
                    .round() as u8
            } else {
                0
            };
            field[offset] = density;
            city.push((i32::from(density) * 257).min(65534));
        }
        if !city.iter().any(|&v| v > 0) {
            return Err("No forest in the playable land area".into());
        }
        let mut tiles = HashMap::new();
        let mut width = FIELD;
        for mip in 0..5 {
            for (y, row) in SHARED_ED_GRID.iter().take(width / 128).enumerate() {
                for (x, &base) in row.iter().take(width / 128).enumerate() {
                    let mut tile = Vec::with_capacity(128 * 128);
                    for py in y * 128..(y + 1) * 128 {
                        let start = py * width + x * 128;
                        tile.extend_from_slice(&field[start..start + 128]);
                    }
                    tiles.insert(base ^ mip, tile);
                }
            }
            if mip < 4 {
                let half = width / 2;
                field = (0..half * half)
                    .map(|i| {
                        let p = (i / half * width + i % half) * 2;
                        ([p, p + 1, p + width, p + width + 1]
                            .into_iter()
                            .map(|j| u16::from(field[j]))
                            .sum::<u16>()
                            / 4) as u8
                    })
                    .collect();
                width = half;
            }
        }
        Ok(Self { city, tiles })
    }
}

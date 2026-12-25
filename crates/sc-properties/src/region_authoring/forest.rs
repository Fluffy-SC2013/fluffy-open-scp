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
    /// `width`/`height` are the city height-field extents in 8 m samples; the
    /// 16 m eco grid is their quarter, centred in the shared region field.
    pub fn new(seed: u32, region: &CoastalRegion, width: usize, height: usize) -> Result<Self, String> {
        // `width`/`height` count 8 m samples; the eco grid is 16 m.
        let eco_w = width / 2;
        let eco_h = height / 2;
        if eco_w == 0 || eco_h == 0 || region.ground.len() != eco_w * eco_h {
            return Err("Forest grid does not match the city extents".into());
        }
        let mut field = vec![0u8; FIELD * FIELD];
        let mut city = Vec::with_capacity(eco_w * eco_h);
        let (start_x, start_y) = ((FIELD - eco_w) / 2, (FIELD - eco_h) / 2);
        for (index, &ground) in region.ground.iter().enumerate() {
            let x = index % eco_w;
            let y = index / eco_w;
            let wx = x as i32 * 16 + 8 - (width as i32 * 4);
            let offset = (start_y + y) * FIELD + start_x + x;
            // Beach tree line from the stock terrain shader. Reserve the
            // authored highway and parallel R2 rail corridor in city space.
            let allowed = ground as f32 > (SEA as f32 + 1024.0 + 1.4) * 32.0
                && (wx - HIGHWAY_X).abs() > 24
                && (wx - (HIGHWAY_X + 64)).abs() > 16;
            let density = if allowed {
                let wy = y as i32 * 16 + 8 - (height as i32 * 4);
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

//! Deterministic editor generators and World Machine-style geomorphological masks.
//! No game resources or global random state.
use crate::terrain::Terrain;
use serde::{Deserialize, Serialize};
pub mod landform;

pub const ALGORITHMS: [&str; 7] = [
    "value",
    "perlin",
    "fbm",
    "ridged",
    "cellular",
    "eroded",
    "coastal_eroded",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NoiseSettings {
    pub algorithm: String,
    pub octaves: u32,
    pub persistence: f64,
    pub lacunarity: f64,
    pub warp: f64,
    pub offset: f64,
}
impl Default for NoiseSettings {
    fn default() -> Self {
        Self {
            algorithm: "fbm".into(),
            octaves: 5,
            persistence: 0.5,
            lacunarity: 2.,
            warp: 0.,
            offset: 0.,
        }
    }
}
impl NoiseSettings {
    pub fn validate(&self) -> Result<(), String> {
        if !ALGORITHMS.contains(&self.algorithm.as_str())
            || !(1..=8).contains(&self.octaves)
            || ![self.persistence, self.lacunarity, self.warp, self.offset]
                .into_iter()
                .all(f64::is_finite)
            || !(0.0..=1.).contains(&self.persistence)
            || !(1.0..=4.).contains(&self.lacunarity)
            || !(0.0..=2.).contains(&self.warp)
            || !(-1.0..=1.).contains(&self.offset)
        {
            return Err("mapEditor.invalidGenerator".into());
        }
        Ok(())
    }
}

fn hash(seed: u32, x: i32, y: i32) -> f64 {
    let n = (x as u32).wrapping_mul(668265263) ^ (y as u32).wrapping_mul(1442695041) ^ seed;
    let n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    f64::from(n ^ (n >> 16)) / f64::from(u32::MAX)
}
fn smooth(t: f64) -> f64 {
    t * t * t * (t * (t * 6. - 15.) + 10.)
}
fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    if (edge1 - edge0).abs() < 1e-12 {
        return if x >= edge1 { 1. } else { 0. };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
fn value(seed: u32, x: f64, y: f64) -> f64 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (
        smooth(x.fract().rem_euclid(1.)),
        smooth(y.fract().rem_euclid(1.)),
    );
    mix(
        mix(hash(seed, ix, iy), hash(seed, ix + 1, iy), u),
        mix(hash(seed, ix, iy + 1), hash(seed, ix + 1, iy + 1), u),
        v,
    )
}
fn perlin(seed: u32, x: f64, y: f64) -> f64 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let gradient = |dx: i32, dy: i32| {
        let angle = hash(seed, ix + dx, iy + dy) * std::f64::consts::TAU;
        angle.cos() * (fx - f64::from(dx)) + angle.sin() * (fy - f64::from(dy))
    };
    (0.5 + mix(
        mix(gradient(0, 0), gradient(1, 0), smooth(fx)),
        mix(gradient(0, 1), gradient(1, 1), smooth(fx)),
        smooth(fy),
    ) * 0.7071067811865476)
        .clamp(0., 1.)
}
fn cellular(seed: u32, x: f64, y: f64) -> f64 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let mut nearest = 2f64;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let cx = ix + dx;
            let cy = iy + dy;
            let px = f64::from(cx) + hash(seed, cx, cy);
            let py = f64::from(cy) + hash(seed ^ 0x93a1c7ef, cx, cy);
            nearest = nearest.min((x - px).hypot(y - py));
        }
    }
    (1. - nearest / 1.4142135623730951).clamp(0., 1.)
}

/// Musgrave heterogeneous ridged multifractal: damps high-frequency octaves in
/// low basins so valleys stay broad and buildable while mountain ridges stay sharp.
fn heterogeneous_ridged(settings: &NoiseSettings, seed: u32, x: f64, y: f64, max_octaves: u32) -> f64 {
    let octaves = settings.octaves.min(max_octaves).max(1);
    let (mut sum, mut weight, mut amplitude, mut frequency) = (0., 0., 1., 1.);
    let mut prev = 1.0f64;
    for octave in 0..octaves {
        let s = seed.wrapping_add(octave.wrapping_mul(0x9e3779b9));
        let raw = perlin(s, x * frequency, y * frequency);
        let mut ridge = 1. - (raw * 2. - 1.).abs();
        ridge *= ridge;
        let damped = ridge * prev;
        prev = (damped * 1.85).clamp(0.16, 1.0);
        sum += damped * amplitude;
        weight += amplitude * 0.68;
        amplitude *= settings.persistence;
        frequency *= settings.lacunarity;
    }
    let foothills = perlin(seed ^ 0x6c8e9cf5, x * 0.45 + 7.1, y * 0.45 - 4.3);
    (0.76 * (sum / weight.max(1e-6)) + 0.24 * foothills).clamp(0., 1.)
}

/// Macro bay + meandering river-estuary mask (`Load water mask` -> `Merge water & terrain`).
fn merge_water_and_terrain(seed: u32, u: f64, v: f64, mountain: f64) -> f64 {
    let theta = hash(seed ^ 0x41c64e6d, 3, 7) * std::f64::consts::TAU;
    let (du, dv) = (u - 0.5, v - 0.5);
    let along = du * theta.cos() - dv * theta.sin();
    let inland = du * theta.sin() + dv * theta.cos();

    let coast_warp = (perlin(seed ^ 0x10293847, u * 2.2 + 3.1, v * 2.2 - 2.4) * 2. - 1.) * 0.14;
    let bay_indent = 0.17 * (-(along / 0.27).powi(2)).exp();
    let shore = -0.16 + coast_warp + bay_indent;

    let meander = (perlin(seed ^ 0x55aa33cc, inland * 2.8 + 7.5, 1.3) * 2. - 1.) * 0.13
        + (perlin(seed ^ 0x2f6e2b11, inland * 6.0 - 2.1, 4.7) * 2. - 1.) * 0.04;
    let river_half_width = (0.042 - 0.022 * (inland - shore).max(0.)).clamp(0.014, 0.046);
    let river_dist = (along - meander).abs();
    let river_profile = (1. - (river_dist / (river_half_width * 3.0)).clamp(0., 1.)).powi(2);
    let river_reach = smoothstep(shore - 0.06, shore + 0.24, inland)
        * (1. - smoothstep(0.36, 0.52, inland));
    let river_cut = river_profile * river_reach;

    let land = smoothstep(shore - 0.15, shore + 0.20, inland);
    let upland = smoothstep(shore + 0.06, shore + 0.44, inland);
    let seabed = 0.10 + 0.24 * smoothstep(shore - 0.45, shore, inland);
    let coastal_plain = 0.48 + 0.07 * perlin(seed ^ 0x7711aa33, u * 3.4, v * 3.4);
    let highland = coastal_plain + upland * (0.48 * mountain + 0.06);
    let merged = mix(seabed, highland, land);
    let channel_floor = 0.30 + 0.12 * smoothstep(shore, shore + 0.42, inland);
    mix(merged, channel_floor, (river_cut * 0.85).clamp(0., 0.85)).clamp(0., 1.)
}

pub fn sample(settings: &NoiseSettings, seed: u32, mut x: f64, mut y: f64) -> f64 {
    if settings.warp > 0. {
        let dx = (value(seed ^ 0x5ad42a1, x + 13.2, y - 9.7) - 0.5) * settings.warp;
        let dy = (value(seed ^ 0x7e35b13, x - 5.4, y + 17.8) - 0.5) * settings.warp;
        x += dx;
        y += dy;
    }
    match settings.algorithm.as_str() {
        "value" => value(seed, x, y),
        "perlin" => perlin(seed, x, y),
        "cellular" => cellular(seed, x, y),
        "eroded" | "coastal_eroded" => heterogeneous_ridged(settings, seed, x, y, settings.octaves),
        _ => {
            let (mut sum, mut weight, mut amplitude, mut frequency) = (0., 0., 1., 1.);
            for octave in 0..settings.octaves {
                let mut n = perlin(
                    seed.wrapping_add(octave.wrapping_mul(0x9e3779b9)),
                    x * frequency,
                    y * frequency,
                );
                if settings.algorithm == "ridged" {
                    n = 1. - (n * 2. - 1.).abs();
                }
                sum += n * amplitude;
                weight += amplitude;
                amplitude *= settings.persistence;
                frequency *= settings.lacunarity;
            }
            sum / weight
        }
    }
}

fn catmull_rom(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let v = 0.5
        * ((2. * p1)
            + (-p0 + p2) * t
            + (2. * p0 - 5. * p1 + 4. * p2 - p3) * t * t
            + (-p0 + 3. * p1 - 3. * p2 + p3) * t * t * t);
    v.clamp(p1.min(p2), p1.max(p2))
}

fn upsample_monotone(grid: &[f64], src: usize, dst: usize) -> Vec<f64> {
    if src == dst {
        return grid.to_vec();
    }
    let at = |x: isize, y: isize| {
        let cx = x.clamp(0, src as isize - 1) as usize;
        let cy = y.clamp(0, src as isize - 1) as usize;
        grid[cy * src + cx]
    };
    let mut out = vec![0.0; dst * dst];
    let scale = src as f64 / dst as f64;
    for y in 0..dst {
        let gy = (y as f64 + 0.5) * scale - 0.5;
        let iy = gy.floor() as isize;
        let ty = gy - iy as f64;
        for x in 0..dst {
            let gx = (x as f64 + 0.5) * scale - 0.5;
            let ix = gx.floor() as isize;
            let tx = gx - ix as f64;
            let mut rows = [0.0; 4];
            for (r, dy) in (-1..=2).enumerate() {
                rows[r] = catmull_rom(
                    at(ix - 1, iy + dy),
                    at(ix, iy + dy),
                    at(ix + 1, iy + dy),
                    at(ix + 2, iy + dy),
                    tx,
                );
            }
            out[y * dst + x] = catmull_rom(rows[0], rows[1], rows[2], rows[3], ty);
        }
    }
    out
}

// Low-frequency warped coastline, a broad floodplain and a separate highland
// envelope. Only the uplands receive fine ridge detail. Absolute heights are
// independent of the water plane, including when the user changes sea level.
pub fn landscape(seed: u32, side: usize, base: f64, relief: f64) -> Vec<u16> {
    let angle = hash(seed, 17, 31) * std::f64::consts::TAU;
    let (sin, cos) = angle.sin_cos();
    let settings = NoiseSettings::default();
    (0..side*side).map(|i| {
        let x = (i%side) as f64 / side as f64 - 0.5;
        let y = (i/side) as f64 / side as f64 - 0.5;
        let u = x*cos - y*sin;
        let v = x*sin + y*cos;
        let wx = u + 0.22*(value(seed^71,u*2.8,v*2.8)-0.5);
        let wy = v + 0.22*(value(seed^83,u*2.8,v*2.8)-0.5);
        let inland = wx + 0.24 + 0.29*(value(seed^11,wx*2.,wy*3.)-0.5);
        let shore = smoothstep(-0.13,0.07,inland);
        let hills = smoothstep(0.27,0.72,inland+0.28*(value(seed^43,wx*3.,wy*2.)-0.5));
        let ridge = heterogeneous_ridged(&settings,seed,wx*3.,wy*3.,4);
        let plain = 0.12 + 0.08*value(seed^53,wx*3.,wy*3.);
        let z = base + relief * mix(-0.55, plain + hills*(0.35+ridge), shore);
        crate::native_height::encode((z+1024.)/2048.)
    }).collect()
}

/// Transfer erosion deltas instead of replacing fine imported height samples.
pub fn erode_heights(heights: &mut [u16], side: usize, strength: u8) {
    if strength == 0 {return;}
    let sim=side.min(256);
    let mut initial=crate::plains::resample_heights_f64(heights,side,sim,sim);
    let low=initial.iter().copied().fold(f64::INFINITY,f64::min);
    let span=initial.iter().copied().fold(0.,f64::max)-low;
    if span < 1. {return;}
    for v in &mut initial {*v=(*v-low)/span;}
    let mut delta=hydraulic(&initial,sim,false);
    for (d,v) in delta.iter_mut().zip(initial) {*d=(*d-v)*span*f64::from(strength)/100.;}
    for (v,d) in heights.iter_mut().zip(upsample_monotone(&delta,sim,side)) {
        *v=(f64::from(*v)+d).round().clamp(0.,65535.) as u16;
    }
}

fn hydraulic(initial:&[f64],sim:usize,coastal:bool)->Vec<f64>{
    let mut h = initial.to_vec();
    let mut water = vec![0.0f64; sim * sim];
    let mut sediment = vec![0.0f64; sim * sim];
    let mut next_h = vec![0.0f64; sim * sim];
    let mut next_water = vec![0.0f64; sim * sim];
    let mut next_sed = vec![0.0f64; sim * sim];

    const DIRS: [(isize, isize, f64); 8] = [
        (-1, 0, 1.0),
        (1, 0, 1.0),
        (0, -1, 1.0),
        (0, 1, 1.0),
        (-1, -1, 0.70710678),
        (1, -1, 0.70710678),
        (-1, 1, 0.70710678),
        (1, 1, 0.70710678),
    ];
    let cell = 1.0 / sim as f64;
    let talus = 1.45 * cell;

    for _ in 0..18 {
        next_h.copy_from_slice(&h);
        next_water.fill(0.0);
        next_sed.fill(0.0);

        for y in 0..sim {
            for x in 0..sim {
                let idx = y * sim + x;
                let hc = h[idx];
                if coastal && hc < 0.38 {
                    // Submarine basin gently receives suspended estuary sediment.
                    next_h[idx] += sediment[idx] * 0.25;
                    continue;
                }
                let w_here = water[idx] + 0.012;
                let s_here = sediment[idx];

                let mut weights = [0.0f64; 8];
                let mut weight_sum = 0.0f64;
                let mut max_slope = 0.0f64;
                for (d, &(dx, dy, inv_dist)) in DIRS.iter().enumerate() {
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    if nx < 0 || ny < 0 || nx >= sim as isize || ny >= sim as isize {
                        continue;
                    }
                    let nidx = ny as usize * sim + nx as usize;
                    let drop = hc - h[nidx];
                    if drop > 0.0 {
                        let slope = drop * inv_dist;
                        weights[d] = slope;
                        weight_sum += slope;
                        if slope > max_slope {
                            max_slope = slope;
                        }
                    }
                    if drop > talus {
                        let shift = (drop - talus) * 0.08 * inv_dist;
                        next_h[idx] -= shift;
                        next_h[nidx] += shift;
                    }
                }

                let slope_norm = (max_slope / cell).min(3.5);
                let capacity = w_here.sqrt() * slope_norm * 0.22;
                let s_after = if weight_sum <= 1e-9 {
                    let dep = s_here * 0.45;
                    next_h[idx] += dep;
                    next_water[idx] += w_here * 0.65;
                    next_sed[idx] += s_here - dep;
                    continue;
                } else if s_here < capacity {
                    let erode = ((capacity - s_here) * 0.16).min(max_slope * 0.35);
                    next_h[idx] -= erode;
                    s_here + erode
                } else {
                    let dep = (s_here - capacity) * 0.34;
                    next_h[idx] += dep;
                    s_here - dep
                };

                let outflow_w = w_here * 0.80;
                next_water[idx] += (w_here - outflow_w) * 0.5;
                for (d, &(dx, dy, _)) in DIRS.iter().enumerate() {
                    if weights[d] <= 0.0 {
                        continue;
                    }
                    let share = weights[d] / weight_sum;
                    let nidx = (y as isize + dy) as usize * sim + (x as isize + dx) as usize;
                    next_water[nidx] += outflow_w * share;
                    next_sed[nidx] += s_after * share;
                }
            }
        }
        for i in 0..h.len() {
            h[i] = next_h[i].clamp(0.0, 1.0);
        }
        std::mem::swap(&mut water, &mut next_water);
        std::mem::swap(&mut sediment, &mut next_sed);
    }

    if coastal {
        // World Machine `Coast Erosion`: wave-cut coastal shelf / beach bench near the
        // shoreline while preserving high-gradient rocky headlands.
        let snapshot = h.clone();
        for y in 1..sim - 1 {
            for x in 1..sim - 1 {
                let idx = y * sim + x;
                let hc = snapshot[idx];
                if !(0.38..=0.55).contains(&hc) {
                    continue;
                }
                let gx = (snapshot[idx + 1] - snapshot[idx - 1]).abs() * 0.5;
                let gy = (snapshot[idx + sim] - snapshot[idx - sim]).abs() * 0.5;
                let grad = gx.hypot(gy) / cell;
                let gentle = 1.0 - smoothstep(1.1, 2.6, grad);
                let band = 1.0 - ((hc - 0.465).abs() / 0.085).clamp(0.0, 1.0);
                let bench_target = if hc >= 0.455 { 0.485 } else { 0.425 };
                h[idx] = mix(hc, bench_target, gentle * band * 0.42);
            }
        }
    }

    h
}

/// World-scale deterministic hydraulic + thermal + coastal erosion (`Erosion` & `Coast Erosion`).
/// Executes on a canonical world-normalized grid (up to 256²) so 256² previews and
/// 1024²/2048² builds share identical river channels, alluvial fans, and coastal benches.
fn eroded_field(
    settings: &NoiseSettings,
    seed: u32,
    frequency: f64,
    side: usize,
    coastal: bool,
    erode: bool,
) -> Vec<f64> {
    let sim = side.clamp(32, 256);
    let macro_octaves = settings.octaves.min(5);
    let mut initial = vec![0.0f64; sim * sim];
    for y in 0..sim {
        let v = (y as f64 + 0.5) / sim as f64;
        for x in 0..sim {
            let u = (x as f64 + 0.5) / sim as f64;
            let mut wx = u * frequency;
            let mut wy = v * frequency;
            let warp = if settings.warp > 0. { settings.warp } else { 0.35 };
            wx += (value(seed ^ 0x5ad42a1, wx + 13.2, wy - 9.7) - 0.5) * warp;
            wy += (value(seed ^ 0x7e35b13, wx - 5.4, wy + 17.8) - 0.5) * warp;
            let base = heterogeneous_ridged(settings, seed, wx, wy, macro_octaves);
            initial[y * sim + x] = if coastal {
                merge_water_and_terrain(seed, u, v, base)
            } else {
                base
            };
        }
    }

    let h = if erode { hydraulic(&initial, sim, coastal) } else { initial.clone() };
    let mut upsampled = upsample_monotone(&h, sim, side);
    if side > sim && settings.octaves > 5 {
        // Modulate fine rock crags by bedrock exposure (eroded ridges keep crisp crags;
        // sediment-filled alluvial valleys and wave-cut benches stay smooth).
        let exposure_grid: Vec<f64> = initial
            .iter()
            .zip(&h)
            .map(|(orig, cur)| ((orig - cur) * 14.0 + 0.25).clamp(0.0, 1.0))
            .collect();
        let exposure = upsample_monotone(&exposure_grid, sim, side);
        for i in 0..side * side {
            let u = (i % side) as f64 / side as f64 * frequency;
            let v = (i / side) as f64 / side as f64 * frequency;
            let mut micro = 0.0;
            let mut amp = settings.persistence.powi(5);
            let mut freq = settings.lacunarity.powi(5);
            for oct in 5..settings.octaves {
                let n = perlin(
                    seed.wrapping_add(oct.wrapping_mul(0x9e3779b9)),
                    u * freq,
                    v * freq,
                );
                let r = 1.0 - (n * 2.0 - 1.0).abs();
                micro += (r - 0.5) * amp;
                amp *= settings.persistence;
                freq *= settings.lacunarity;
            }
            let dry_crag = if coastal {
                smoothstep(0.50, 0.64, upsampled[i])
            } else {
                smoothstep(0.28, 0.55, upsampled[i])
            };
            upsampled[i] = (upsampled[i] + micro * 0.35 * exposure[i] * dry_crag).clamp(0.0, 1.0);
        }
    }

    for v in &mut upsampled {
        *v = (*v + settings.offset * 0.5).clamp(0.0, 1.0);
    }
    upsampled
}

pub fn field(
    settings: &NoiseSettings,
    seed: u32,
    frequency: f64,
    side: usize,
) -> Result<Vec<f64>, String> {
    source_field(settings,seed,frequency,side,true)
}

/// Turn off embedded erosion when the shared terrain pipeline owns that step.
pub fn source_field(
    settings: &NoiseSettings,
    seed: u32,
    frequency: f64,
    side: usize,
    embedded_erosion: bool,
) -> Result<Vec<f64>, String> {
    settings.validate()?;
    if !(2..=2048).contains(&side) || !frequency.is_finite() || !(0.001..=128.).contains(&frequency)
    {
        return Err("mapEditor.invalidGenerator".into());
    }
    if settings.algorithm == "eroded" {
        return Ok(eroded_field(settings, seed, frequency, side, false, embedded_erosion));
    }
    if settings.algorithm == "coastal_eroded" {
        return Ok(eroded_field(settings, seed, frequency, side, true, embedded_erosion));
    }
    Ok((0..side * side)
        .map(|i| {
            (sample(
                settings,
                seed,
                (i % side) as f64 / side as f64 * frequency,
                (i / side) as f64 / side as f64 * frequency,
            ) + settings.offset * 0.5)
                .clamp(0., 1.)
        })
        .collect())
}

/// World Machine `Create & Write masks` selectors (`Select Height`, `Select Slope`,
/// `Select Convexity`, and alluvial valley / sedimentary basin curves).
pub const TERRAIN_MASKS: [&str; 5] = [
    "none",
    "alluvial",
    "convex_ridge",
    "humid_slope",
    "sedimentary_basin",
];

#[derive(Clone, Debug)]
pub struct TerrainMasks {
    pub side: usize,
    pub land: Vec<f64>,
    pub rel_height: Vec<f64>,
    pub slope: Vec<f64>,
    /// Multi-scale mean-curvature convexity (`> 0.5` on ridges/spurs, `< 0.5` in gullies/valleys).
    pub convexity: Vec<f64>,
}

fn box_blur(src: &[f64], side: usize, radius: usize) -> Vec<f64> {
    if radius == 0 || side < 2 {
        return src.to_vec();
    }
    let mut tmp = vec![0.0; side * side];
    let mut out = vec![0.0; side * side];
    let r = radius as isize;
    let inv = 1.0 / (2 * radius + 1) as f64;
    for y in 0..side {
        for x in 0..side {
            let mut acc = 0.0;
            for k in -r..=r {
                let cx = (x as isize + k).clamp(0, side as isize - 1) as usize;
                acc += src[y * side + cx];
            }
            tmp[y * side + x] = acc * inv;
        }
    }
    for y in 0..side {
        for x in 0..side {
            let mut acc = 0.0;
            for k in -r..=r {
                let cy = (y as isize + k).clamp(0, side as isize - 1) as usize;
                acc += tmp[cy * side + x];
            }
            out[y * side + x] = acc * inv;
        }
    }
    out
}

impl TerrainMasks {
    pub fn analyze(terrain: &Terrain, raw_per_meter: f64) -> Self {
        let side = terrain.side;
        let n = side * side;
        let rpm = if raw_per_meter.is_finite() && raw_per_meter > 1.0 {
            raw_per_meter
        } else {
            32.0
        };
        let z: Vec<f64> = terrain
            .heights
            .iter()
            .map(|&raw| f64::from(raw) / rpm - 1024.0)
            .collect();
        let sea = terrain.sea_level;
        let max_land_z = z
            .iter()
            .copied()
            .fold(sea + 1.0, f64::max)
            .max(sea + 20.0);
        let relief_span = (max_land_z - sea).max(20.0);

        let cell_m = (terrain.side_meters / side.max(1) as f64).max(1.0);
        let r_fine = ((32.0 / cell_m).round() as usize).clamp(1, 8);
        let r_macro = ((128.0 / cell_m).round() as usize).clamp(2, 24);
        let mean_fine = box_blur(&z, side, r_fine);
        let mean_macro = box_blur(&z, side, r_macro);

        let mut land = vec![0.0; n];
        let mut rel_height = vec![0.0; n];
        let mut slope = vec![0.0; n];
        let mut convexity = vec![0.5; n];

        for y in 0..side {
            let ym = y.saturating_sub(1);
            let yp = (y + 1).min(side.saturating_sub(1));
            let dy_m = ((yp - ym).max(1) as f64) * cell_m;
            for x in 0..side {
                let xm = x.saturating_sub(1);
                let xp = (x + 1).min(side.saturating_sub(1));
                let dx_m = ((xp - xm).max(1) as f64) * cell_m;
                let i = y * side + x;

                land[i] = smoothstep(sea - 0.5, sea + 2.5, z[i]);
                rel_height[i] = ((z[i] - sea) / relief_span).clamp(0.0, 1.0);

                let dzdx = (z[y * side + xp] - z[y * side + xm]) / dx_m;
                let dzdy = (z[yp * side + x] - z[ym * side + x]) / dy_m;
                // Normalize physical grade so 0.35 (≈19°) maps to 1.0.
                slope[i] = (dzdx.hypot(dzdy) / 0.35).clamp(0.0, 1.0);

                // Multi-scale Difference-of-Means curvature (`Select Convexity`).
                let curv_m = 0.6 * (z[i] - mean_fine[i]) + 0.4 * (z[i] - mean_macro[i]);
                convexity[i] = (0.5 + curv_m / 24.0).clamp(0.0, 1.0);
            }
        }

        Self {
            side,
            land,
            rel_height,
            slope,
            convexity,
        }
    }

    /// Evaluate the selected geomorphological mask weight in `[0, 1]` at cell `i`.
    pub fn weight(&self, mode: &str, i: usize) -> f64 {
        match mode {
            "" | "none" => 1.0,
            "alluvial" => {
                // River valleys, floodplains, and gentle coastal lowlands (waterTable / soil).
                let flat = (1.0 - self.slope[i]).powi(2);
                let concave = smoothstep(0.62, 0.32, self.convexity[i]);
                let lowland = 1.0 - smoothstep(0.35, 0.85, self.rel_height[i]);
                (self.land[i] * flat * (0.35 + 0.65 * concave) * (0.30 + 0.70 * lowland))
                    .clamp(0.0, 1.0)
            }
            "convex_ridge" => {
                // World Machine `Select Convexity` + steep spur outcrops (ore / coal).
                let ridge = smoothstep(0.51, 0.70, self.convexity[i]);
                let spur = smoothstep(0.20, 0.75, self.slope[i])
                    * smoothstep(0.46, 0.56, self.convexity[i]);
                (self.land[i] * ridge.max(0.75 * spur)).clamp(0.0, 1.0)
            }
            "humid_slope" => {
                // Terrestrial valleys & moderate slopes below extreme alpine peaks (forest).
                let non_cliff = 1.0 - smoothstep(0.55, 0.92, self.slope[i]);
                let tree_line = 1.0 - smoothstep(0.72, 0.98, self.rel_height[i]);
                let moisture = 0.55 + 0.45 * smoothstep(0.65, 0.35, self.convexity[i]);
                (self.land[i] * non_cliff * tree_line * moisture).clamp(0.0, 1.0)
            }
            "sedimentary_basin" => {
                // Broad low-slope basins, estuaries, and shallow continental shelves (oil).
                let basin_flat = 1.0 - smoothstep(0.18, 0.65, self.slope[i]);
                let concavity = 0.40 + 0.60 * smoothstep(0.60, 0.35, self.convexity[i]);
                let shelf_or_basin = 1.0 - smoothstep(0.30, 0.75, self.rel_height[i]);
                (basin_flat * concavity * shelf_or_basin).clamp(0.0, 1.0)
            }
            _ => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deterministic_distinct_algorithms_and_validation() {
        let mut outputs = vec![];
        for algorithm in ALGORITHMS {
            let settings = NoiseSettings {
                algorithm: algorithm.into(),
                warp: 0.4,
                ..Default::default()
            };
            let a = field(&settings, 523, 4.3, 32).unwrap();
            assert_eq!(a, field(&settings, 523, 4.3, 32).unwrap());
            assert_ne!(a, field(&settings, 524, 4.3, 32).unwrap());
            assert!(a.iter().all(|v| v.is_finite() && (0.0..=1.).contains(v)));
            assert!(!outputs.contains(&a));
            outputs.push(a);
        }
        assert!(
            field(
                &NoiseSettings {
                    octaves: 20,
                    ..Default::default()
                },
                1,
                4.,
                32
            )
            .is_err()
        );
    }

    #[test]
    fn world_machine_erosion_and_convexity_masks_separate_ridges_valleys_and_water() {
        let settings = NoiseSettings {
            algorithm: "coastal_eroded".into(),
            octaves: 6,
            persistence: 0.5,
            lacunarity: 2.0,
            warp: 0.35,
            offset: 0.0,
        };
        let samples = field(&settings, 523, 3.5, 128).unwrap();
        // Coastal eroded map spans both submerged bay (< 0.42) and eroded highlands (> 0.65).
        assert!(samples.iter().any(|&v| v < 0.35));
        assert!(samples.iter().any(|&v| v > 0.65));

        // Synthetic valley + ridge + ocean terrain for TerrainMasks verification.
        let side = 64usize;
        let mut heights = vec![0u16; side * side];
        for y in 0..side {
            for x in 0..side {
                let z = if x < 12 {
                    -890.0 // ocean below -870 m sea level
                } else if (30..=34).contains(&x) {
                    // Sharp +70 m convex ridge at x = 32
                    -840.0 + 70.0 - ((x as f64 - 32.0).abs() * 25.0)
                } else if (46..=54).contains(&x) {
                    // Concave river valley floor around x = 50
                    -850.0 + ((x as f64 - 50.0).abs() * 4.0)
                } else {
                    -834.0
                };
                heights[y * side + x] = ((z + 1024.0) * 32.0).round() as u16;
            }
        }
        let terrain = Terrain {
            side,
            side_meters: 2048.0,
            sea_level: -870.0,
            heights,
        };
        let masks = TerrainMasks::analyze(&terrain, 32.0);
        let ocean_idx = 32 * side + 4;
        let ridge_idx = 32 * side + 32;
        let valley_idx = 32 * side + 50;

        assert!(masks.weight("alluvial", ocean_idx) < 1e-4);
        assert!(masks.weight("convex_ridge", ocean_idx) < 1e-4);
        assert!(masks.weight("humid_slope", ocean_idx) < 1e-4);
        assert!(
            masks.weight("convex_ridge", ridge_idx) > 0.7
                && masks.weight("convex_ridge", ridge_idx)
                    > masks.weight("convex_ridge", valley_idx) + 0.5
        );
        assert!(
            masks.weight("alluvial", valley_idx) > 0.5
                && masks.weight("alluvial", valley_idx)
                    > masks.weight("alluvial", ridge_idx) + 0.4
        );
    }
}

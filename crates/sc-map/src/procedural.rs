//! Deterministic editor generators. No game resources or global random state.
use serde::{Deserialize, Serialize};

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
        if !["value", "perlin", "fbm", "ridged", "cellular"].contains(&self.algorithm.as_str())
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
pub fn field(
    settings: &NoiseSettings,
    seed: u32,
    frequency: f64,
    side: usize,
) -> Result<Vec<f64>, String> {
    settings.validate()?;
    if !(2..=2048).contains(&side) || !frequency.is_finite() || !(0.001..=128.).contains(&frequency)
    {
        return Err("mapEditor.invalidGenerator".into());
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
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deterministic_distinct_algorithms_and_validation() {
        let mut outputs = vec![];
        for algorithm in ["value", "perlin", "fbm", "ridged", "cellular"] {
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
}

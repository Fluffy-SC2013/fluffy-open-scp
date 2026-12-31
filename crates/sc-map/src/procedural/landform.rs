//! Plan the hydrography before adding relief. Distances are fractions of a
//! region side, independent of sampling resolution. See Red Blob Games'
//! terrain-from-noise (island masks) and procedural-river-growing (drainage).
use super::{hash, mix, smoothstep as ramp, value};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    Random,
    Plains,
    Canyon,
    Islands,
    River,
    Hills,
    Delta,
    Lake,
    Bay,
    Atoll,
}

impl Style {
    pub const PRESETS: [Self; 9] = [
        Self::Plains,
        Self::Canyon,
        Self::Islands,
        Self::River,
        Self::Hills,
        Self::Delta,
        Self::Lake,
        Self::Bay,
        Self::Atoll,
    ];

    pub fn resolve(self, seed: u32) -> Self {
        if self == Self::Random {
            Self::PRESETS[seed as usize % Self::PRESETS.len()]
        } else {
            self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Landform {
    pub style: Style,
    pub water: u8,
    pub plains: u8,
    pub variation: u8,
}

impl Default for Landform {
    fn default() -> Self {
        Self {
            style: Style::Random,
            water: 50,
            plains: 60,
            variation: 55,
        }
    }
}

impl Landform {
    pub fn validate(self) -> Result<(), String> {
        if self.water.max(self.plains).max(self.variation) > 100 {
            return Err("mapEditor.invalidDraft".into());
        }
        Ok(())
    }

    pub fn generate(self, seed: u32, side: usize, base: f64, amplitude: f64) -> Vec<u16> {
        let plan = Plan::new(self, seed);
        let scale = 1. / side as f64;
        let mut data = Vec::with_capacity(side * side);
        for y in 0..side {
            for x in 0..side {
                let height = plan.elevation(x as f64 * scale - 0.5, y as f64 * scale - 0.5);
                data.push(crate::native_height::encode(
                    (base + 1024. + height * amplitude) / 2048.,
                ));
            }
        }
        data
    }
}

struct Plan {
    seed: u32,
    style: Style,
    water: f64,
    plains: f64,
    warp: f64,
    sin: f64,
    cos: f64,
    dx: f64,
    dy: f64,
    bend: f64,
    phase: f64,
    fork: f64,
    spread: f64,
    islands: [(f64, f64, f64); 6],
}

impl Plan {
    fn new(settings: Landform, seed: u32) -> Self {
        let style = settings.style.resolve(seed);
        let seed = seed.wrapping_mul(0x9e3779b9) ^ 0x485a92e1;
        let random = |i| hash(seed, i, 139);
        let (sin, cos) = (random(1) * TAU).sin_cos();
        let islands = std::array::from_fn(|i| {
            let k = 20 + i as i32 * 3;
            let theta = TAU * (i as f64 + 0.45 * random(k)) / 6.;
            let radius = 0.34 + random(k + 1) * 0.08;
            (
                theta.cos() * radius,
                theta.sin() * radius,
                0.096 + random(k + 2) * 0.074,
            )
        });
        Self {
            seed,
            style,
            water: settings.water as f64 / 100.,
            plains: settings.plains as f64 / 100.,
            warp: 0.2 + settings.variation as f64 * 0.013,
            sin,
            cos,
            dx: 0.15 * (random(2) - 0.5),
            dy: 0.19 * (random(3) - 0.5),
            bend: 8. + random(4) * 11.,
            phase: random(5) * TAU,
            fork: 0.21 * random(6) - 0.12,
            spread: 0.52 + random(7) * 0.57,
            islands,
        }
    }

    /// Positive on land. All tributaries meet the same trunk at their
    /// junction, including after domain warping, with no independent seams.
    fn shore(&self, u: f64, v: f64, coast: f64) -> f64 {
        let w = self.water;
        // Keep channel centres submerged even at the driest setting.
        let width = (0.009 + w * 0.036) * (1. + (coast * 7.).clamp(-0.42, 0.55));
        let channel = || {
            v - self.warp
                * (0.063 * (u * self.bend + self.phase).sin()
                    + 0.016 * (u * 29. - self.phase).sin())
        };
        match self.style {
            Style::Plains => channel().abs() - width * 0.65,
            Style::Canyon => channel().abs() - width,
            Style::Hills => {
                let pool =
                    |(x, y): (f64, f64), r: f64| ((u - x).powi(2) + (v - y).powi(2)).sqrt() - r;
                0.7 * coast
                    + pool((self.fork, -0.16), 0.072 + 0.16 * w)
                        .min(pool((-0.28, 0.21), 0.035 + 0.12 * w))
                        .min(pool((0.31, 0.14), 0.025 + 0.1 * w))
            }
            Style::River => {
                let d = channel();
                let a = (self.fork - u).max(0.) * self.spread;
                let b = (self.fork + 0.24 - u).max(0.) * (1.33 - self.spread * 0.6);
                (d.abs() - width)
                    .min((d - a).abs() - width * 0.66)
                    .min((d + b).abs() - width * 0.58)
            }
            Style::Delta => {
                let d = channel() * 0.87;
                let fan = (u - self.fork + 0.14).max(0.) * self.spread;
                let bank = (d.abs() - width * 0.74)
                    .min((d - fan * 0.79).abs() - width * 0.62)
                    .min((d + fan).abs() - width * 0.57);
                // Mouth extends seaward between two recessed bays.
                bank.min(coast + 0.38 - 0.27 * w - u - 0.34 * v.abs() + 0.04 * (v * 24.).cos())
            }
            Style::Lake => {
                let r = ((u * 0.75).powi(2) + (v * 1.17).powi(2)).sqrt();
                let island = 0.036 - (u.powi(2) + v.powi(2)).sqrt();
                (coast + r - 0.10 - w * 0.23).max(if self.fork > 0. { island } else { -1. })
            }
            Style::Bay => {
                let inlet = ((u - 0.24).powi(2) * 0.46 + v.powi(2)).sqrt() - 0.115 - 0.21 * w;
                let edge = 0.50 - w * 0.32 - u - 0.065 * (v * 16. + self.phase).sin();
                (inlet.min(edge) + coast)
                    .max(0.046 - ((u - 0.32).powi(2) + (v + self.fork).powi(2)).sqrt())
            }
            Style::Islands => {
                let scale = 1.23 - w * 0.48;
                let center = 0.262 * scale - ((u * 1.15).powi(2) + (v * 0.86).powi(2)).sqrt();
                let satellites = self.islands.iter().fold(-1_f64, |d, &(x, y, r)| {
                    d.max(r * scale - ((u - x).powi(2) + (v - y).powi(2)).sqrt())
                });
                // A shared coastline perturbation may otherwise bridge every
                // satellite into the mainland. Keep a water gap along the
                // warped bisector where the two island fields meet.
                let strait = (center - satellites + 0.38 * coast).abs() * 0.5 - 0.012 - 0.019 * w;
                (center.max(satellites) + 0.82 * coast).min(strait)
            }
            Style::Atoll => {
                let r = ((u * 0.92).powi(2) + (v * 1.08).powi(2)).sqrt();
                let ring = 0.62 * coast + 0.186 - 0.14 * w - (r - 0.303).abs();
                let gap = (v - 0.04 * (u * 14.).sin()).abs() - width;
                ring.min(gap).min((u - self.fork).abs() - width * 0.72)
            }
            Style::Random => unreachable!("resolved at plan creation"),
        }
    }

    fn elevation(&self, x: f64, y: f64) -> f64 {
        let u = x * self.cos - y * self.sin - self.dx;
        let v = x * self.sin + y * self.cos - self.dy;
        let noise = |key, f| value(self.seed ^ key, u * f, v * f) - 0.5;
        let a = u + self.warp
            * (0.14 * noise(71, 3.6) + 0.033 * noise(111, 11.) + 0.009 * noise(17, 38.));
        let b = v + self.warp
            * (0.14 * noise(83, 3.6) + 0.033 * noise(109, 11.) + 0.009 * noise(19, 38.));
        // Rotate the octave axes independently of the planned basins. Broad
        // inlets and small coves should not line up with each other or with
        // the lake's major axis. Keep the finest octave above 8 m sampling.
        let coast = self.warp
            * (0.185 * (value(self.seed ^ 201, (x + 0.6 * y) * 4.7, (y - 0.6 * x) * 4.7) - 0.5)
                + 0.090 * noise(203, 11.)
                + 0.041 * (value(self.seed ^ 207, x * 23., y * 23.) - 0.5)
                + 0.019 * noise(211, 49.)
                + 0.009 * noise(221, 103.));
        let d = self.shore(a, b, coast);
        // Ease into shallow banks, then leave the floodplain almost level.
        let plain = 0.12 + 0.026 * noise(53, 3.) + 0.005 * noise(31, 12.);
        if d < 0. {
            return -0.47 * ramp(0., 0.071, -d) - 0.025 * ramp(0., 0.006, -d);
        }
        let bank = plain * ramp(0., 0.024, d);
        let region = 0.11 + 0.78 * value(self.seed ^ 43, a * 3.4, b * 3.4) + 0.22 * noise(47, 7.5);
        let threshold = 0.15 + 0.59 * self.plains;
        let hills = ramp(threshold, threshold + 0.28, region);
        let edge = ramp(0.026, 0.106, d);
        let (shelf, weight) = match self.style {
            Style::Plains => (0., hills * 0.48 * ramp(0.16, 0.4, d)),
            Style::Canyon => {
                let rim = d + 0.045 * noise(13, 6.);
                let floor = 0.054 + 0.094 * self.plains;
                let level =
                    ramp(floor, floor + 0.041, rim) + 0.53 * ramp(floor + 0.102, floor + 0.19, rim);
                (level, hills * ramp(floor, floor + 0.07, rim))
            }
            Style::Hills => (0., ramp(threshold - 0.105, threshold + 0.29, region) * 0.78),
            Style::Delta => (0., hills * ramp(-0.04, 0.24, -a)),
            _ => (0., hills),
        };
        if weight <= 0. {
            return bank + shelf;
        }
        let ridge = |key, f| 1. - (2. * value(self.seed ^ key, a * f, b * f) - 1.).abs();
        let peaks = 0.32
            + 0.49 * ridge(33, 5.7)
            + 0.19 * ridge(39, 12.)
            + 0.086 * ridge(41, 25.)
            + 0.035 * ridge(73, 51.)
            + 0.013 * ridge(77, 103.);
        bank + shelf + edge * weight * mix(0.51, peaks, 0.36 + 0.39 * self.warp)
    }
}

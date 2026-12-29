//! CPU side of property-editor/refinedRender.ts circa applySunEnv.
//! Only the time changes the sky integral. Cache each step of the original
//! half-hour control so camera orbit, white mode and power never resample it.
use glam::DVec3;
use std::{f64::consts::PI, sync::OnceLock};

type Environment = [[f32; 4]; 5];

pub(super) fn uniform(hour: f32, powered: bool, relief: bool) -> Environment {
    static SKY: [OnceLock<Environment>; 49] = [const { OnceLock::new() }; 49];
    let tick = (hour.clamp(0., 24.) * 2.).round() as usize;
    let mut env = *SKY[tick].get_or_init(|| Sky::at(tick as f64 / 2.).packed());
    env[1][3] = u8::from(powered) as f32;
    env[3][3] = u8::from(relief) as f32;
    env
}

struct Sky {
    day: f64,
    sun: DVec3,
    color: DVec3,
    zenith: DVec3,
    horizon: DVec3,
    ground: DVec3,
}

impl Sky {
    fn at(hour: f64) -> Self {
        let altitude = ((hour - 6.) / 12. * PI).sin();
        let day = ((altitude + 0.08) / 0.5).clamp(0., 1.);
        let az = (hour / 24. * 360. + 180.).to_radians();
        let el = altitude.max(-0.45);
        let sun = DVec3::new(el.cos() * az.sin(), el.sin(), el.cos() * az.cos()).normalize();
        let warm = (altitude / 0.32).clamp(0., 1.);
        let color = if altitude >= 0. {
            DVec3::new(1., 0.55 + 0.42 * warm, 0.28 + 0.62 * warm)
        } else {
            DVec3::new(0.14, 0.17, 0.26)
        };
        let mix = |night: [f64; 3], dusk: [f64; 3], noon: [f64; 3]| {
            DVec3::from(night).lerp(DVec3::from(dusk).lerp(noon.into(), warm), day)
        };
        Self {
            day,
            sun,
            color,
            zenith: mix([0.016, 0.022, 0.05], [0.24, 0.18, 0.2], [0.3, 0.42, 0.55]),
            horizon: mix([0.02, 0.028, 0.06], [0.62, 0.34, 0.22], [0.72, 0.78, 0.84]),
            ground: mix(
                [0.008, 0.008, 0.012],
                [0.1, 0.085, 0.07],
                [0.17, 0.16, 0.14],
            ),
        }
    }

    // Match sky_radiance in facade.wgsl. Sampling a Fibonacci sphere keeps
    // directional ambient lighting neutral on average at every hour.
    fn luminance(&self, dir: DVec3) -> f64 {
        let up = dir.z.clamp(-1., 1.);
        let glow = self.sun.dot(dir).max(0.).powi(8) * 0.3;
        let sky = self.horizon.lerp(self.zenith, up.max(0.).powf(0.45)) + self.color * glow;
        let blend = ((up + 0.15) / 0.2).clamp(0., 1.);
        self.ground
            .lerp(sky, blend * blend * (3. - 2. * blend))
            .dot(DVec3::new(0.2126, 0.7152, 0.0722))
    }

    fn average(&self, count: usize) -> f64 {
        let mut sum = 0.;
        for i in 0..count {
            let z = 1. - 2. * (i as f64 + 0.5) / count as f64;
            let radius = (1. - z * z).sqrt();
            let theta = PI * (1. + 5f64.sqrt()) * i as f64;
            sum += self.luminance(DVec3::new(radius * theta.cos(), radius * theta.sin(), z));
        }
        sum / count as f64
    }

    fn packed(&self) -> Environment {
        let pack = |v: DVec3, w: f64| v.as_vec3().extend(w as f32).to_array();
        [
            pack(self.sun, self.day),
            pack(self.color, 0.),
            pack(self.zenith, self.average(96).max(1e-3)),
            pack(self.horizon, 0.),
            pack(self.ground, 0.),
        ]
    }
}

#[test]
fn native_sky_matches_refined_render() {
    let noon = Sky::at(12.);
    let night = Sky::at(0.);
    assert_eq!(noon.day, 1.);
    assert_eq!(night.day, 0.);
    assert!(noon.average(96) > 0.2 && noon.average(96) > night.average(96));
    assert!(noon.luminance(DVec3::X) > noon.luminance(DVec3::Z));
    assert!(noon.luminance(DVec3::Z) > noon.luminance(-DVec3::Z));
    assert!(noon.luminance(noon.sun) > noon.luminance(-noon.sun));
    for t in [0., 6., 12., 18., 24.] {
        let env = uniform(t, true, false);
        let mean = Sky::at(t.into()).average(257) / f64::from(env[2][3]);
        assert!((0.97..1.03).contains(&mean));
        assert_eq!(env[1][3], 1.);
        assert_eq!(env[3][3], 0.);
        if matches!(t, 6. | 18.) {
            assert!((env[0][3] - 0.16).abs() < 1e-5);
        }
    }
}

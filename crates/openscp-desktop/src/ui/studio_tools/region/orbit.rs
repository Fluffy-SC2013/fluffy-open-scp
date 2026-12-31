//! Game XY in meters, +Z up. Equivalent to mapToScene and OrbitControls
//! without an intermediate Y-up scene graph.
use glam::{Mat4, Vec2, Vec3};
use sc_properties::region_3d::Region3DPlot;
use std::f32::consts::{FRAC_PI_4, PI, TAU};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Orbit {
    pub target: Vec3,
    yaw: f32,
    pitch: f32,
    pub radius: f32,
}

impl Orbit {
    pub fn reset(span: f32) -> Self {
        let eye = Vec3::new(0.28, 1.3, 1.05) * span;
        Self {
            target: Vec3::ZERO,
            yaw: eye.y.atan2(eye.x),
            pitch: (eye.z / eye.length()).asin(),
            radius: eye.length(),
        }
    }
    fn ray(self) -> Vec3 {
        let (y, x) = self.yaw.sin_cos();
        let (s, c) = self.pitch.sin_cos();
        Vec3::new(x * c, y * c, s)
    }
    pub fn eye(self) -> Vec3 {
        self.target + self.ray() * self.radius
    }
    /// OrbitControls' collision correction keeps the look-at target fixed.
    pub fn clearance(&mut self, minimum: f32) {
        let eye = self.eye();
        if eye.z >= minimum {
            return;
        }
        let offset = Vec3::new(eye.x, eye.y, minimum) - self.target;
        self.radius = offset.length();
        self.pitch = offset.z.atan2(offset.truncate().length()).min(PI * 0.4999);
    }
    pub fn matrix(self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh(FRAC_PI_4, aspect.max(0.01), 20., 200000.)
            * Mat4::look_at_rh(self.eye(), self.target, Vec3::Z)
    }
    pub fn drag(&mut self, delta: Vec2, height: f32, pan: bool) {
        let motion = delta / height.max(1.);
        if pan {
            let right = Vec3::Z.cross(self.ray()).normalize();
            let north = self.ray().cross(right);
            self.target += crate::edit::Camera::map_pan_offset(
                motion,
                self.radius * 2. * (FRAC_PI_4 / 2.).tan(),
                right,
                north,
            );
        } else {
            self.yaw = (self.yaw - motion.x * TAU).rem_euclid(TAU);
            self.pitch = (self.pitch + motion.y * TAU).clamp(PI * 0.01, PI * 0.499);
        }
    }
    pub fn scroll(&mut self, delta: f32, extent: f32) {
        self.radius =
            (self.radius * (-delta * 0.0018).exp()).clamp(800., (extent * 2.2).max(30000.));
    }
    pub fn project(self, p: Vec3, aspect: f32) -> Option<Vec2> {
        let projected = self.matrix(aspect) * p.extend(1.);
        if projected.w <= 0. {
            return None;
        }
        let uv = projected.truncate().truncate() / projected.w;
        Some(uv * Vec2::new(0.5, -0.5) + Vec2::splat(0.5))
    }
    pub fn hit(self, uv: Vec2, aspect: f32, sites: &[Region3DPlot], sea: f32) -> Option<usize> {
        let ndc = Vec3::new(uv.x * 2. - 1., 1. - uv.y * 2., 0.);
        let inv = self.matrix(aspect).inverse();
        let eye = self.eye();
        let ray = (inv.project_point3(ndc) - eye).normalize_or_zero();
        if ray.z.abs() < 1e-6 {
            return None;
        }
        sites
            .iter()
            .enumerate()
            .filter_map(|(i, site)| {
                let center = anchor(site, sea);
                let d = (center.z - eye.z) / ray.z;
                let delta = (eye + ray * d - center).truncate();
                let inside = delta.abs().max_element()
                    <= if site.kind == "greatwork" {
                        768.
                    } else {
                        1024.
                    };
                (d > 0. && inside).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|v| v.0)
    }
}
pub(super) fn anchor(p: &Region3DPlot, sea: f32) -> Vec3 {
    Vec3::new(
        p.x,
        p.y,
        p.z.max(sea) + if p.kind == "greatwork" { 30. } else { 10. },
    )
}

#[cfg(test)]
mod tests {
    use super::{Orbit, Region3DPlot, Vec2, anchor};
    #[test]
    fn camera_clears_ridges_after_pan_without_shifting_target() {
        let mut camera = Orbit::reset(16384.);
        camera.scroll(99999., 16384.);
        camera.drag(Vec2::new(0., -350.), 720., false);
        let target = camera.target;
        camera.clearance(550.);
        assert_eq!(camera.target, target);
        assert!((camera.eye().z - 550.).abs() < 0.01);
    }
    #[test]
    fn projected_city_and_great_work_hits_survive_camera_motion() {
        let mut c = Orbit::reset(16384.);
        let make = |x, kind: &str| Region3DPlot {
            x,
            y: -20.,
            z: -900.,
            uid: x.to_string(),
            name: None,
            name_en: None,
            info: None,
            kind: kind.into(),
        };
        let sites = [make(-2150., "city"), make(3100., "greatwork")];
        for step in 0..4 {
            let aspect = [1.5, 2.4, 0.92, 1.][step];
            for (i, site) in sites.iter().enumerate() {
                let p = anchor(site, -870.);
                let uv = c.project(p, aspect).unwrap();
                assert_eq!(c.hit(uv, aspect, &sites, -870.), Some(i));
            }
            c.drag(Vec2::new(43., 8.), 650., false);
            c.drag(Vec2::new(5., -8.), 650., true);
            c.scroll(80., 16384.);
        }
        c.scroll(50000., 16384.);
        assert_eq!(c.radius, 800.);
        c.scroll(-50000., 16384.);
        assert!((c.radius - 16384. * 2.2).abs() < 0.1);
    }
}

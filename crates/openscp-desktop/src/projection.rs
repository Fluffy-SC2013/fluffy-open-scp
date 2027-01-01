//! Perspective for building previews and project maps, orthographic for
//! standalone raster documents. Zoom is a lens
//! change about the cursor so a close inspection never moves the near plane.
use super::{Camera, Content, Editor, Mat4, Vec2, Vec3};
use glam::Vec4;

const BASE_ZOOM: f32 = 0.92;
pub(super) fn distance() -> f32 {
    0.5 / (BASE_ZOOM * std::f32::consts::FRAC_PI_8.tan())
}
impl Camera {
    /// MapViewer3D.vue builds its camera in game metres and aims 24 m above sea level.
    pub fn frame_map(&mut self, doc: &super::Document) {
        let span = doc.extent;
        let eye = Vec3::new(0.28 * span, 1.3 * span, 1.05 * span - doc.sea - 24.);
        self.pivot = Vec3::Z * (24. / span);
        self.perspective = true;
        self.orbit_distance = eye.length() / span;
        self.near_clip = 0.01;
        self.yaw = -eye.x.atan2(-eye.y);
        self.pitch = (eye.z / eye.length()).acos();
        self.zoom = BASE_ZOOM;
        self.pan = Vec2::ZERO;
    }
    pub fn framed(doc: &super::Document, perspective: bool) -> Self {
        if !doc.has_models() {
            return Self::default();
        }
        let mut camera = Self {
            pitch: 0.92,
            yaw: 0.6,
            perspective,
            ..Default::default()
        };
        let radius = match &doc.content {
            Content::Mesh(m) => m.radius,
            Content::Scene {
                building, floor, ..
            } => {
                let mut radius = building.as_ref().map_or(0., |m| m.radius);
                if let Some(lot) = floor {
                    let [u, v, offset] = lot
                        .axes
                        .map(|p| Vec4::from_array(p).truncate() / doc.extent);
                    for x in [-0.5, 0.5] {
                        for y in [-0.5, 0.5] {
                            radius = radius.max((offset + u * x + v * y).length())
                        }
                    }
                }
                radius
            }
            _ => 0.,
        };
        camera.fit_radius(radius);
        camera
    }
    // ThreeViewer.frameContent computes its sphere from the union of the
    // building and Lot. Decorative objects must never change the framing.
    pub(crate) fn frame_asset(&mut self, [min, max]: [Vec3; 2]) {
        // ThreeViewer.resetView starts along (0.35, 0.4, 1) in Three's
        // Y-up axes. This camera is Z-up and its yaw rotates the scene.
        let eye = Vec3::new(0.35, -1., 0.4).normalize();
        self.yaw = -eye.x.atan2(-eye.y);
        self.pitch = eye.z.acos();
        self.pivot = (max + min) * 0.5;
        self.perspective = true;
        self.orbit_distance = (1.5 * (max - min).length()).max(0.03);
        // The asset sphere is at most one third of the orbit distance. Zoom
        // changes the lens, not the eye. Keep precision for close roof layers
        // without cutting the framed asset at any pitch, zoom or yaw.
        self.near_clip = (self.orbit_distance * 0.25).min(16.);
        self.pan = Vec2::ZERO;
        self.zoom = BASE_ZOOM;
    }
    fn fit_radius(&mut self, radius: f32) {
        // Tangent to the bounding sphere at every yaw, with 3% margin on
        // each side of the shorter dimension. Preserve the 45 degree lens.
        let half_fov = (0.94 * std::f32::consts::FRAC_PI_8.tan()).atan();
        self.orbit_distance = distance().max(radius / half_fov.sin());
    }
    fn rotation(&self) -> Mat4 {
        Mat4::from_rotation_x(-self.pitch) * Mat4::from_rotation_z(self.yaw)
    }
    pub fn eye(&self) -> Vec4 {
        let axis = self.rotation().transpose().transform_vector3(Vec3::Z);
        if self.perspective {
            (self.pivot + axis * self.orbit_distance).extend(1.)
        } else {
            axis.extend(0.)
        }
    }
    pub fn matrix(&self, view: Vec2) -> Mat4 {
        let scale = Vec2::splat(self.zoom * view.min_element()) / view;
        let to_camera = self.rotation() * Mat4::from_translation(-self.pivot);
        if !self.perspective {
            return Mat4::from_translation(self.pan.extend(0.5))
                * Mat4::from_scale((2. * scale).extend(-0.22))
                * to_camera;
        }
        let d = distance();
        let shift = Mat4::from_translation(self.pan.extend(0.));
        let fov = 2. * (1. / (2. * d * scale.y)).atan();
        shift
            * Mat4::perspective_rh(fov, view.x / view.y, self.near_clip, 64.)
            * Mat4::from_translation(-Vec3::Z * self.orbit_distance)
            * to_camera
    }
    // Invert the lens analytically. Inverting a near/far matrix in f32
    // loses precision at high zoom, especially with an off-axis lens.
    pub(super) fn map_ray(&self, ndc: Vec2, view: Vec2) -> (Vec3, Vec3) {
        if !self.perspective {
            let inv = self.matrix(view).inverse();
            return (
                inv.project_point3(ndc.extend(0.)),
                inv.project_point3(ndc.extend(1.)),
            );
        }
        let local = (ndc - self.pan) * view / (2. * distance() * self.zoom * view.min_element());
        let ray = self
            .rotation()
            .transpose()
            .transform_vector3(local.extend(-1.));
        let eye = self.eye().truncate();
        (eye + ray * self.near_clip, eye + ray * 64.)
    }

    pub(crate) fn drag_map(&mut self, pixels: Vec2, view: Vec2, pan: bool) {
        let motion = pixels / view.y.max(1.);
        if pan {
            if !self.perspective {
                self.pan += pixels * Vec2::new(2., -2.) / view;
                return;
            }
            let vertical_span =
                self.orbit_distance * view.y / (distance() * self.zoom * view.min_element());
            let basis = self.rotation().transpose();
            self.pivot += Self::map_pan_offset(
                motion,
                vertical_span,
                basis.x_axis.truncate(),
                basis.y_axis.truncate(),
            );
        } else {
            self.yaw =
                (self.yaw + motion.x * std::f32::consts::TAU).rem_euclid(std::f32::consts::TAU);
            self.pitch = (self.pitch - motion.y * std::f32::consts::TAU)
                .clamp(0.001, std::f32::consts::PI * 0.49);
        }
    }

    // OrbitControls uses viewport height, and moves both eye and target
    // along the screen axes. It does not change the lens or orbit angles.
    pub(crate) fn map_pan_offset(motion: Vec2, vertical_span: f32, right: Vec3, up: Vec3) -> Vec3 {
        (-motion.x * right + motion.y * up) * vertical_span
    }

    fn drag_horizontal(&self, point: Vec3, delta: Vec2, view: Vec2) -> Option<Vec3> {
        if !self.perspective {
            return Some(self.translate_on_plane(delta, view, 1.));
        }
        // Move the selected anchor by the mouse delta, not the distance from
        // the original hit to the marker's center. Preserve its authored Z.
        let eye = self.eye().truncate();
        let screen = self.matrix(view).project_point3(point);
        if !(0. ..=1.).contains(&screen.z) {
            return None;
        }
        let local = (screen.truncate() + delta - self.pan) * view
            / (2. * distance() * self.zoom * view.min_element());
        let ray = self
            .rotation()
            .transpose()
            .transform_vector3(local.extend(-1.));
        let t = (point.z - eye.z) / ray.z;
        if !t.is_finite() || !(0.01..64.).contains(&t) || ray.z.abs() < 1e-5 {
            return None;
        }
        Some((eye + ray * t - point).truncate().extend(0.))
    }
}
impl Editor {
    pub fn drag_unit(&mut self, delta: Vec2, view: Vec2) {
        let (Some(i), Content::Scene { units, .. }) = (self.selected, &self.doc.content) else {
            return;
        };
        let point = units[i].position / self.doc.extent;
        if let Some(translation) = self.camera.drag_horizontal(point, delta, view) {
            self.translate(translation * self.doc.extent)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projected_drags_stay_on_authored_height_with_off_center_lens() {
        for perspective in [false, true] {
            let mut c = Camera {
                perspective,
                pitch: 0.88,
                yaw: 0.67,
                pan: Vec2::new(0.1, -0.04),
                ..Default::default()
            };
            let point = Vec3::new(-0.11, 0.16, 0.24);
            let delta = Vec2::new(0.15, -0.18);
            for view in [Vec2::new(1704., 904.), Vec2::new(764., 950.)] {
                let project = |c: &Camera, p| c.matrix(view).project_point3(p).truncate();
                let anchor = project(&c, point);
                c.zoom_at(anchor, 133.);
                assert!(anchor.abs_diff_eq(project(&c, point), 2e-6));
                let translation = c.drag_horizontal(point, delta, view).unwrap();
                assert_eq!(translation.z, 0.);
                assert!((anchor + delta).abs_diff_eq(project(&c, point + translation), 3e-6));
                c.pivot = point;
                c.pan = Vec2::ZERO;
                c.yaw += 0.31;
                assert!(project(&c, point).length() < 2e-6);
            }
        }
    }
    #[test]
    fn asset_orbit_resolves_thin_layers_and_agrees_with_picking() {
        let mut camera = Camera::default();
        camera.frame_asset([Vec3::splat(-0.5), Vec3::splat(0.5)]);
        let view = Vec2::new(1536., 1024.);
        for yaw in [0., 0.7, 1.2, 3.9] {
            camera.yaw = yaw;
            let matrix = camera.matrix(view);
            let along = camera.eye().truncate().normalize();
            let front = matrix.project_point3(along * 0.00001);
            let back = matrix.project_point3(Vec3::ZERO);
            assert!(front.z < back.z);
            let (near, _) = camera.map_ray(Vec2::ZERO, view);
            assert!(matrix.project_point3(near).z.abs() < 1e-5);
        }
    }

    #[test]
    fn fitted_corners_remain_visible_through_an_orbit() {
        let mut camera = Camera {
            perspective: true,
            pitch: 0.87,
            ..Default::default()
        };
        let half = Vec3::splat(0.345);
        camera.fit_radius(half.length());
        for yaw in 0..64 {
            camera.yaw = yaw as f32 * std::f32::consts::TAU / 64.;
            let vp = camera.matrix(Vec2::splat(512.));
            for corner in 0..8 {
                let sign = |mask| if corner & mask != 0 { 1. } else { -1. };
                let p = vp.project_point3(half * Vec3::new(sign(1), sign(2), sign(4)));
                assert!(p.truncate().abs().max_element() <= 0.941 && (0. ..=1.).contains(&p.z));
            }
        }
    }
    #[test]
    fn perspective_projects_45_degrees_and_converges_with_depth() {
        let c = Camera {
            perspective: true,
            ..Default::default()
        };
        let vp = c.matrix(Vec2::new(1600., 900.));
        let y = distance() * (45.0f32.to_radians() / 2.).tan();
        assert!((vp.project_point3(Vec3::Y * y).y - 1.).abs() < 1e-6);
        assert!(
            vp.project_point3(Vec3::new(0.22, 0., 0.25)).x
                > vp.project_point3(Vec3::new(0.22, 0., 0.)).x
        );
        assert_eq!(c.eye().w, 1.);
        assert_eq!(Camera::default().eye().w, 0.);
    }
}

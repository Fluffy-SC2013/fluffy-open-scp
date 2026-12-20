//! Perspective cameras for Z-up city snapshots. No window or clock dependency.

/// Positions use the same world coordinates as restored instance bounds.
#[derive(Clone, Copy, Debug)]
pub struct PerspectiveCamera {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub vertical_fov_degrees: f32,
    /// Rotation of the camera's right axis towards its up axis.
    pub roll_degrees: f32,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(v: [f32; 3]) -> Option<[f32; 3]> {
    let len = dot(v, v).sqrt();
    (len.is_finite() && len > 1e-6).then(|| v.map(|x| x / len))
}

impl PerspectiveCamera {
    /// Orbit a moving focus point along the shortest heading arc. Interpolate
    /// log distance so the apparent size changes by a consistent ratio per
    /// unit of progress. Quintic timing gives zero endpoint velocity and acceleration.
    pub fn dolly_to(self, end: Self, progress: f32) -> Option<Self> {
        if !(0.0..=1.0).contains(&progress) {
            return None;
        }
        let polar = |cam: Self| {
            let [x, y, z] = std::array::from_fn(|i| cam.eye[i] - cam.target[i]);
            let horizontal = x.hypot(y);
            (horizontal > 1e-6
                && cam.vertical_fov_degrees > 0.
                && cam.vertical_fov_degrees < 180.
                && cam.roll_degrees.is_finite()
                && horizontal.hypot(z).is_finite())
            .then(|| (horizontal.hypot(z).ln(), y.atan2(x), z.atan2(horizontal)))
        };
        let (r0, a0, h0) = polar(self)?;
        let (r1, a1, h1) = polar(end)?;
        if progress == 0. {
            return Some(self);
        }
        if progress == 1. {
            return Some(end);
        }
        let ease = |x: f32| x * x * x * (10. + x * (6. * x - 15.));
        let t = if progress <= 0.5 {
            ease(progress)
        } else {
            1. - ease(1. - progress)
        };
        let mix = |x: f32, y: f32| x * (1. - t) + y * t;
        let target = std::array::from_fn(|i| mix(self.target[i], end.target[i]));
        let radius = mix(r0, r1).exp();
        let delta = a1 - a0;
        let (sa, ca) = (a0 + t * delta.sin().atan2(delta.cos())).sin_cos();
        let (sh, ch) = mix(h0, h1).sin_cos();
        let axis = [ch * ca, ch * sa, sh];
        Some(Self {
            eye: std::array::from_fn(|i| target[i] + radius * axis[i]),
            target,
            vertical_fov_degrees: mix(self.vertical_fov_degrees, end.vertical_fov_degrees),
            roll_degrees: mix(self.roll_degrees, end.roll_degrees),
        })
    }

    /// Column-major CityPass matrix with near at 1 and far at 0.
    /// Compute reverse Z directly. Subtracting rounded clip coordinates
    /// would lose depth precision on nearly coincident facade panels.
    pub fn reversed_matrix(self, aspect: f32, near: f32, far: f32) -> Option<[f32; 16]> {
        let mut m = self.matrix(aspect, near, far)?;
        let d = near / (near - far);
        for i in [2, 6, 10] {
            m[i] = m[i + 1] * d;
        }
        m[14] = d * (m[15] - far);
        m.iter().all(|v| v.is_finite()).then_some(m)
    }
    /// Column-major CityPass matrix. WebGPU depth runs from 0 to 1.
    /// A vertical sightline has no defined heading and is rejected.
    pub fn matrix(self, aspect: f32, near: f32, far: f32) -> Option<[f32; 16]> {
        let fov = self.vertical_fov_degrees;
        if !(aspect.is_finite()
            && aspect > 0.
            && near > 0.
            && far > near
            && far.is_finite()
            && fov > 0.
            && fov < 180.)
        {
            return None;
        }
        let f = unit(std::array::from_fn(|i| self.target[i] - self.eye[i]))?;
        let r = unit([f[1], -f[0], 0.])?;
        let u = [r[1] * f[2], -r[0] * f[2], r[0] * f[1] - r[1] * f[0]];
        let (s, c) = self.roll_degrees.to_radians().sin_cos();
        let scale = 1. / (0.5 * fov.to_radians()).tan();
        let x = std::array::from_fn(|i| (c * r[i] + s * u[i]) * scale / aspect);
        let y = std::array::from_fn(|i| (c * u[i] - s * r[i]) * scale);
        let d = far / (far - near);
        let w = -dot(self.eye, f);
        let m = [
            x[0],
            y[0],
            d * f[0],
            f[0],
            x[1],
            y[1],
            d * f[1],
            f[1],
            x[2],
            y[2],
            d * f[2],
            f[2],
            -dot(self.eye, x),
            -dot(self.eye, y),
            d * (w - near),
            w,
        ];
        m.iter().all(|v| v.is_finite()).then_some(m)
    }
}

#[test]
fn projection() {
    let mut cam = PerspectiveCamera {
        eye: [3., 4., 5.],
        target: [3., 6., 5.],
        vertical_fov_degrees: 90.,
        roll_degrees: 0.,
    };
    let m = cam.matrix(2., 1., 10.).unwrap();
    let project = |x, y, z| {
        let p = |i: usize| m[i] * x + m[i + 4] * y + m[i + 8] * z + m[i + 12];
        [p(0) / p(3), p(1) / p(3), p(2) / p(3)]
    };
    for (pt, expected) in [
        (project(3., 5., 5.), [0., 0., 0.]),
        (project(23., 14., 15.), [1., 1., 1.]),
    ] {
        for i in 0..3 {
            assert!((pt[i] - expected[i]).abs() < 1e-5);
        }
    }
    assert!(cam.matrix(1., 2., 1.).is_none());
    cam.target = cam.eye;
    assert!(cam.matrix(1., 1., 10.).is_none());
}

#[test]
fn dolly_is_reversible_and_crosses_heading_seam() {
    let a = PerspectiveCamera {
        eye: [-100., 1., 0.],
        target: [0.; 3],
        vertical_fov_degrees: 50.,
        roll_degrees: 0.,
    };
    let b = PerspectiveCamera {
        eye: [-1., -0.01, 0.],
        ..a
    };
    let mid = a.dolly_to(b, 0.5).unwrap();
    assert!((mid.eye[0] + 10.).abs() < 0.001 && mid.eye[1].abs() < 0.001);
    for i in 0..=100 {
        let t = i as f32 / 100.;
        let forward = a.dolly_to(b, t).unwrap();
        let back = b.dolly_to(a, 1. - t).unwrap();
        for j in 0..3 {
            assert!((forward.eye[j] - back.eye[j]).abs() < 0.0002);
        }
    }
    assert!(a.dolly_to(b, 1.1).is_none());
    assert!(
        a.dolly_to(PerspectiveCamera { eye: [0.; 3], ..b }, 0.5)
            .is_none()
    );
}

#[test]
fn reverse_depth_preserves_close_facade_layers() {
    let c = PerspectiveCamera {
        eye: [0.; 3],
        target: [0., 1., 0.],
        vertical_fov_degrees: 48.,
        roll_degrees: 0.,
    };
    let m = c.reversed_matrix(16. / 9., 1., 50000.).unwrap();
    let depth = |d: f32| (m[6] * d + m[14]) / d;
    assert!((depth(1.) - 1.).abs() < 1e-6);
    assert!(depth(50000.).abs() < 1e-8);
    assert!(depth(500.) > depth(500.001));
}

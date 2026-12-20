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

//! Hit test the triangles emitted by view.wgsl::grid, from near to far.
//! The CPU reads the authoritative height buffer, never a GPU depth copy.
use super::*;

impl Camera {
    pub fn translate_on_plane(&self, delta: Vec2, view: Vec2, extent: f32) -> Vec3 {
        let local = delta * view * (extent / (2. * self.zoom * view.min_element()));
        let v = Vec2::new(local.x, local.y / self.pitch.cos());
        Vec2::from_angle(-self.yaw).rotate(v).extend(0.)
    }
}

impl Editor {
    pub fn terrain_cells(&self) -> u32 {
        if self.camera.pitch > 0. || self.camera.perspective {
            if self.map().is_some() {
                self.doc.size[0]
            } else {
                self.doc.size[0].min(640)
            }
        } else {
            1
        }
    }

    pub fn brush_hit(&self, ndc: Vec2, view: Vec2) -> Option<Vec2> {
        let n = self.terrain_cells();
        if n <= 1 || !matches!(self.doc.content, Content::Height { .. }) {
            return Some(self.pick(ndc, view));
        }
        let (near, far) = self.camera.map_ray(ndc, view);
        self.intersect_grid(near, far, n)
    }

    // MapViewer3D.vue::terrainHit / map-route-boundary.ts. Only a miss
    // may snap to the perimeter. The editor's sea plane is local Z = 0.
    pub(super) fn route_hit(&self, ndc: Vec2, view: Vec2) -> Option<Vec2> {
        let (near, far) = self.camera.map_ray(ndc, view);
        let span = self.doc.extent;
        let n = self.doc.size[0];
        if let Some(hit) = self.intersect_grid(near, far, n) {
            return Some((hit / n as f32 - 0.5) * span);
        }
        let ray = far - near;
        let t = -near.z / ray.z;
        if !t.is_finite() || t < 0. || ray.z.abs() < 1e-7 {
            return None;
        }
        let p = (near + ray * t).truncate() * span;
        let half = span * 0.5;
        let mut point = p.clamp(Vec2::splat(-half), Vec2::splat(half));
        if p == point {
            let axis = usize::from(p.y.abs() > p.x.abs());
            point[axis] = if p[axis] > 0. { half } else { -half };
        }
        point.is_finite().then_some(point)
    }

    fn intersect_grid(&self, near: Vec3, far: Vec3, n: u32) -> Option<Vec2> {
        let Content::Height { data, .. } = &self.doc.content else {
            return None;
        };
        let dim = Vec2::from_array(self.doc.size.map(|v| v as f32));
        let top = n as f32;
        let scale = dim.max_element() / dim;
        let start = (near.truncate() * scale + 0.5) * top;
        let ray = far - near;
        let step = ray.truncate() * scale * top;
        let mut t = 0f32;
        let mut end = 1f32;
        for i in 0..2 {
            if step[i].abs() <= 1e-7 {
                if !(0.0..=top).contains(&start[i]) {
                    return None;
                }
            } else {
                let a = -start[i] / step[i];
                let b = (top - start[i]) / step[i];
                t = t.max(a.min(b));
                end = end.min(a.max(b));
            }
        }
        if t > end {
            return None;
        }
        let mut cell = (start + step * t)
            .floor()
            .clamp(Vec2::ZERO, Vec2::splat(top - 1.))
            .as_ivec2();
        let advance = step.signum().as_ivec2();
        let height = |x: i32, y: i32| {
            // Match the shader's order of operations at non-integral LOD boundaries.
            let at =
                |k: i32, len: u32| ((k as f32 / top * len as f32) as u32).min(len - 1) as usize;
            let [w, h] = self.doc.size;
            let sample = data[at(y, h) * w as usize + at(x, w)] as f32;
            (sample / self.doc.scale - 1024. - self.doc.sea) / self.doc.extent
        };
        for _ in 0..=2 * n {
            if cell.min_element() < 0 || cell.max_element() >= n as i32 || t > end {
                break;
            }
            let next = |i: usize| {
                if step[i].abs() <= 1e-7 {
                    f32::INFINITY
                } else {
                    let edge = cell[i] + i32::from(step[i] > 0.);
                    (edge as f32 - start[i]) / step[i]
                }
            };
            let tx = next(0);
            let ty = next(1);
            let stop = tx.min(ty).min(end);
            let x = cell.x;
            let y = cell.y;
            let h00 = height(x, y);
            let h11 = height(x + 1, y + 1);
            let h10 = height(x + 1, y);
            let h01 = height(x, y + 1);
            let local = start + step * t - cell.as_vec2();
            let z = near.z + ray.z * t;
            let mut best = f32::INFINITY;
            for (upper, gradient) in [
                (true, Vec2::new(h11 - h01, h01 - h00)),
                (false, Vec2::new(h10 - h00, h11 - h10)),
            ] {
                let denom = ray.z - step.dot(gradient);
                if denom.abs() < 1e-9 {
                    continue;
                }
                let dt = (h00 + local.dot(gradient) - z) / denom;
                if dt < -1e-7 || dt > stop - t + 1e-7 {
                    continue;
                }
                let p = local + step * dt;
                if if upper {
                    p.y + 0.0001 >= p.x
                } else {
                    p.x + 0.0001 >= p.y
                } {
                    best = best.min(dt);
                }
            }
            if best.is_finite() {
                return Some(
                    ((start + step * (t + best)) / top * dim).clamp(Vec2::ZERO, dim - 0.001),
                );
            }
            if stop >= end {
                break;
            }
            if tx <= ty {
                cell.x += advance.x;
            }
            if ty <= tx {
                cell.y += advance.y;
            }
            t = stop;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn editor(n: usize) -> Editor {
        let mut ed = Editor::new(Document::height("grid".into(), n as u32, vec![1000; n * n]));
        ed.doc.scale = 1.;
        ed.doc.sea = -24.;
        ed.doc.extent = 128.;
        ed.camera.pitch = 0.89;
        ed.camera.yaw = 0.41;
        ed.camera.pan = Vec2::new(-0.14, 0.03);
        ed
    }
    #[test]
    fn angles_preserve_both_triangles_and_screen_motion() {
        let mut ed = editor(8);
        let Content::Height { data, .. } = &mut ed.doc.content else {
            unreachable!()
        };
        data[3 * 8 + 3] += 2;
        data[4 * 8 + 4] += 4;
        let view = Vec2::new(1270., 704.);
        for yaw in [0., 0.6, 1.5, 3., 4.2] {
            ed.camera.yaw = yaw;
            let vp = ed.camera.matrix(view);
            for point in [Vec2::new(3.2, 3.8), Vec2::new(3.8, 3.2), Vec2::splat(3.5)] {
                let f = point.fract();
                let h = (1. - f.max_element()) * 2. + f.min_element() * 4.;
                let projected = vp
                    .transform_point3((point / 8. - 0.5).extend(h / 128.))
                    .truncate();
                let hit = ed.brush_hit(projected, view).unwrap();
                assert!(hit.distance(point) < 0.0001, "{hit} != {point}");
            }
            let delta = Vec2::new(0.12, -0.08);
            let move3 = ed.camera.translate_on_plane(delta, view, 128.);
            assert!(
                vp.transform_vector3(move3 / 128.)
                    .truncate()
                    .distance(delta)
                    < 1e-5
            );
            assert_eq!(move3.z, 0.);
            assert!(ed.brush_hit(Vec2::splat(4.), view).is_none());
        }
    }
    #[test]
    fn steep_face_wins_over_hidden_valley() {
        let mut ed = editor(16);
        ed.camera.yaw = 0.;
        ed.camera.pitch = std::f32::consts::FRAC_PI_4;
        let Content::Height { data, .. } = &mut ed.doc.content else {
            unreachable!()
        };
        for x in 0..16 {
            data[5 * 16 + x] = 1040;
        }
        let view = Vec2::splat(500.);
        let hit = ed.brush_hit(ed.camera.pan, view).unwrap();
        // The camera looks from -Y. The ray along y + height = 8 first
        // intersects the front slope at y + 5*(y - 4) = 8.
        assert!((hit.y - 28. / 6.).abs() < 0.001, "{hit}");
    }
    #[test]
    fn tilted_large_terrain_input() {
        let ed = editor(4096);
        let view = Vec2::new(1920., 1080.);
        let mut times = Vec::new();
        for k in 0..240 {
            let p = Vec2::new(0.33 * k as f32 / 240., 0.);
            let ndc = ed
                .camera
                .matrix(view)
                .transform_point3(p.extend(0.))
                .truncate();
            let before = std::time::Instant::now();
            let hit = ed.brush_hit(ndc, view).unwrap();
            times.push(before.elapsed());
            assert!(hit.distance((p + 0.5) * 4096.) < 0.025, "{hit}");
        }
        times.sort();
        eprintln!(
            "4096 angled terrain hit median {:?} p95 {:?}",
            times[120], times[228]
        );
    }
}

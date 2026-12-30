//! decalSurface.ts pickSurface. Work on the exact framed model currently on
//! screen, including the selected LOD, camera pose and authored transform.
use super::*;

impl Stage {
    /// Authored world-space positions, using the same LOD and transforms as picking.
    pub fn building_triangles(&self) -> Option<Vec<[Vec3; 3]>> {
        let state = self.0.lock().ok()?;
        let Request(Source::Building(..), _, _) = state.last.as_ref()? else {
            return None;
        };
        let doc = &state.scene.as_ref()?.scene.editor.doc;
        let Content::Scene {
            building: Some(model),
            ..
        } = &doc.content
        else {
            return None;
        };
        Some(
            model
                .vertices
                .chunks_exact(3)
                .map(|tri| std::array::from_fn(|i| Vec3::from(tri[i].pos) * doc.extent))
                .collect(),
        )
    }

    pub fn building_hit(&self, pointer: Vec2) -> Option<[Vec3; 2]> {
        let state = self.0.lock().ok()?;
        let Request(Source::Building(..), _, [w, h]) = state.last.as_ref()? else {
            return None;
        };
        state
            .scene
            .as_ref()?
            .building_hit(pointer, Vec2::new(*w as f32, *h as f32))
    }
}
impl Renderer {
    pub(super) fn building_hit(&self, pointer: Vec2, viewport: Vec2) -> Option<[Vec3; 2]> {
        let editor = &self.scene.editor;
        let Content::Scene {
            building: Some(model),
            ..
        } = &editor.doc.content
        else {
            return None;
        };
        let inverse = editor.camera.matrix(viewport).inverse();
        let near = inverse.project_point3(pointer.extend(0.));
        let far = inverse.project_point3(pointer.extend(1.));
        let dir = (far - near).try_normalize()?;
        let mut distance = (far - near).length();
        let mut inward = None;
        for triangle in model.vertices.chunks_exact(3) {
            let a = Vec3::from(triangle[0].pos);
            let e1 = Vec3::from(triangle[1].pos) - a;
            let e2 = Vec3::from(triangle[2].pos) - a;
            let Some(mut z) = e1.cross(e2).try_normalize() else {
                continue;
            };
            let alignment = dir.dot(z);
            if !alignment.is_finite() || alignment.abs() < 1e-7 {
                continue;
            }
            let h = dir.cross(e2);
            let inv = e1.dot(h).recip();
            let origin = near - a;
            let u = origin.dot(h) * inv;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = origin.cross(e1);
            let v = dir.dot(q) * inv;
            if v < 0. || u + v > 1. {
                continue;
            }
            let t = e2.dot(q) * inv;
            if t >= 0. && t < distance {
                distance = t;
                if alignment < 0. {
                    z = -z;
                }
                inward = Some(z);
            }
        }
        Some([(near + dir * distance) * editor.doc.extent, inward?])
    }
}

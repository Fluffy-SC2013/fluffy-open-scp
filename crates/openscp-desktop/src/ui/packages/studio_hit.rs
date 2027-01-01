//! decalSurface.ts pickSurface. Work on the exact framed model currently on
//! screen, including the selected LOD, camera pose and authored transform.
use super::*;

impl Stage {
    /// Authored world-space positions, using the same LOD and transforms as picking.
    pub fn building_triangles(&self) -> Option<Arc<Vec<[Vec3; 3]>>> {
        let state = self.0.lock().ok()?;
        let Request(Source::Building(..), _, _, _) = state.last.as_ref()? else {
            return None;
        };
        state.animated_mesh.clone()
    }

    pub fn building_hit(&self, pointer: Vec2) -> Option<[Vec3; 2]> {
        let state = self.0.lock().ok()?;
        let Request(Source::Building(..), _, [w, h], _) = state.last.as_ref()? else {
            return None;
        };
        // During playback the renderer is owned by the worker between frames.
        // Hit-test its last displayed pose, never the new in-flight camera.
        if let Some(mesh) = &state.animated_mesh {
            let (camera, extent) = state.camera?;
            return hit(
                mesh.iter().copied(),
                camera * Mat4::from_scale(Vec3::splat(extent.recip())),
                1.,
                pointer,
            );
        }
        state
            .scene
            .as_ref()?
            .building_hit(pointer, Vec2::new(*w as f32, *h as f32))
    }
}
impl Renderer {
    pub(super) fn pick_mesh(&self) -> Option<Arc<Vec<[Vec3; 3]>>> {
        let Content::Scene {
            building: Some(model),
            ..
        } = &self.scene.editor.doc.content
        else {
            return None;
        };
        let extent = self.scene.editor.doc.extent;
        Some(Arc::new(
            model
                .vertices
                .chunks_exact(3)
                .map(|tri| std::array::from_fn(|i| Vec3::from(tri[i].pos) * extent))
                .collect(),
        ))
    }
    pub(super) fn building_hit(&self, pointer: Vec2, viewport: Vec2) -> Option<[Vec3; 2]> {
        let editor = &self.scene.editor;
        let Content::Scene {
            building: Some(model),
            ..
        } = &editor.doc.content
        else {
            return None;
        };
        hit(
            model
                .vertices
                .chunks_exact(3)
                .map(|tri| std::array::from_fn(|i| Vec3::from(tri[i].pos))),
            editor.camera.matrix(viewport),
            editor.doc.extent,
            pointer,
        )
    }
}
fn hit(
    mesh: impl Iterator<Item = [Vec3; 3]>,
    camera: Mat4,
    extent: f32,
    pointer: Vec2,
) -> Option<[Vec3; 2]> {
    let inverse = camera.inverse();
    let near = inverse.project_point3(pointer.extend(0.));
    let far = inverse.project_point3(pointer.extend(1.));
    let dir = (far - near).try_normalize()?;
    let mut distance = (far - near).length();
    let mut inward = None;
    for [a, b, c] in mesh {
        let e1 = b - a;
        let e2 = c - a;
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
    Some([(near + dir * distance) * extent, inward?])
}

// useEditorViewport.ts::resolveUnitId: intersect visible scene geometry first.
// The renderer moves to a worker during playback, so keep the projected decal
// triangles and one shared copy of each RW4 / marker template with the frame.
type Key = (String, usize);
struct Instance {
    key: Key,
    template: usize,
    matrix: Mat4,
    white: Option<bool>,
}
#[derive(Default)]
pub(super) struct Picking {
    templates: Vec<Arc<Vec<[Vec3; 3]>>>,
    prop_count: usize,
    cone_template: Option<usize>,
    instances: Vec<Instance>,
}
impl Picking {
    #[cfg(test)]
    pub(super) fn collect(doc: &crate::document::Document) -> Option<Self> {
        Self::updated(doc, None, &Default::default())
    }
    pub(super) fn updated(
        doc: &crate::document::Document,
        previous: Option<&Self>,
        delta: &super::updates::Changes,
    ) -> Option<Self> {
        let Content::Scene {
            json,
            units,
            props,
            decals,
            ..
        } = &doc.content
        else {
            return None;
        };
        let mut picks = Self::default();
        let mut counts = std::collections::HashMap::<&str, usize>::new();
        let keys: Vec<_> = json["units"]
            .as_array()?
            .iter()
            .map(|u| {
                let kind = u["kind"].as_str().unwrap_or_default();
                let n = counts.entry(kind).or_default();
                let key = (kind.to_owned(), *n);
                *n += 1;
                key
            })
            .collect();
        if let Some(props) = props {
            for (i, t) in props.templates.iter().enumerate() {
                if let Some(prior) = previous
                    .filter(|_| !delta.props)
                    .and_then(|p| p.templates.get(i))
                {
                    picks.templates.push(prior.clone());
                    continue;
                }
                picks.templates.push(Arc::new(
                    t.model
                        .vertices
                        .chunks_exact(3)
                        .map(|tri| std::array::from_fn(|i| Vec3::from(tri[i].pos)))
                        .collect(),
                ));
            }
            for (i, &slot) in props.slots.iter().enumerate() {
                let Some(slot) = slot else { continue };
                let template = props.templates.partition_point(|t| t.instances.end <= slot);
                if template >= props.templates.len() {
                    continue;
                }
                let mut matrix = Mat4::from_cols_array_2d(&props.matrix(slot, units, doc.extent));
                // w holds the tree and paint flags in the GPU instance stream.
                matrix.x_axis.w = 0.;
                matrix.y_axis.w = 0.;
                picks.instances.push(Instance {
                    key: keys[units[i].index].clone(),
                    template,
                    matrix,
                    white: Some(false),
                });
            }
        }
        picks.prop_count = picks.templates.len();
        for (i, d) in decals.iter().enumerate() {
            let template = picks.templates.len();
            let prior = previous
                .filter(|_| !delta.decals)
                .and_then(|p| p.templates.get(p.prop_count + i));
            picks.templates.push(prior.cloned().unwrap_or_else(|| {
                Arc::new(
                    d.vertices
                        .chunks_exact(3)
                        .map(|tri| {
                            std::array::from_fn(|i| Vec3::from(tri[i].position) / doc.extent)
                        })
                        .collect(),
                )
            }));
            picks.instances.push(Instance {
                key: ("decal".into(), d.index as usize),
                template,
                matrix: Mat4::IDENTITY,
                white: Some(false),
            });
        }
        let mut symbols = [None; 5];
        crate::gpu::preview_symbols(doc, |row, shape, white, matrix| {
            let template = *symbols[shape as usize].get_or_insert_with(|| {
                picks.templates.push(if shape == 0 {
                    cone_mesh().clone()
                } else {
                    Arc::new(symbol(shape))
                });
                picks.templates.len() - 1
            });
            picks.instances.push(Instance {
                key: keys[row].clone(),
                template,
                matrix,
                white: white.then_some(true),
            });
        });
        picks.cone_template = symbols[0];
        Some(picks)
    }
    pub(super) fn nearest(
        &self,
        camera: Mat4,
        pointer: Vec2,
        white: bool,
        effects: &[bool],
        frame: Vec2,
    ) -> Option<(Key, f32)> {
        self.instances
            .iter()
            .filter_map(|v| {
                if v.white.is_some_and(|w| w != white)
                    || (v.key.0 == "effect" && effects.get(v.key.1) == Some(&true))
                {
                    return None;
                }
                let depth = if Some(v.template) == self.cone_template {
                    cone_depth(v.matrix, camera, pointer, frame)?
                } else {
                    instance_depth(&self.templates[v.template], v.matrix, camera, pointer)?
                };
                Some((v.key.clone(), depth))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
}
impl Stage {
    pub fn scene_hit(&self, pointer: Vec2, model_selectable: bool) -> Option<Key> {
        let state = self.0.lock().ok()?;
        let Request(Source::Building(..), _, [w, h], _) = state.last.as_ref()? else {
            return None;
        };
        let (camera, extent) = state.camera?;
        let unit = state.picks.as_ref().and_then(|p| {
            p.nearest(
                camera,
                pointer,
                state.painted_white,
                &state.painted_effects,
                Vec2::new(*w as f32, *h as f32),
            )
        });
        if model_selectable
            && let Some(mesh) = state.animated_mesh.as_ref()
            && let Some([point, _]) = hit(
                mesh.iter().copied(),
                camera * Mat4::from_scale(Vec3::splat(extent.recip())),
                1.,
                pointer,
            )
            && unit
                .as_ref()
                .is_none_or(|(_, depth)| camera.project_point3(point / extent).z < *depth)
        {
            return Some(("model".into(), 0));
        }
        unit.map(|(k, _)| k)
    }
}
fn instance_depth(mesh: &[[Vec3; 3]], matrix: Mat4, camera: Mat4, pointer: Vec2) -> Option<f32> {
    let triangles = mesh
        .iter()
        .map(|tri| tri.map(|pt| matrix.transform_point3(pt)));
    let [point, _] = hit(triangles, camera, 1., pointer)?;
    Some(camera.project_point3(point).z)
}

// Both viewers use the same 24-sided marker. Close the wide rim for picking:
// a click from above must not pass through the mouth and hit the roof behind it.
fn cone_mesh() -> &'static Arc<Vec<[Vec3; 3]>> {
    static MESH: std::sync::OnceLock<Arc<Vec<[Vec3; 3]>>> = std::sync::OnceLock::new();
    MESH.get_or_init(|| {
        let mut mesh = symbol(0);
        for i in (1..mesh.len()).step_by(2) {
            let [_, a, b] = mesh[i];
            mesh.push([Vec3::Z * a.z, a, b]);
        }
        Arc::new(mesh)
    })
}

pub(in crate::ui::shell::packages::model) fn cone_depth(
    matrix: Mat4,
    camera: Mat4,
    pointer: Vec2,
    frame: Vec2,
) -> Option<f32> {
    // Reject distant markers before walking their triangles. A box crossing
    // the camera plane cannot be bounded by its projected corners.
    let half_pixel = frame.max(Vec2::ONE).recip();
    let clip = camera * matrix;
    let mut lo = Vec2::splat(f32::INFINITY);
    let mut hi = -lo;
    for i in 0..8 {
        let p = clip
            * Vec3::new(
                if i & 1 == 0 { -1. } else { 1. },
                if i & 2 == 0 { -1. } else { 1. },
                if i & 4 == 0 { 0. } else { 2.5 },
            )
            .extend(1.);
        if p.w <= 0. {
            lo = Vec2::NEG_INFINITY;
            hi = Vec2::INFINITY;
            break;
        }
        let xy = p.truncate().truncate() / p.w;
        lo = lo.min(xy);
        hi = hi.max(xy);
    }
    if pointer.cmplt(lo - half_pixel).any() || pointer.cmpgt(hi + half_pixel).any() {
        return None;
    }
    // Rasterization rounds projected edges to subpixels. Cover the clicked
    // pixel at the silhouette as well as its exact center.
    let depth = |p| instance_depth(cone_mesh(), matrix, camera, p);
    depth(pointer).or_else(|| {
        let other = Vec2::new(half_pixel.x, -half_pixel.y);
        [half_pixel, other, -half_pixel, -other]
            .into_iter()
            .find_map(|offset| depth(pointer + offset))
    })
}

// Vertex indexing from preview_layers.wgsl::symbol, including the +Y light
// box, 20x14 / 16x12 spheres and 24-sided cone. Shape 4 is Plan's decal plane.
fn symbol(shape: u32) -> Vec<[Vec3; 3]> {
    let (columns, rows) = match shape {
        1 => (20, 14),
        2 => (16, 12),
        3 => (6, 1),
        4 => (1, 1),
        _ => (24, 1),
    };
    (0..columns * rows * 2)
        .map(|tri| {
            std::array::from_fn(|corner| {
                let i = tri * 3 + corner;
                let face = i / 6;
                let k = i % 6;
                let x = usize::from(matches!(k, 1 | 2 | 4));
                let y = usize::from(k == 2 || k >= 4);
                if shape == 4 {
                    return Vec3::new(2. * x as f32 - 1., 2. * y as f32 - 1., 0.);
                }
                if shape == 3 {
                    let v = [(face % 2) as f32, x as f32, y as f32];
                    let a = 3 - face / 2;
                    return Vec3::new(v[a % 3], v[(a + 1) % 3], v[(a + 2) % 3])
                        - Vec3::new(0.5, 0., 0.5);
                }
                let a = (face % columns + x) as f32 * std::f32::consts::TAU / columns as f32;
                let (z, r) = if shape == 0 {
                    if y == 0 { (0., 0.001) } else { (2.5, 1.) }
                } else {
                    (((face / columns + y) as f32 / rows as f32 - 0.5) * std::f32::consts::PI)
                        .sin_cos()
                };
                Vec3::new(a.cos() * r, a.sin() * r, z)
            })
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn studio_pick_during_animation_uses_painted_frame() {
        let stage = Stage::default();
        {
            let mut s = stage.0.lock().unwrap();
            s.running = true;
            s.last = Some(Request(
                Source::Building(PathBuf::new(), Arc::new(vec![]), Value::Null, false),
                View::default(),
                [240, 240],
                None,
            ));
            s.camera = Some((Mat4::IDENTITY, 32.));
            s.animated_mesh = Some(Arc::new(vec![
                [
                    Vec3::new(-1., -1., 0.5),
                    Vec3::new(1., -1., 0.5),
                    Vec3::new(0., 1., 0.5),
                ]
                .map(|v| v * 32.),
            ]));
        }
        assert_eq!(
            stage.building_hit(Vec2::ZERO).unwrap()[0],
            Vec3::new(0., 0., 16.)
        );
        assert!(stage.building_hit(Vec2::ONE).is_none());
        assert_eq!(stage.building_triangles().unwrap()[0][0].z, 16.);
    }

    #[::core::prelude::v1::test]
    fn studio_selection_checks_cone_rims_and_playback_in_mixed_scene() {
        let kinds = ["prop", "effect", "spawner", "prop", "effect"];
        let units: Vec<_> = kinds.iter().enumerate().map(|(i,kind)|serde_json::json!({
            "kind":kind, "bin":3, "transform":{"matrix":[1,0,0,0,1,0,0,0,1,i as i32*4-8,0,1]}
        })).collect();
        let doc =
            crate::document::Document::scene("test".into(), serde_json::json!({"units":units}))
                .unwrap();
        let picks = Picking::collect(&doc).unwrap();
        let pick = |i: usize, effects: &[bool]| {
            picks
                .nearest(
                    Mat4::IDENTITY,
                    Vec2::new(i as f32 * 4. - 8. + 0.8, 0.) / doc.extent,
                    true,
                    effects,
                    Vec2::splat(2048.),
                )
                .map(|(key, _)| key)
        };
        for (i, kind) in kinds.into_iter().enumerate() {
            let ordinal = usize::from(i >= 3);
            assert_eq!(pick(i, &[]), Some((kind.to_owned(), ordinal)));
        }
        assert_eq!(pick(1, &[true, false]), None);
        assert_eq!(pick(4, &[true, false]), Some(("effect".to_owned(), 1)));
    }

    #[::core::prelude::v1::test]
    fn studio_viewport_triangle_depth_preserves_visible_unit_ordinals() {
        let doc=crate::document::Document::scene("test".into(),serde_json::json!({"units":[
            {"kind":"decal"},
            {"kind":"decal","scale":16,"transform":{"matrix":[1,0,0,0,1,0,0,0,1,0,0,15]}},
            {"kind":"decal","scale":16,"transform":{"matrix":[1,0,0,0,1,0,0,0,1,0,0,10]}},
            {"kind":"light","lightType":"Line","length":10,"transform":{"matrix":[1,0,0,0,1,0,0,0,1,0,0,4]}},
            {"kind":"pathPoint","point":[-5,0,3]}
        ]})).unwrap();
        let stage = Stage::default();
        let extent = doc.extent;
        let at = |x, y| Vec2::new(x, y) / extent;
        {
            let mut s = stage.0.lock().unwrap();
            s.last = Some(Request(
                Source::Building(PathBuf::new(), Arc::new(vec![]), Value::Null, false),
                View::default(),
                [600, 600],
                None,
            ));
            s.camera = Some((Mat4::IDENTITY, extent));
            s.painted_white = true;
            s.picks = Picking::collect(&doc).map(Arc::new);
            s.animated_mesh = Some(Arc::new(vec![
                [
                    Vec3::new(-1., -1., 0.01),
                    Vec3::new(1., -1., 0.01),
                    Vec3::new(0., 1., 0.01),
                ]
                .map(|v| v * extent),
            ]));
        }
        // Several anchors overlap. The click is >14 px from all of them.
        assert_eq!(
            stage.scene_hit(at(8., 1.), false),
            Some(("decal".into(), 2))
        );
        assert_eq!(stage.scene_hit(at(8., 1.), true), Some(("model".into(), 0)));
        assert_eq!(
            stage.scene_hit(at(0.2, 6.), false),
            Some(("light".into(), 0))
        );
        assert_eq!(
            stage.scene_hit(at(-4., 0.), false),
            Some(("pathPoint".into(), 0))
        );
        stage.0.lock().unwrap().painted_white = false;
        assert_eq!(stage.scene_hit(at(8., 1.), false), None);
        assert_eq!(stage.scene_hit(at(0.2, 6.), false), None);
        assert_eq!(
            stage.scene_hit(at(-4., 0.), false),
            Some(("pathPoint".into(), 0))
        );
    }
}

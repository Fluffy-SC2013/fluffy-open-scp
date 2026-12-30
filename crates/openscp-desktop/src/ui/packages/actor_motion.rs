//! Native actor clips. Sync the head attachment position after sampling
//! the body, while retaining the head's own orientation and scale.
use super::*;
use glam::Mat4;
use sc_exporter::SkinData;

pub(in crate::ui::shell::packages) struct Mesh {
    pub indices: Vec<u32>,
    pub skin: Option<SkinData>,
    pub is_head: bool,
}
#[derive(Default)]
pub(in crate::ui::shell::packages) struct Rig {
    pub meshes: Vec<Mesh>,
    pub durations: Vec<f32>,
    pub joint: Option<usize>,
    pub head_bind: Vec3,
    pub extent: f32,
}

pub(super) struct ActorMotion {
    rig: Arc<Rig>,
    vertices: Vec<document::Vertex>,
    last: motion::Pose,
}

impl Panel {
    pub(in crate::ui::shell::packages) fn actor_controls(
        &self,
        p: Palette,
        cx: &Context<Studio>,
    ) -> Div {
        if self.viewer.motion.enabled() {
            motion::controls(self, p, cx)
        } else {
            muted(
                p,
                p.language.t(
                    "此模型未提供可播放的原始动画，保持静止。",
                    "This model provides no playable native animation and remains static.",
                ),
            )
        }
    }

    pub(in crate::ui::shell::packages) fn attach_actor(&mut self, rig: Arc<Rig>) {
        let Some(scene) = &mut self.engine else {
            return;
        };
        self.viewer.motion.actor(&rig.durations);
        scene.actor = Some(ActorMotion {
            rig,
            vertices: Vec::new(),
            last: None,
        });
    }
}

impl ActorMotion {
    pub(super) fn render(
        &mut self,
        pose: motion::Pose,
        doc: &document::Document,
        gpu: &Gpu,
        painter: &mut Painter,
    ) {
        if pose == self.last {
            return;
        }
        self.last = pose;
        let Some((clip, ratio)) = pose else { return };
        let Content::Scene {
            building: Some(model),
            ..
        } = &doc.content
        else {
            return;
        };
        let time = ratio * self.rig.durations[clip];
        let mut offset = None;
        for (mesh, part) in self.rig.meshes.iter().zip(&model.parts) {
            let start = part.range.start as usize;
            let rest = &model.vertices[start..part.range.end as usize];
            let joints = mesh.skin.as_ref().and_then(|s| {
                let c = s.clips.get(clip)?;
                let end = c
                    .tracks
                    .iter()
                    .flat_map(|t| &t.times)
                    .copied()
                    .fold(0., f32::max);
                (end > 0.).then(|| motion::sample_skin(s, clip, time % end))
            });
            if !mesh.is_head
                && offset.is_none()
                && let Some(joint) = self.rig.joint
                && let Some(matrix) = joints.as_ref().and_then(|j| j.get(joint))
            {
                offset = Some(matrix.transform_point3(self.rig.head_bind));
            }
            let bind = if mesh.is_head {
                self.rig.head_bind
            } else {
                Vec3::ZERO
            };
            let head = if mesh.is_head {
                offset.unwrap_or(bind)
            } else {
                Vec3::ZERO
            };
            self.vertices.clear();
            self.vertices.extend_from_slice(rest);
            for (v, &i) in self.vertices.iter_mut().zip(&mesh.indices) {
                let matrix = match (&mesh.skin, &joints) {
                    (Some(s), Some(j)) => motion::blend(s, j, i as usize).unwrap_or(Mat4::IDENTITY),
                    _ => Mat4::IDENTITY,
                };
                let p = Vec3::from(v.pos) * self.rig.extent - bind;
                v.pos = ((matrix.transform_point3(p) + head) / self.rig.extent).into();
                v.normal = matrix.transform_vector3(v.normal.into()).into();
            }
            painter.animate_mesh(gpu, start, &self.vertices, None);
        }
    }
}

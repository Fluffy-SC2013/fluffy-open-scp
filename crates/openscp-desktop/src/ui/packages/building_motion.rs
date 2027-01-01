//! BuildingAnimationViewport and animationScene, evaluated on the preview
//! worker. The static document remains the bind pose for every seek/reset.
use super::*;
use crate::document::{Document, Vertex};
use glam::{Mat4, Quat};
use gpui_component::{
    Sizable,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
    switch::Switch,
};
use openscp_app::building_animation_preview::native::Program;
use sc_exporter::SkinData;
use std::time::Instant;

pub(super) type Pose = Option<(usize, f32)>;

struct Stream {
    offset: u64,
    vertices: Vec<Vertex>,
    material: Vec<[f32; 9]>,
    matrices: Vec<Option<Mat4>>,
    dirty: bool,
}

pub(super) struct Animator {
    program: Program,
    streams: Vec<Stream>,
    last: Pose,
}

pub(super) fn prepare(panel: &mut Panel, program: Option<Program>) {
    let Some(scene) = &mut panel.engine else {
        return;
    };
    let Content::Scene {
        building: Some(model),
        ..
    } = &scene.editor.doc.content
    else {
        return;
    };
    let Some(program) = program else {
        return;
    };
    if model.parts.len() != program.meshes.len() {
        return;
    }
    let mut offset = 0;
    let mut streams = Vec::new();
    for (part, mesh) in model.parts.iter().zip(&program.meshes) {
        if part.range.len() != mesh.indices.len() {
            return;
        }
        streams.push(Stream {
            offset,
            vertices: Vec::new(),
            material: Vec::new(),
            matrices: Vec::new(),
            dirty: false,
        });
        offset += if let Some(layer) = &part.facade {
            if layer.vertices.len() != part.range.len() {
                return;
            }
            std::mem::size_of_val(layer.vertices.as_slice())
        } else if let Some(layer) = &part.texture {
            std::mem::size_of_val(layer.uv.as_slice())
        } else {
            0
        } as u64;
    }
    panel.viewer.motion.clips = program
        .clips
        .iter()
        .map(|c| (c.id, c.resource, c.duration()))
        .collect();
    scene.animator = Some(Animator {
        program,
        streams,
        last: None,
    });
}

// packedVertexMotion.ts: keep the quantized axis intact. The source shader
// uses a pair of scaled cross products, not a normalized quaternion.
fn packed_transform((axis, pa): ([u8; 4], [i16; 4]), values: [f32; 4]) -> Option<Mat4> {
    let time = *values.get(axis[3] as usize)?;
    if time == 0. {
        return None;
    }
    let a = Vec3::new(axis[0] as f32, axis[1] as f32, axis[2] as f32) / 127. - Vec3::ONE;
    let pivot = Vec3::new(pa[0] as f32, pa[1] as f32, pa[2] as f32) / 64.;
    if a.length_squared() < 0.5 {
        return (pivot != Vec3::ZERO).then(|| Mat4::from_translation(pivot * time));
    }
    if pa[3] == 0 {
        return None;
    }
    let (s, c) = (pa[3] as f32 * (16. / 32768.) * time).sin_cos();
    let q = a * (std::f32::consts::SQRT_2 * s);
    let w = std::f32::consts::SQRT_2 * c;
    let rotate = |v: Vec3| v + q.cross(q.cross(v) + v * w);
    Some(Mat4::from_cols(
        rotate(Vec3::X).extend(0.),
        rotate(Vec3::Y).extend(0.),
        rotate(Vec3::Z).extend(0.),
        (pivot - rotate(pivot)).extend(1.),
    ))
}

fn rotation(r: [f32; 4]) -> Quat {
    let q = Quat::from_array(r);
    if q.length_squared() > f32::EPSILON {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

// GLTFLoader's default LINEAR interpolation. Compose hierarchy in source
// order independently of whether a parent's index precedes its children.
pub(super) fn sample_skin(skin: &SkinData, clip: usize, time: f32) -> Vec<Mat4> {
    let mut local: Vec<_> = (0..skin.joint_count)
        .map(|i| {
            Mat4::from_scale_rotation_translation(
                skin.node_s[i].into(),
                rotation(skin.node_r[i]),
                skin.node_t[i].into(),
            )
        })
        .collect();
    for t in &skin.clips[clip].tracks {
        let end = t
            .times
            .partition_point(|key| *key <= time)
            .min(t.times.len() - 1);
        let start = end.saturating_sub(1);
        let dt = t.times[end] - t.times[start];
        let alpha = if dt > 0. {
            ((time - t.times[start]) / dt).clamp(0., 1.)
        } else {
            0.
        };
        let lerp = |a: &[[f32; 3]]| Vec3::from(a[start]).lerp(a[end].into(), alpha);
        let scale = if t.has_scale {
            lerp(&t.s)
        } else {
            skin.node_s[t.joint].into()
        };
        let q = rotation(t.r[start]).slerp(rotation(t.r[end]), alpha);
        local[t.joint] = Mat4::from_scale_rotation_translation(scale, q, lerp(&t.t));
    }
    (0..skin.joint_count)
        .map(|i| {
            let mut parent = skin.parent[i];
            let mut world = local[i];
            for _ in 0..skin.joint_count {
                if parent < 0 {
                    break;
                }
                let j = parent as usize;
                world = local[j] * world;
                parent = skin.parent[j];
            }
            world * Mat4::from_cols_slice(&skin.inverse_bind[16 * i..16 * (i + 1)])
        })
        .collect()
}

pub(super) fn blend(skin: &SkinData, joints: &[Mat4], index: usize) -> Option<Mat4> {
    let mut matrix = Mat4::ZERO;
    for i in index * 4..index * 4 + 4 {
        let weight = skin.v_weights[i];
        if weight > 0. {
            matrix += joints[skin.v_joints[i] as usize] * weight;
        }
    }
    (matrix != Mat4::ZERO && matrix.is_finite()).then_some(matrix)
}

impl Animator {
    pub(super) fn render(&mut self, pose: Pose, doc: &Document, gpu: &Gpu, painter: &mut Painter) {
        if pose == self.last {
            return;
        }
        self.last = pose;
        let Content::Scene {
            building: Some(model),
            ..
        } = &doc.content
        else {
            return;
        };
        let active = pose.and_then(|(index, ratio)| {
            let clip = self.program.clips.get(index)?;
            let (time, values) = clip.sample(ratio);
            Some((clip, time.max(0.), values))
        });
        for (i, stream) in self.streams.iter_mut().enumerate() {
            let mesh = &self.program.meshes[i];
            let part = &model.parts[i];
            let range = part.range.start as usize..part.range.end as usize;
            let rest = &model.vertices[range.clone()];
            let tangents = part.facade.as_ref().map(|f| f.vertices.as_slice());
            let previous = stream.dirty;
            stream.dirty = false;
            if let Some((clip, time, values)) = active {
                let skin = clip.skins[i].as_ref();
                if mesh.packed.is_some() || skin.is_some() {
                    let joints = skin.map(|s| sample_skin(s, 0, time));
                    // A mesh is indexed in RW4 and triangle-expanded in the
                    // viewer. Reuse scratch space across frames.
                    let matrices = &mut stream.matrices;
                    matrices.clear();
                    if let Some(keys) = &mesh.packed {
                        matrices.extend(keys.iter().map(|key| packed_transform(*key, values)));
                    } else if let (Some(s), Some(joints)) = (skin, &joints) {
                        matrices.extend((0..s.v_joints.len() / 4).map(|j| blend(s, joints, j)));
                    }
                    if matrices.iter().any(Option::is_some) {
                        stream.vertices.clear();
                        stream.vertices.extend_from_slice(rest);
                        if let Some(data) = tangents {
                            stream.material.clear();
                            stream.material.extend_from_slice(data);
                        }
                        for (v, &index) in mesh.indices.iter().enumerate() {
                            let Some(Some(matrix)) = matrices.get(index as usize) else {
                                continue;
                            };
                            let vertex = &mut stream.vertices[v];
                            vertex.pos = (matrix
                                .transform_point3(Vec3::from(vertex.pos) * doc.extent)
                                / doc.extent)
                                .into();
                            vertex.normal = matrix.transform_vector3(vertex.normal.into()).into();
                            if tangents.is_some() {
                                let attrs = &mut stream.material[v];
                                let t = matrix.transform_vector3(Vec3::from_slice(&attrs[6..]));
                                attrs[6..].copy_from_slice(&t.to_array());
                            }
                        }
                        #[cfg(test)]
                        eprintln!(
                            "Pose {pose:?} mesh {i} time {time:?} slots {values:?}, {} moved vertices",
                            stream
                                .vertices
                                .iter()
                                .zip(rest)
                                .filter(|(a, b)| a.pos != b.pos)
                                .count()
                        );
                        painter.animate_mesh(
                            gpu,
                            range.start,
                            &stream.vertices,
                            tangents.map(|_| (stream.offset, stream.material.as_slice())),
                        );
                        stream.dirty = true;
                    }
                }
            }
            if previous && !stream.dirty {
                painter.animate_mesh(gpu, range.start, rest, tangents.map(|t| (stream.offset, t)));
            }
        }
    }
}

use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};

#[derive(Default)]
pub(super) struct Playback {
    clips: Vec<(u32, Option<u32>, f32)>,
    index: usize,
    ratio: f32,
    clock: Option<Instant>,
    slider: Option<Entity<SliderState>>,
    looping: bool,
}

impl Playback {
    #[cfg(all(
        test,
        feature = "overview-tests",
        feature = "shell-smoke",
        debug_assertions
    ))]
    pub(super) fn test_clip(&mut self) {
        self.clips.push((1, None, 2.));
    }
    pub(super) fn actor(&mut self, durations: &[f32]) {
        self.clips = durations
            .iter()
            .copied()
            .enumerate()
            .map(|(i, d)| ((i + 1) as u32, None, d))
            .collect();
        self.looping = true;
        self.play();
    }
    pub(super) fn available(&self) -> bool {
        !self.looping && !self.clips.is_empty()
    }
    pub(super) fn enabled(&self) -> bool {
        self.looping || self.slider.is_some()
    }
    pub(super) fn playing(&self) -> bool {
        self.clock.is_some()
    }

    pub(super) fn stop(&mut self) {
        if self.looping {
            return;
        }
        self.clock = None;
        self.ratio = 0.;
        self.index = 0;
        self.slider = None;
    }

    fn toggle(&mut self, enabled: bool, cx: &mut Context<Studio>) {
        self.stop();
        if !enabled || self.clips.is_empty() {
            return;
        }
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(1.)
                .step(0.01)
                .default_value(0.)
        });
        cx.subscribe(
            &slider,
            |s, slider, SliderEvent::Change(value): &SliderEvent, cx| {
                if s.shell
                    .browser
                    .deck
                    .model
                    .as_ref()
                    .and_then(|m| m.viewer.motion.slider.as_ref())
                    == Some(&slider)
                {
                    s.package_camera(
                        |m| {
                            m.viewer.motion.clock = None;
                            m.viewer.motion.ratio = value.start().clamp(0., 1.);
                        },
                        cx,
                    )
                }
            },
        )
        .detach();
        self.slider = Some(slider);
        self.play();
    }

    fn play(&mut self) {
        if self.ratio >= 1. {
            self.ratio = 0.
        }
        self.clock = Some(Instant::now());
    }

    pub(super) fn sample(&mut self) -> Pose {
        if !self.enabled() {
            return None;
        }
        let (_, _, duration) = *self.clips.get(self.index)?;
        if let Some(last) = self.clock {
            let now = Instant::now();
            let delta = now.duration_since(last).as_secs_f32();
            if self.looping {
                self.ratio = if duration > 0. {
                    (self.ratio + delta.min(0.1) / duration).fract()
                } else {
                    0.
                };
            } else {
                self.ratio = (self.ratio + delta / duration).min(1.);
            }
            self.clock = (self.ratio < 1.).then_some(now);
        }
        Some((self.index, self.ratio))
    }
}

pub(super) fn toggle(m: &Panel, p: Palette, cx: &Context<Studio>) -> Div {
    row()
        .gap_1()
        .flex_none()
        .px_1()
        .text_size(px(12.))
        .text_color(rgb(p.muted))
        .child(
            div()
                .debug_selector(|| "asset-building-animation".into())
                .child(
                    Switch::new("building-animation")
                        .small()
                        .checked(m.viewer.motion.enabled())
                        .on_click(cx.listener(|s, on: &bool, _, cx| {
                            if let Some(m) = &mut s.shell.browser.deck.model {
                                m.viewer.motion.toggle(*on, cx);
                                if *on {
                                    m.viewer.visible[asset::Layer::Model as usize] = true;
                                }
                                s.render_package_camera(cx);
                                cx.notify();
                            }
                        })),
                ),
        )
        .child(p.language.t("动画", "Animation"))
}

// One control strip inside the existing viewer. Scrubbing pauses the clip,
// playback stops on the final frame and another Play restarts at frame zero.
pub(super) fn controls(m: &Panel, p: Palette, cx: &Context<Studio>) -> Div {
    let a = &m.viewer.motion;
    let l = p.language;
    let mut bar = deck::toolbar(p)
        .bg(rgb(p.surface))
        .gap_2()
        .text_size(px(12.));
    let (id, resource, _) = a.clips[a.index];
    if a.clips.len() > 1 {
        let actor = a.looping;
        let label = move |id: u32| {
            if actor {
                id.to_string()
            } else {
                format!("0x{id:08X}")
            }
        };
        let clips = a.clips.clone();
        let owner = cx.weak_entity();
        let serial = m.serial.clone();
        let select = Button::new("building-motion-clip").map(crate::ui::pressable)
            .small()
            .label(format!(
                "{}   {}",
                if actor {
                    l.t("原始动画片段", "Native animation clip")
                } else {
                    l.t("动画片段", "Clip")
                },
                label(id)
            ))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (index, (id, _, _)) in clips.iter().enumerate() {
                    let owner = owner.clone();
                    let serial = serial.clone();
                    menu = menu.item(PopupMenuItem::new(label(*id)).on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |s, cx| {
                            if !s.shell.browser.deck.model.as_ref().is_some_and(|v| {
                                Arc::ptr_eq(&v.serial, &serial) && v.viewer.motion.enabled()
                            }) {
                                return;
                            }
                            s.package_camera(
                                |m| {
                                    let a = &mut m.viewer.motion;
                                    a.index = index;
                                    a.ratio = 0.;
                                    a.play();
                                },
                                cx,
                            )
                        });
                    }));
                }
                menu
            });
        bar = bar.child(select);
    }
    let Some(slider) = &a.slider else {
        return bar.child(muted(
            p,
            l.t("循环播放原始动画（共 {n} 段）；片段序号不代表已解析场景动作名称。","Looping native animation ({n} clips). Clip numbers are not resolved scene action names.").replace("{n}",&a.clips.len().to_string()),
        ));
    };
    let label = resource.map_or_else(
        || l.t("动画进度", "Progress").to_string(),
        |key| format!("{} 0x{key:08X}", l.t("资源量", "Resource")),
    );
    let ratio = a.ratio;
    let state = slider.clone();
    let sync = canvas(
        |_, _, _| (),
        move |_, _, w, cx| {
            if (state.read(cx).value().start() - ratio).abs() > 0.0001 {
                w.defer(cx, move |w, cx| {
                    state.update(cx, |v, cx| v.set_value(ratio, w, cx))
                });
            }
        },
    )
    .absolute()
    .size_full();
    bar.child(muted(p, label))
        .child(
            div()
                .relative()
                .flex_1()
                .min_w(px(72.))
                .child(sync)
                .child(Slider::new(slider)),
        )
        .child(muted(p, format!("{:.0}%", ratio * 100.)).w(px(36.)))
        .child(ctl(
            "building-play",
            if a.playing() {
                l.t("暂停", "Pause")
            } else {
                l.t("播放", "Play")
            },
            false,
            cx,
            |s, _, cx| {
                s.package_camera(
                    |m| {
                        let a = &mut m.viewer.motion;
                        if a.playing() {
                            a.clock = None;
                        } else if a.enabled() {
                            a.play();
                        }
                    },
                    cx,
                )
            },
        ))
}

#[cfg(test)]
mod tests {
    use super::{Mat4, Quat, SkinData, Vec3, blend, packed_transform, sample_skin};

    #[test]
    fn building_motion_packed_channel_rotation_and_translation() {
        let slot = ([127, 127, 127, 2], [64, -32, 128, 0]);
        assert!(packed_transform(slot, [1., 0., 0., 0.]).is_none());
        let half = packed_transform(slot, [0., 0., 0.5, 0.]).unwrap();
        assert_eq!(half.transform_point3(Vec3::ZERO), Vec3::new(0.5, -0.25, 1.));
        let r = packed_transform(([127, 127, 254, 0], [64, 0, 0, 1608]), [1., 0., 0., 0.]).unwrap();
        assert!((r.transform_point3(2. * Vec3::X) - Vec3::new(1., 1., 0.)).length() < 0.001);
        assert!((r.transform_vector3(Vec3::X) - Vec3::Y).length() < 0.001);
    }

    #[test]
    fn building_motion_parent_track_moves_weighted_child_in_bind_space() {
        let track = sc_exporter::AnimTrack {
            joint: 1,
            times: vec![0., 2.],
            t: vec![[0.; 3], [2., 0., 0.]],
            r: vec![Quat::IDENTITY.to_array(); 2],
            s: vec![[1.; 3]; 2],
            has_scale: false,
            times_offset: 0,
            time_min: 0.,
            time_max: 2.,
            t_offset: 0,
            r_offset: 0,
            s_offset: 0,
        };
        let mut clip = sc_exporter::AnimClip::default();
        clip.tracks.push(track);
        let skin = SkinData {
            joint_count: 2,
            parent: vec![1, -1],
            inverse_bind: [
                Mat4::from_translation(-Vec3::Z).to_cols_array(),
                Mat4::IDENTITY.to_cols_array(),
            ]
            .concat(),
            node_t: vec![Vec3::Z.to_array(), [0.; 3]],
            node_r: vec![Quat::IDENTITY.to_array(); 2],
            node_s: vec![[1.; 3]; 2],
            v_joints: vec![0, 1, 0, 0],
            v_weights: vec![0.75, 0.25, 0., 0.],
            clips: vec![clip],
        };
        let pose = blend(&skin, &sample_skin(&skin, 0, 1.), 0).unwrap();
        assert_eq!(pose.transform_point3(Vec3::ZERO), Vec3::X);
    }
}

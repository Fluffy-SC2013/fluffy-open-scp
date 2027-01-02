//! PropertyEditorViewport.vue, viewport-tools, LOD tiles, light controls and tool rail.
use super::*;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
use gpui_component::tooltip::Tooltip;
const INITIAL: [f32; 3] = [45., 55., 1.];
#[derive(Default)]
pub(super) struct Tools {
    panel: Option<usize>,
    pub(super) mode: usize,
    pub(super) gesture: Option<gizmo::Drag>,
}
#[derive(IntoElement)]
struct LightSlider {
    index: usize,
    value: f32,
    owner: WeakEntity<Studio>,
}
impl RenderOnce for LightSlider {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let i = self.index;
        let [min, max, step] = [[0., 360., 1.], [5., 175., 1.], [0., 2., 0.05]][i];
        let bound = w.use_keyed_state(("scene-light", i), cx, |_, cx| {
            let entity = cx.new(|_| {
                SliderState::new()
                    .min(min)
                    .max(max)
                    .step(step)
                    .default_value(self.value)
            });
            cx.subscribe(
                &entity,
                move |_: &mut Entity<SliderState>, _, SliderEvent::Change(v): &SliderEvent, cx| {
                    let _ = self.owner.update(cx, |s, cx| {
                        if let Some(b) = s.shell.flow.behavior.as_mut() {
                            b.assets.camera.light.get_or_insert(INITIAL)[i] = v.start();
                            cx.notify()
                        }
                    });
                },
            )
            .detach();
            entity
        });
        let entity = bound.read(cx).clone();
        if entity.read(cx).value().start() != self.value {
            entity.update(cx, |s, cx| s.sync_value(self.value, cx));
        }
        Slider::new(&entity)
    }
}
fn icon(
    i: usize,
    label: &'static str,
    name: &str,
    active: bool,
    p: Palette,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    row()
        .id(("studio-viewport-icon", i))
        .debug_selector(move || format!("studio-viewport-icon-{i}"))
        .size(px(if i >= 4 { 30. } else { 26. }))
        .justify_center()
        .cursor_pointer()
        .map(crate::ui::pressable)
        .rounded(px(4.))
        .bg(rgb(if active { p.active } else { p.surface }))
        .text_color(rgb(if active { p.ink } else { p.muted }))
        .border_1()
        .border_color(rgb(p.line))
        .hover(|d| d.bg(rgb(p.active)).text_color(rgb(p.ink)))
        .child(asset_icon(name, if i >= 4 { 14. } else { 13. }))
        .tooltip(move |w, cx| {
            Tooltip::new(label)
                .rounded(crate::ui::control_radius())
                .build(w, cx)
        })
        .on_click(cx.listener(move |s, _, w, cx| {
            s.focus.focus(w);
            s.edit_behavior(cx, |b, _| {
                let a = &mut b.assets;
                match i {
                    0..=2 => a.tools.panel = (a.tools.panel != Some(i)).then_some(i),
                    3 => {
                        a.camera = View {
                            light: a.camera.light,
                            ..View::default()
                        };
                        a.tools.panel = None;
                    }
                    _ => {
                        a.tools.mode = i - 4;
                        a.tools.gesture = None;
                        a.tools.panel = None;
                        if i != 4 {
                            a.inspector.tab = 1;
                        }
                    }
                }
            })
        }))
}
pub(super) fn controls(
    mut stage: Div,
    b: &Behaviors,
    p: Palette,
    level: usize,
    lods: &[Value],
    cx: &Context<Studio>,
) -> Div {
    let a = &b.assets;
    let l = p.language;
    let captions = [
        l.t("切换模型层级", "Switch LOD"),
        l.t("光照控制", "Lighting"),
        l.t("模型信息", "Model information"),
        l.t("重置视角", "Reset camera"),
    ];
    let mut top = row()
        .absolute()
        .top(px(10.))
        .right(px(10.))
        .gap_1()
        .occlude();
    for (i, glyph) in ["Layers", "Lightbulb", "Info", "RotateCcw"]
        .iter()
        .enumerate()
    {
        top = top.child(icon(i, captions[i], glyph, a.tools.panel == Some(i), p, cx))
    }
    stage = stage.child(top);
    if a.native.is_none() && !a.locked {
        let mut rail = stack()
            .absolute()
            .top(relative(0.5))
            .mt(px(-66.))
            .right(px(10.))
            .gap_1()
            .occlude();
        for (i, (glyph, label)) in [
            ("MousePointer2", l.t("选择 (Esc)", "Select (Esc)")),
            ("Move", l.t("移动 (G)", "Translate (G)")),
            ("RotateCw", l.t("旋转 (R)", "Rotate (R)")),
            ("Expand", l.t("缩放 (S)", "Scale (S)")),
        ]
        .into_iter()
        .enumerate()
        {
            rail = rail.child(icon(i + 4, label, glyph, a.tools.mode == i, p, cx))
        }
        stage = stage.child(rail);
    }
    if let Some(which) = a.tools.panel {
        let mut card = panel(p)
            .w(px(264.))
            .max_w_full()
            .gap_2()
            .p_3()
            .occlude()
            .child(
                row()
                    .justify_between()
                    .child(heading(captions[which]))
                    .child(
                        row()
                            .id("studio-close-tools")
                            .cursor_pointer()
                            .map(crate::ui::pressable)
                            .size(px(22.))
                            .justify_center()
                            .child(asset_icon("X", 14.))
                            .tooltip(move |w, cx| {
                                Tooltip::new(l.t("关闭", "Close"))
                                    .rounded(crate::ui::control_radius())
                                    .build(w, cx)
                            })
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.edit_behavior(cx, |b, _| b.assets.tools.panel = None)
                            })),
                    ),
            );
        match which {
            0 => {
                for start in [0, 2] {
                    let mut r = row().gap_2();
                    for i in start..start + 2 {
                        let exists = i == 0
                            || (a.native.is_none()
                                && lods.get(i - 1).is_some_and(|s| s.is_string()));
                        let tile = row()
                            .h(px(56.))
                            .min_w_0()
                            .flex_1()
                            .justify_center()
                            .gap_1()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgb(if level == i { p.brand } else { p.line }))
                            .child(format!("LOD{}", i + 1));
                        r = if exists {
                            r.child(
                                tile.id(("preview-lod", i))
                                    .cursor_pointer()
                                    .map(crate::ui::pressable)
                                    .hover(|d| d.bg(rgb(p.active)))
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.edit_behavior(cx, |b, _| {
                                            b.assets.lod = i;
                                            b.assets.tools.panel = None
                                        })
                                    })),
                            )
                        } else {
                            r.child(tile.opacity(0.55).child(muted(p, l.t("缺失", "Missing"))))
                        };
                    }
                    card = card.child(r);
                }
            }
            1 => {
                let v = a.camera.light.unwrap_or(INITIAL);
                for (i, label) in [
                    l.t("方位角", "Azimuth"),
                    l.t("仰角", "Elevation"),
                    l.t("亮度", "Brightness"),
                ]
                .into_iter()
                .enumerate()
                {
                    card = card.child(
                        row()
                            .gap_2()
                            .child(muted(p, label).w(px(67.)))
                            .child(div().flex_1().child(LightSlider {
                                index: i,
                                value: v[i],
                                owner: cx.weak_entity(),
                            }))
                            .child(muted(
                                p,
                                if i == 2 {
                                    format!("{:.2}", v[i])
                                } else {
                                    format!("{:.0}°", v[i])
                                },
                            )),
                    );
                }
            }
            _ => {
                if let Some((triangles, parts, textures)) = a.stage.model_info() {
                    let info = format!(
                        "LOD{}\n{}  {}\n{}  {}\n{}  {}",
                        level + 1,
                        l.t("三角面", "Triangles"),
                        triangles,
                        l.t("模型部件", "Parts"),
                        parts,
                        l.t("贴图部件", "Textured parts"),
                        textures
                    );
                    card = card.child(div().child(info.clone())).child(ctl(
                        "model-info-copy",
                        l.t("复制诊断信息", "Copy diagnostics"),
                        false,
                        cx,
                        move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(info.clone()))
                        },
                    ));
                } else {
                    card = card.child(muted(
                        p,
                        l.t("暂无模型信息", "No model information available."),
                    ))
                }
            }
        }
        stage = if which == 1 {
            stage.child(card.absolute().right(px(10.)).top(px(42.)))
        } else {
            stage.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .occlude()
                    .bg(rgba(0x04091877))
                    .child(card),
            )
        }
    }
    stage
}

pub(super) fn ground(stage: &Stage, ndc: Vec2) -> Option<glam::Vec3> {
    let (camera, extent) = stage.camera_matrix()?;
    intersect_ground(camera, extent, ndc)
}
fn intersect_ground(camera: glam::Mat4, extent: f32, ndc: Vec2) -> Option<glam::Vec3> {
    intersect_plane(camera, extent, ndc, 0.)
}
pub(super) fn intersect_plane(
    camera: glam::Mat4,
    extent: f32,
    ndc: Vec2,
    z: f32,
) -> Option<glam::Vec3> {
    // Inverting a perspective projection at the far plane loses precision
    // for oblique views. Keep both ray endpoints in double precision.
    let inv = camera.as_dmat4().inverse();
    let ndc = ndc.as_dvec2();
    let extent = f64::from(extent);
    let a = inv.project_point3(ndc.extend(0.));
    let d = inv.project_point3(ndc.extend(1.)) - a;
    let t = (f64::from(z) / extent - a.z) / d.z;
    let point = ((a + d * t) * extent).truncate().as_vec2().extend(z);
    (t >= 0. && t <= 1. && point.is_finite()).then_some(point)
}
// View.zoom is logarithmic. Keep precision scrolling proportional while
// bounding even a large Windows wheel event to about six percent.
pub(super) fn wheel_step(delta: gpui::ScrollDelta) -> f32 {
    let step = match delta {
        gpui::ScrollDelta::Lines(v) => v.y * 0.02,
        gpui::ScrollDelta::Pixels(v) => f32::from(v.y) * 0.0015,
    };
    if step.is_finite() {
        step.clamp(-0.06, 0.06)
    } else {
        0.
    }
}
pub(super) fn click(b: &mut Behaviors, ndc: Vec2, wh: Vec2, shift: bool) {
    if b.assets.native.is_some() {
        return;
    }
    if paths::drawing(b) {
        if let Some(at) = ground(&b.assets.stage, ndc) {
            paths::place(b, at.to_array());
        }
        return;
    }
    if paths::edit::pick(b, ndc, wh) {
        return;
    }
    if parts::surface_click(b, ndc, shift) {
        return;
    }
    let (unit, model) = inspector::pick(b, ndc, wh);
    b.assets.highlighted_path = None;
    b.assets.inspector.select_only(unit);
    if let Some(inspector::Unit::Path(i)) = unit && b.assets.section == Section::Paths {
        paths::edit::select(b, i);
    }
    b.assets.model_selected = model;
    b.assets.tools.panel = None;
}

#[cfg(test)]
mod tests {
    use glam::{Mat4, Vec2, Vec3};
    #[test]
    fn studio_ground_unprojection_wheel_is_bounded_and_reversible() {
        use gpui::{ScrollDelta::*, point, px};
        for lines in [1., 3., 12., 60.] {
            let step = super::wheel_step(Lines(point(0., lines)));
            assert!(step > 0. && step <= 0.06);
            assert_eq!(step, -super::wheel_step(Lines(point(0., -lines))));
        }
        assert!(super::wheel_step(Pixels(point(px(0.), px(2.)))) < 0.005);
    }
    #[test]
    fn studio_ground_unprojection_respects_camera_pose() {
        let camera = Mat4::perspective_rh(0.9, 1.3, 0.1, 200.)
            * Mat4::look_at_rh(Vec3::new(2., -3., 2.), Vec3::ZERO, Vec3::Z);
        for point in [
            Vec3::ZERO,
            Vec3::new(-0.5, 0.25, 0.),
            Vec3::new(0.2, 0.7, 0.),
        ] {
            let ndc = camera.project_point3(point).truncate();
            let actual = super::intersect_ground(camera, 72., ndc).unwrap();
            assert!(actual.distance(point * 72.) < 0.002);
        }
        assert!(super::intersect_ground(Mat4::ZERO, 1., Vec2::ZERO).is_none());
    }
}

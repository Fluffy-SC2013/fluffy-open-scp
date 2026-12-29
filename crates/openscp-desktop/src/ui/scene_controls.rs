use super::*;
use crate::document::Unit;
use gpui_component::switch::Switch;

fn unit_label(unit: &Unit, l: Locale) -> String {
    let kind = match unit.family.as_str() {
        "paths" => l.t("路径点", "Path point"),
        "spawners" => l.t("生成器", "Spawner"),
        "effects" => l.t("特效", "Effect"),
        "decals" => l.t("贴花", "Decal"),
        "lights" => l.t("灯光", "Light"),
        _ => l.t("摆件", "Prop"),
    };
    let bin = unit
        .family
        .strip_prefix("props:")
        .map_or(String::new(), |b| format!(" · {b}"));
    format!("{kind}{bin}   #{}", unit.index)
}

pub(super) fn controls(
    ed: &Editor,
    scroll: &UniformListScrollHandle,
    edit: Option<&Coordinate>,
    l: Locale,
    cx: &Context<Studio>,
) -> Div {
    let Content::Scene {
        units, building, ..
    } = &ed.doc.content
    else {
        unreachable!()
    };
    let p = *cx.global::<Palette>();
    let toggle = |id: &'static str, title: &'static str, on: bool, action: fn(bool) -> Action| {
        row().justify_between().child(caption(title)).child(
            Switch::new(id)
                .checked(on)
                .on_click(cx.listener(move |s, v: &bool, w, cx| s.action(action(*v), w, cx))),
        )
    };
    let mut side = div().flex().flex_col().gap_2().flex_none();
    if building.is_some() {
        side = side.child(toggle(
            "building",
            l.t("主模型", "Building"),
            ed.show_building,
            Action::ShowBuilding,
        ));
        if ed.show_building {
            side = side.child(
                row()
                    .child(button(
                        l.t("精细", "Detailed"),
                        !ed.white_model,
                        Action::Display(false),
                        cx,
                    ))
                    .child(button(
                        l.t("白模", "White"),
                        ed.white_model,
                        Action::Display(true),
                        cx,
                    )),
            )
        }
    }
    if let Content::Scene {
        props: Some(props), ..
    } = &ed.doc.content
        && props.count() > 0
    {
        side = side.child(toggle(
            "scene-props",
            l.t("摆件模型", "Props"),
            ed.show_props,
            Action::ShowProps,
        ));
    }
    if matches!(ed.doc.content, Content::Scene { floor: Some(_), .. }) {
        side = side.child(toggle(
            "scene-ground",
            l.t("Lot 地面", "Lot ground"),
            ed.show_ground,
            Action::ShowGround,
        ));
    }
    side = side.child(toggle(
        "scene-markers",
        l.t("场景标记", "Markers"),
        ed.show_units,
        Action::ShowUnits,
    ));
    if units.is_empty() {
        return side;
    }
    let selected = ed.selected;
    let this = cx.weak_entity();
    let outline = uniform_list("scene-outline", units.len(), move |range, _, cx| {
        let Some(owner) = this.upgrade() else {
            return vec![];
        };
        let Some(Editor {
            doc:
                document::Document {
                    content: Content::Scene { units, .. },
                    ..
                },
            ..
        }) = &owner.read(cx).editor
        else {
            return vec![];
        };
        range
            .filter_map(|index| {
                let label = unit_label(units.get(index)?, l);
                let this = this.clone();
                Some(
                    div()
                        .id(("scene-object", index))
                        .h(px(25.))
                        .px_2()
                        .flex()
                        .items_center()
                        .text_size(px(12.))
                        .text_color(rgb(if Some(index) == selected {
                            p.ink
                        } else {
                            p.muted
                        }))
                        .cursor_pointer()
                        .bg(rgb(if Some(index) == selected {
                            p.active
                        } else {
                            p.bg
                        }))
                        .hover(move |a| a.bg(rgb(p.hover)))
                        .child(label)
                        .on_click(move |_, w, cx| {
                            let _ =
                                this.update(cx, |s, cx| s.action(Action::ChooseUnit(index), w, cx));
                        }),
                )
            })
            .collect()
    })
    .track_scroll(scroll.clone())
    .w_full()
    .h(px(125.));
    side = side
        .child(
            row()
                .justify_between()
                .child(caption(format!(
                    "{}  ·  {}",
                    l.t("对象", "Objects"),
                    units.len()
                )))
                .child(
                    row()
                        .gap_1()
                        .child(button("‹", false, Action::CycleUnit(-1), cx))
                        .child(button("›", false, Action::CycleUnit(1), cx)),
                ),
        )
        .child(
            div()
                .border_1()
                .border_color(rgb(p.line))
                .rounded(px(4.))
                .overflow_hidden()
                .child(outline),
        )
        .child(button(
            l.t("选择并移动", "Select and move"),
            ed.tool == Tool::Move,
            Action::Select(Tool::Move),
            cx,
        ));
    let Some(u) = selected.and_then(|i| units.get(i)) else {
        return side;
    };
    side = side.child(
        row()
            .justify_between()
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(unit_label(u, l)),
            )
            .child(button(l.t("定位", "Focus"), false, Action::FocusUnit, cx)),
    );
    let mut step = row().justify_between().child(caption(l.t("步长", "Step")));
    for m in [0.1, 0.5, 1.] {
        step = step.child(button(
            format!("{m}"),
            ed.unit_step == m,
            Action::MoveStep(m),
            cx,
        ));
    }
    side = side.child(step);
    for (i, axis) in [Vec3::X, Vec3::Y, Vec3::Z].into_iter().enumerate() {
        side = side.child(
            row()
                .id(("position", i))
                .justify_between()
                .child(coordinate(
                    selected.unwrap(),
                    i,
                    u.position[i],
                    edit,
                    l,
                    p,
                    cx,
                ))
                .child(
                    row()
                        .gap_1()
                        .child(button("−", false, Action::Nudge(-axis * ed.unit_step), cx))
                        .child(button("+", false, Action::Nudge(axis * ed.unit_step), cx)),
                ),
        );
    }
    if u.family != "paths" {
        let basis = glam::Mat3::from_cols_array(&u.basis);
        let angle = basis.x_axis.y.atan2(basis.x_axis.x).to_degrees();
        side = side.child(
            row()
                .id("rotate-z")
                .justify_between()
                .child(caption(format!("Z    {angle:.1}°")))
                .child(
                    row()
                        .gap_1()
                        .child(button("−5°", false, Action::Rotate(-5.), cx))
                        .child(button("+5°", false, Action::Rotate(5.), cx)),
                ),
        );
        side = side.child(
            row()
                .id("scale")
                .justify_between()
                .child(caption(l.t("缩放", "Scale")))
                .child(
                    row()
                        .gap_1()
                        .child(button("÷ 1.1", false, Action::ScaleUnit(1. / 1.1), cx))
                        .child(button("× 1.1", false, Action::ScaleUnit(1.1), cx)),
                ),
        );
    }
    side
}

use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::tooltip::Tooltip;

pub(super) struct Coordinate {
    unit: usize,
    axis: usize,
    initial: f32,
    input: Entity<InputState>,
}
impl Studio {
    pub(super) fn begin_coordinate(&mut self, axis: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.finish_coordinate(cx) {
            return;
        }
        let Some(ed) = self.editor.as_ref() else {
            return;
        };
        let (Some(unit), Content::Scene { units, .. }) = (ed.selected, &ed.doc.content) else {
            return;
        };
        let initial = units[unit].position[axis];
        let input = cx.new(|cx| InputState::new(w, cx).default_value(initial.to_string()));
        cx.subscribe_in(&input, w, |s, input, event: &InputEvent, w, cx| {
            if s.coordinate
                .as_ref()
                .is_none_or(|edit| edit.input != *input)
            {
                return;
            }
            match event {
                InputEvent::PressEnter { .. } => {
                    if s.finish_coordinate(cx) {
                        s.focus.focus(w)
                    }
                }
                InputEvent::Blur => {
                    s.finish_coordinate(cx);
                }
                _ => {}
            }
        })
        .detach();
        self.coordinate = Some(Coordinate {
            input: input.clone(),
            axis,
            unit,
            initial,
        });
        input.update(cx, |state, cx| state.focus(w, cx));
        cx.notify();
    }
    pub(super) fn finish_coordinate(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(edit) = self.coordinate.take() else {
            return true;
        };
        let parsed = edit
            .input
            .read(cx)
            .value()
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite());
        let Some(value) = parsed else {
            self.failed = Some(
                self.language
                    .t(
                        "坐标需要有限数值，未应用本次输入。",
                        "Enter a finite coordinate. The value was not applied.",
                    )
                    .into(),
            );
            cx.notify();
            return false;
        };
        if let Some(ed) = self.editor.as_mut()
            && let Content::Scene { units, .. } = &ed.doc.content
            && ed.selected == Some(edit.unit)
            && units[edit.unit].position[edit.axis] == edit.initial
            && value != edit.initial
        {
            let mut point = units[edit.unit].position;
            point[edit.axis] = value;
            ed.place(point);
            ed.finish();
            self.failed = None;
            self.saved = false;
        }
        cx.notify();
        true
    }
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub(super) fn coordinate_text(
        &mut self,
        text: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.coordinate
            .as_ref()
            .unwrap()
            .input
            .update(cx, |v, cx| v.set_value(text, w, cx));
    }
}
fn coordinate(
    unit: usize,
    axis: usize,
    x: f32,
    edit: Option<&Coordinate>,
    l: Locale,
    p: Palette,
    cx: &Context<Studio>,
) -> AnyElement {
    let label = ["X", "Y", "Z"][axis];
    if let Some(edit) = edit.filter(|e| e.unit == unit && e.axis == axis) {
        return row()
            .min_w_0()
            .flex_1()
            .child(caption(label))
            .child(div().min_w_0().flex_1().child(Input::new(&edit.input)))
            .into_any_element();
    }
    row()
        .id(("coord", axis))
        .min_w_0()
        .flex_1()
        .h(px(28.))
        .px_2()
        .rounded(px(4.))
        .bg(rgb(p.bg))
        .border_1()
        .border_color(rgb(p.line))
        .cursor_text()
        .hover(move |s| s.border_color(rgb(p.brand)))
        .child(caption(label))
        .child(
            div()
                .flex_1()
                .truncate()
                .text_size(px(12.))
                .child(format!("{x:.3}")),
        )
        .child(caption("m"))
        .tooltip(move |w, cx| {
            Tooltip::new(l.t(
                "输入精确坐标，按 Enter 应用",
                "Enter an exact coordinate and press Enter",
            ))
            .build(w, cx)
        })
        .on_click(cx.listener(move |s, _, w, cx| s.begin_coordinate(axis, w, cx)))
        .into_any_element()
}

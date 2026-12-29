use super::*;
use gpui_component::{
    slider::{Slider, SliderEvent, SliderState},
    switch::Switch,
};
pub(super) type Clock = Entity<SliderState>;
pub(super) fn clock(cx: &mut Context<Studio>) -> Clock {
    let state = cx.new(|_| {
        SliderState::new()
            .min(0.)
            .max(24.)
            .step(0.5)
            .default_value(12.)
    });
    cx.subscribe(
        &state,
        |s, _, SliderEvent::Change(value): &SliderEvent, cx| {
            if let Some(ed) = s.editor.as_mut() {
                ed.time_of_day = value.start();
                cx.notify();
            }
        },
    )
    .detach();
    state
}

pub(super) fn controls(ed: &Editor, state: &Clock, l: Locale, cx: &Context<Studio>) -> Div {
    let p = *cx.global::<Palette>();
    let ticks = (ed.time_of_day * 2.).round() as i32;
    let mut panel = div()
        .flex()
        .flex_col()
        .gap_2()
        .border_t_1()
        .border_color(rgb(p.line))
        .pt_3()
        .child(
            row()
                .justify_between()
                .child(caption(l.t("预览时间", "Time of day")))
                .child(div().font_weight(FontWeight::MEDIUM).child(format!(
                    "{:02}:{:02}",
                    ticks / 2,
                    (ticks % 2) * 30
                ))),
        )
        .child(Slider::new(state))
        .child(
            row().gap_1().flex_wrap().justify_between().children(
                [
                    (6., l.t("清晨", "Dawn")),
                    (12., l.t("正午", "Noon")),
                    (19., l.t("黄昏", "Dusk")),
                    (22., l.t("夜间", "Night")),
                ]
                .map(|(hour, name)| button(name, ed.time_of_day == hour, Action::Time(hour), cx)),
            ),
        );
    for (id, label, checked) in [
        ("supply", l.t("供电", "Power"), ed.powered),
        ("relief", l.t("浮雕", "Relief"), ed.relief),
    ] {
        panel =
            panel.child(row().justify_between().child(caption(label)).child(
                Switch::new(id).checked(checked).on_click(cx.listener(
                    move |s, v: &bool, w, cx| {
                        s.action(
                            if id == "relief" {
                                Action::Relief(*v)
                            } else {
                                Action::Power(*v)
                            },
                            w,
                            cx,
                        )
                    },
                )),
            ))
    }
    panel
}

//! shiftSchedule.ts deriveShiftWindow, moveShiftHandle, applyShiftWindow and
//! ShiftScheduleSlider.vue. An empty schedule only gets a visual fallback.
use super::*;
const BASE: [u64; 8] = [6, 6, 7, 7, 6, 6, 7, 6];

#[derive(Clone, Copy)]
pub(in super::super) struct Drag {
    end: bool,
    grab: f32,
}
fn normalize(v: &Value) -> [u64; 8] {
    if array(v).len() != 8 {
        return BASE;
    }
    std::array::from_fn(|i| v[i].as_u64().unwrap_or_default())
}
fn bounds(v: &[u64; 8]) -> (usize, usize) {
    let Some(first) = v.iter().position(|s| *s > 0) else {
        return (2, 6);
    };
    (first, 1 + v.iter().rposition(|s| *s > 0).unwrap())
}
fn move_handle(v: [u64; 8], end: bool, x: f32) -> [u64; 8] {
    let (mut start, mut finish) = bounds(&v);
    let target = (x.clamp(0., 1.) * 8.).round() as usize;
    if end {
        finish = target.max(start + 1)
    } else {
        start = target.min(finish - 1)
    }
    std::array::from_fn(|i| {
        if i < start || i >= finish {
            0
        } else if v[i] > 0 {
            v[i]
        } else {
            BASE[i]
        }
    })
}
fn stop(s: &mut Studio, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Studio>) {
    if let Some(b) = s.shell.flow.behavior.as_mut() {
        b.assets.shift_drag = None;
        cx.notify();
    }
}
pub(super) fn view(params: &Value, busy: bool, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let schedule = normalize(&params["schedule"]);
    let (start, end) = bounds(&schedule);
    let area = std::rc::Rc::new(std::cell::Cell::new((0f32, 0f32)));
    let measure = area.clone();
    let mut bar = row()
        .relative()
        .h(px(30.))
        .w_full()
        .rounded(crate::ui::control_radius())
        .bg(rgb(p.bg))
        .child(
            canvas(
                |_, _, _| (),
                move |rect, _, _, _| measure.set((rect.origin.x.into(), rect.size.width.into())),
            )
            .absolute()
            .size_full(),
        );
    for value in schedule {
        bar = bar.child(
            row()
                .h_full()
                .flex_1()
                .justify_center()
                .text_size(px(12.))
                .rounded(px(4.))
                .border_r_1()
                .border_color(rgb(p.line))
                .when(value > 0, |d| {
                    d.bg(rgba(0x409eff47)).child(value.to_string())
                }),
        );
    }
    bar = bar.child(
        div()
            .absolute()
            .left(relative(start as f32 / 8.))
            .top_0()
            .h_full()
            .w(relative((end - start) as f32 / 8.))
            .border_l_2()
            .border_r_2()
            .border_color(rgb(p.primary))
            .bg(rgba(0x409eff1a)),
    );
    for (right, slot, id) in [(false, start, "shift-start"), (true, end, "shift-end")] {
        let data = area.clone();
        bar = bar.child(
            div()
                .id(id)
                .debug_selector(move || id.into())
                .absolute()
                .top(px(4.))
                .left(relative(slot as f32 / 8.))
                .ml(px(-7.))
                .h(px(22.))
                .w(px(14.))
                .rounded(px(4.))
                .bg(rgb(p.primary))
                .border_1()
                .border_color(rgb(p.muted))
                .cursor_pointer().map(crate::ui::pressable)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                        if busy {
                            return;
                        }
                        let (x, width) = data.get();
                        let grab = f32::from(e.position.x) - x - width * slot as f32 / 8.;
                        s.edit_behavior(cx, |b, _| {
                            b.assets.shift_drag = Some(Drag { end: right, grab })
                        });
                        cx.stop_propagation();
                    }),
                ),
        );
    }
    let mut ticks = row().justify_between();
    for h in [0, 6, 12, 18, 24] {
        ticks = ticks.child(muted(p, format!("{h}:00")));
    }
    let badge = |name: &'static str, h| {
        muted(p, format!("{name}  {}:00", h * 3))
            .px_2()
            .py_1()
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(4.))
    };
    stack()
        .flex_none()
        .gap_1()
        .px_2()
        .child(
            row()
                .justify_between()
                .child(badge(l.t("上班", "Start"), start))
                .child(badge(l.t("交班", "End"), end)),
        )
        .child(
            div()
                .id("shift-track")
                .debug_selector(|| "shift-track".into())
                .py_1()
                .child(bar)
                .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                    if busy || !e.dragging() {
                        return;
                    }
                    let (x, width) = area.get();
                    if width <= 0. {
                        return;
                    }
                    if let Some(b) = s.shell.flow.behavior.as_mut()
                        && let Some(drag) = b.assets.shift_drag
                    {
                        let x = (f32::from(e.position.x) - x - drag.grab) / width;
                        let value = &b.draft.data["logic"]["params"][&b.draft.selected]["schedule"];
                        let next = move_handle(normalize(value), drag.end, x);
                        if value != &json!(next) {
                            b.mutate(|d| {
                                d.data["logic"]["params"][&d.selected]["schedule"] = json!(next)
                            });
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(stop))
                .on_mouse_up_out(MouseButton::Left, cx.listener(stop)),
        )
        .child(ticks)
}
#[cfg(test)]
mod tests {
    use super::{BASE, bounds, move_handle};
    #[test]
    fn studio_shift_window_preserves_staff_and_clamps_handles() {
        assert_eq!(bounds(&[0; 8]), (2, 6));
        assert_eq!(move_handle([0; 8], false, 1.), [0, 0, 0, 0, 0, 6, 0, 0]);
        let mut a = BASE;
        a[3] = 15;
        assert_eq!(move_handle(a, false, 0.3), [0, 0, 7, 15, 6, 6, 7, 6]);
        assert_eq!(move_handle(a, true, 0.), [6, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            move_handle([0, 0, 0, 10, 0, 0, 0, 0], true, 0.75),
            [0, 0, 0, 10, 6, 6, 0, 0]
        );
    }
}

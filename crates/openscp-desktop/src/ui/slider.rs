//! Shared FSlider control. Sliders in OpenSCP are single-value and linear.
//! One measured rail defines both the drawn center and pointer coordinates.
//! Keep application pixels independent of the UI font / rem size.
use super::*;
pub(in crate::ui) use gpui_component::slider::SliderEvent;
use gpui_component::slider::SliderValue;

// FSlider.vue and tokens.css. Use --radius-sm for the square thumb as well.
const HIT: f32 = 24.;
const THUMB: f32 = 14.;
const TRACK: f32 = 4.;
const RADIUS: f32 = 3.;
const HALF: f32 = THUMB / 2.;

pub(in crate::ui) struct SliderState {
    min: f32,
    max: f32,
    step: f32,
    current: f32,
    rail: Bounds<Pixels>,
    grab: Option<f32>,
}
impl EventEmitter<SliderEvent> for SliderState {}
impl SliderState {
    pub(in crate::ui) fn new() -> Self {
        Self {
            min: 0.,
            max: 100.,
            step: 1.,
            current: 0.,
            rail: Bounds::default(),
            grab: None,
        }
    }
    pub(in crate::ui) fn min(mut self, v: f32) -> Self {
        self.min = v;
        self
    }
    pub(in crate::ui) fn max(mut self, v: f32) -> Self {
        self.max = v;
        self
    }
    pub(in crate::ui) fn step(mut self, v: f32) -> Self {
        self.step = v;
        self
    }
    pub(in crate::ui) fn default_value(mut self, v: f32) -> Self {
        self.current = v.clamp(self.min, self.max);
        self
    }
    pub(in crate::ui) fn value(&self) -> SliderValue {
        SliderValue::Single(self.current)
    }

    // Clock presets and animation playback may be between steps. Synchronizing
    // those values must not emit an edit or stop the playing clip.
    pub(in crate::ui) fn set_value(&mut self, v: f32, _: &mut Window, cx: &mut Context<Self>) {
        self.sync_value(v, cx);
    }
    pub(in crate::ui) fn sync_value(&mut self, v: f32, cx: &mut Context<Self>) {
        let next = v.clamp(self.min, self.max);
        if self.current != next {
            self.current = next;
            cx.notify();
        }
    }

    fn ratio(&self) -> f32 {
        if self.max <= self.min {
            return 0.;
        }
        ((self.current - self.min) / (self.max - self.min)).clamp(0., 1.)
    }
    fn snap(&self, v: f32) -> f32 {
        if v <= self.min || self.max <= self.min {
            return self.min;
        }
        if v >= self.max {
            return self.max;
        }
        if self.step <= 0. {
            return v;
        }
        // Anchor ticks at the minimum, including nonzero and negative ranges.
        (self.min + ((v - self.min) / self.step).round() * self.step).clamp(self.min, self.max)
    }
    fn change(&mut self, v: f32, cx: &mut Context<Self>) {
        let next = self.snap(v);
        if self.current != next {
            self.current = next;
            cx.emit(SliderEvent::Change(self.value()));
            cx.notify();
        }
    }
    fn pointer(&mut self, axis: Axis, pos: Point<Pixels>, begin: bool, cx: &mut Context<Self>) {
        let b = self.rail;
        let (distance, length, cross) = match axis {
            Axis::Horizontal => (pos.x - b.left(), b.size.width, pos.y - b.center().y),
            Axis::Vertical => (b.bottom() - pos.y, b.size.height, pos.x - b.center().x),
        };
        let (distance, length) = (f32::from(distance), f32::from(length));
        if length <= 0. {
            return;
        }
        if begin {
            let delta = distance - self.ratio() * length;
            let on_thumb = delta.abs() <= HALF && f32::from(cross).abs() <= HALF;
            self.grab = Some(if on_thumb { delta } else { 0. });
            cx.notify();
            if on_thumb {
                return;
            }
        }
        let Some(offset) = self.grab else { return };
        let t = ((distance - offset) / length).clamp(0., 1.);
        if (t - self.ratio()).abs() < f32::EPSILON {
            return;
        }
        let value = if t >= 1. {
            self.max
        } else {
            self.min + (self.max - self.min) * t
        };
        self.change(value, cx);
    }
    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let mods = event.keystroke.modifiers;
        if mods.control || mods.platform || mods.alt {
            return;
        }
        let step = self.step * if mods.shift { 10. } else { 1. };
        let next = match event.keystroke.key.as_str() {
            "left" | "down" => self.current - step,
            "right" | "up" => self.current + step,
            "pageup" => self.current + 10. * self.step,
            "pagedown" => self.current - 10. * self.step,
            "home" => self.min,
            "end" => self.max,
            _ => return,
        };
        self.change(next, cx);
        w.prevent_default();
        cx.stop_propagation();
    }
}

#[derive(IntoElement)]
pub(in crate::ui) struct Slider {
    state: Entity<SliderState>,
    axis: Axis,
    disabled: bool,
}
impl Slider {
    pub(in crate::ui) fn new(state: &Entity<SliderState>) -> Self {
        Self {
            state: state.clone(),
            axis: Axis::Horizontal,
            disabled: false,
        }
    }
    #[allow(dead_code)]
    pub(in crate::ui) fn vertical(mut self) -> Self {
        self.axis = Axis::Vertical;
        self
    }
    pub(in crate::ui) fn disabled(mut self, value: bool) -> Self {
        self.disabled = value;
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = *cx.global::<Palette>();
        let Self {
            state,
            axis,
            disabled,
        } = self;
        let horizontal = axis == Axis::Horizontal;
        let t = state.read(cx).ratio();
        let dragging = state.read(cx).grab.is_some() && !disabled;
        let focus = w
            .use_keyed_state(("slider-focus", state.entity_id()), cx, |_, cx| {
                cx.focus_handle()
            })
            .read(cx)
            .clone();
        let visible_focus = focus.is_focused(w) && !disabled;
        let bar_color = if p.dark { 0x384d66 } else { 0x9caabc }; // --border-strong
        let fill = div()
            .absolute()
            .rounded(px(RADIUS))
            .bg(rgb(p.primary))
            .debug_selector(|| "slider-fill".into())
            .when(horizontal, |d| d.left_0().top_0().h_full().w(relative(t)))
            .when(!horizontal, |d| {
                d.left_0().bottom_0().w_full().h(relative(t))
            });
        // The rail has half a thumb of padding at both ends. Place the
        // handle by percentage in this frame's layout, never last frame's width.
        let cross = px((TRACK - THUMB) * 0.5);
        let thumb = div()
            .absolute()
            .size(px(THUMB))
            .rounded(px(RADIUS))
            .bg(rgb(p.primary))
            .debug_selector(|| "slider-thumb".into())
            .when(horizontal, |d| d.top(cross).left(relative(t)).ml(px(-HALF)))
            .when(!horizontal, |d| {
                d.left(cross).bottom(relative(t)).mb(px(-HALF))
            })
            .when(!disabled, |d| {
                d.cursor(if dragging {
                    CursorStyle::ClosedHand
                } else {
                    CursorStyle::OpenHand
                })
            })
            .when(visible_focus, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(-5.))
                        .bottom(px(-5.))
                        .left(px(-5.))
                        .right(px(-5.))
                        .border_2()
                        .rounded(crate::ui::control_radius())
                        .border_color(rgb(p.ring)),
                )
            });
        let measure = state.clone();
        let rail = div()
            .relative()
            .rounded(px(RADIUS))
            .bg(rgb(bar_color))
            .debug_selector(|| "slider-track".into())
            .when(horizontal, |d| d.w_full().h(px(TRACK)))
            .when(!horizontal, |d| d.h_full().w(px(TRACK)))
            .child(fill)
            .child(thumb)
            .child(
                canvas(
                    move |bounds, _, cx| {
                        measure.update(cx, |s, _| {
                            s.rail = bounds;
                            if disabled {
                                s.grab = None
                            }
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            );
        let root = div()
            .id(("slider", state.entity_id()))
            .debug_selector(|| "slider-hit".into())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .when(horizontal, |d| d.w_full().h(px(HIT)).px(px(HALF)))
            .when(!horizontal, |d| d.h_full().w(px(HIT)).py(px(HALF)))
            .child(rail);
        if disabled {
            return root.opacity(0.55);
        }
        let down = state.clone();
        let keys = state.clone();
        let release = |up: Entity<SliderState>| {
            move |e: &MouseUpEvent, _: &mut Window, cx: &mut App| {
                if up.read(cx).grab.is_some() {
                    up.update(cx, |s, cx| {
                        s.pointer(axis, e.position, false, cx);
                        s.grab = None;
                        cx.notify();
                    });
                }
            }
        };
        let mut root = root
            .on_mouse_up(MouseButton::Left, release(state.clone()))
            .on_mouse_up_out(MouseButton::Left, release(state.clone()))
            .track_focus(&focus)
            .tab_index(0)
            .cursor(if dragging {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::PointingHand
            })
            .on_key_down(move |e, w, cx| keys.update(cx, |s, cx| s.key(e, w, cx)))
            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                focus.focus(w);
                down.update(cx, |s, cx| s.pointer(axis, e.position, true, cx));
                cx.stop_propagation();
            });
        // Capture only the active drag, including motion and releases
        // outside this control. Do not install per-slider idle move listeners.
        if dragging {
            root = root.child(
                canvas(
                    |_, _, _| (),
                    move |_, _, w, _| {
                        let moving = state.clone();
                        w.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            moving.update(cx, |s, cx| {
                                if s.grab.is_none() {
                                    return;
                                }
                                if e.pressed_button == Some(MouseButton::Left) {
                                    s.pointer(axis, e.position, false, cx);
                                    cx.stop_propagation();
                                } else {
                                    s.grab = None;
                                    cx.notify();
                                }
                            });
                        });
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::SliderState;

    #[test]
    fn slider_steps_are_relative_to_min_and_both_ends_are_reachable() {
        let s = SliderState::new().min(-1.25).max(3.).step(0.5);
        assert_eq!(s.snap(-10.), -1.25);
        assert_eq!(s.snap(-0.9), -0.75);
        assert_eq!(s.snap(3.), 3.);
        assert_eq!(
            SliderState::new()
                .min(8.)
                .max(8.)
                .default_value(15.)
                .ratio(),
            0.
        );
    }
}

#[cfg(all(test, feature = "overview-tests", debug_assertions))]
mod headless {
    use super::{Locale, Palette, Slider, SliderEvent, SliderState};
    use gpui::{
        AppContext, Bounds, Context, Entity, MouseButton, Pixels, Render, TestAppContext,
        VisualTestContext, Window, div, point, prelude::*, px, size,
    };

    struct Fixture {
        state: Entity<SliderState>,
        vertical: bool,
        disabled: bool,
        edits: Vec<f32>,
    }
    impl Render for Fixture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let mut slider = Slider::new(&self.state).disabled(self.disabled);
            if self.vertical {
                slider = slider.vertical()
            }
            div().size_full().p(px(16.)).child(slider)
        }
    }
    fn fixture(
        test: &mut TestAppContext,
        vertical: bool,
    ) -> (Entity<Fixture>, &mut VisualTestContext) {
        test.update(|cx| cx.set_global(Palette::new(Locale(false), true)));
        let (view, cx) = test.add_window_view(|w, cx| {
            w.set_rem_size(px(13.));
            let state = cx.new(|_| {
                SliderState::new()
                    .min(5.)
                    .max(175.)
                    .step(1.)
                    .default_value(90.)
            });
            cx.subscribe(
                &state,
                |s: &mut Fixture, _, SliderEvent::Change(value): &SliderEvent, cx| {
                    s.edits.push(value.start());
                    cx.notify()
                },
            )
            .detach();
            Fixture {
                state,
                vertical,
                disabled: false,
                edits: Vec::new(),
            }
        });
        cx.simulate_resize(size(px(192.), px(192.)));
        cx.run_until_parked();
        (view, cx)
    }
    fn rect(cx: &mut VisualTestContext, id: &'static str) -> Bounds<Pixels> {
        cx.debug_bounds(id).expect(id)
    }

    #[test]
    fn slider_thumb_alignment_hits_and_drag_follow_both_axes() {
        for vertical in [false, true] {
            let mut app = TestAppContext::single();
            let (view, cx) = fixture(&mut app, vertical);
            let hit = rect(cx, "slider-hit");
            let track = rect(cx, "slider-track");
            let thumb = rect(cx, "slider-thumb");
            assert_eq!(thumb.size, size(px(14.), px(14.)));
            assert_eq!(thumb.center(), track.center());
            assert_eq!(thumb.center(), hit.center());
            let (start, end) = if vertical {
                assert_eq!(hit.size, size(px(24.), px(160.)));
                assert_eq!(track.size, size(px(4.), px(146.)));
                (
                    point(hit.left() + px(1.), hit.bottom() - px(1.)),
                    point(hit.center().x, hit.top() + px(1.)),
                )
            } else {
                assert_eq!(hit.size, size(px(160.), px(24.)));
                assert_eq!(track.size, size(px(146.), px(4.)));
                (
                    point(hit.left() + px(1.), hit.top() + px(1.)),
                    point(hit.right() - px(1.), hit.center().y),
                )
            };
            cx.simulate_click(start, Default::default());
            cx.run_until_parked();
            let thumb = rect(cx, "slider-thumb");
            if vertical {
                assert_eq!(thumb.bottom(), hit.bottom())
            } else {
                assert_eq!(thumb.left(), hit.left())
            }
            cx.simulate_mouse_down(thumb.center(), MouseButton::Left, Default::default());
            cx.run_until_parked();
            let outside = if vertical {
                point(end.x + px(40.), end.y)
            } else {
                point(end.x, end.y + px(40.))
            };
            cx.simulate_mouse_move(outside, MouseButton::Left, Default::default());
            cx.run_until_parked();
            let thumb = rect(cx, "slider-thumb");
            if vertical {
                assert_eq!(thumb.top(), hit.top())
            } else {
                assert_eq!(thumb.right(), hit.right())
            }
            cx.simulate_mouse_up(outside, MouseButton::Left, Default::default());
            cx.run_until_parked();
            cx.update(|_, cx| {
                let s = view.read(cx);
                assert_eq!(s.edits, [5., 175.]);
                assert!(s.state.read(cx).grab.is_none());
            });
            cx.simulate_resize(size(px(246.), px(246.)));
            cx.run_until_parked();
            assert_eq!(rect(cx, "slider-track"), rect(cx, "slider-fill"));
            let thumb = rect(cx, "slider-thumb");
            let hit = rect(cx, "slider-hit");
            if vertical {
                assert_eq!(thumb.top(), hit.top())
            } else {
                assert_eq!(thumb.right(), hit.right())
            }
        }
    }

    #[test]
    fn slider_keyboard_sync_and_disabled_do_not_emit_unrequested_edits() {
        let mut app = TestAppContext::single();
        let (view, cx) = fixture(&mut app, false);
        let center = rect(cx, "slider-thumb").center();
        cx.simulate_click(center, Default::default());
        cx.run_until_parked();
        cx.simulate_keystrokes("right home end");
        cx.run_until_parked();
        cx.update(|w, cx| {
            view.update(cx, |s, cx| {
                assert_eq!(s.edits, [91., 5., 175.]);
                s.state.update(cx, |v, cx| v.set_value(62.25, w, cx));
                s.disabled = true;
                cx.notify()
            })
        });
        cx.run_until_parked();
        cx.simulate_click(center, Default::default());
        cx.run_until_parked();
        assert_eq!(rect(cx, "slider-thumb").size.width, px(14.));
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert_eq!(s.state.read(cx).value().start(), 62.25);
            assert_eq!(s.edits, [91., 5., 175.]);
        });
    }
}

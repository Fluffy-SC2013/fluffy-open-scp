//! Short-lived controls follow the active inspector. Keep GPUI entities on the
//! window, never inside the Send editor that can be moved to a save worker.
use super::*;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
use gpui_component::{
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu, PopupMenuItem},
};
type Commit = Box<dyn Fn(&mut Editor, &str) -> Result<(), String>>;
struct FieldState {
    input: Entity<InputState>,
    reflected: String,
}
#[derive(IntoElement)]
pub(super) struct Field {
    owner: WeakEntity<Studio>,
    key: SharedString,
    value: String,
    apply: Commit,
}
pub(super) fn input(
    key: impl Into<SharedString>,
    value: impl ToString,
    cx: &Context<Studio>,
    apply: impl Fn(&mut Editor, &str) -> Result<(), String> + 'static,
) -> Field {
    Field {
        owner: cx.weak_entity(),
        key: key.into(),
        value: value.to_string().replace(['\r', '\n'], " "),
        apply: Box::new(apply),
    }
}
impl RenderOnce for Field {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = self.key.clone();
        let immediate = key.starts_with("city-");
        let field = w.use_keyed_state(self.key, cx, |w, cx| {
            let input = cx.new(|cx| InputState::new(w, cx).default_value(self.value.clone()));
            cx.subscribe(
                &input,
                move |state: &mut FieldState, field, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur)
                        || (immediate && matches!(e, InputEvent::Change))
                    {
                        let text = field.read(cx).value();
                        if text.as_ref() == state.reflected {
                            return;
                        }
                        let _ = self
                            .owner
                            .update(cx, |s, cx| change(s, cx, |ed| (self.apply)(ed, &text)));
                    }
                },
            )
            .detach();
            FieldState {
                input,
                reflected: self.value.clone(),
            }
        });
        let state = field.read(cx).input.clone();
        if field.read(cx).reflected != self.value {
            field.update(cx, |model, cx| {
                model.reflected = self.value;
                if !state.read(cx).focus_handle(cx).is_focused(w)
                    && state.read(cx).value().as_ref() != model.reflected
                {
                    state.update(cx, |v, cx| v.set_value(model.reflected.clone(), w, cx));
                }
            });
        }
        div()
            .min_w_0()
            .flex_1()
            .debug_selector(move || key.to_string())
            .child(Input::new(&state).small())
    }
}
#[derive(IntoElement)]
pub(super) struct Range {
    owner: WeakEntity<Studio>,
    key: SharedString,
    value: f32,
    bounds: [f32; 3],
    update: Box<dyn Fn(&mut Editor, f32) -> Result<(), String>>,
}
pub(super) fn slider(
    key: impl Into<SharedString>,
    value: f32,
    bounds: [f32; 3],
    cx: &Context<Studio>,
    update: impl Fn(&mut Editor, f32) -> Result<(), String> + 'static,
) -> Range {
    Range {
        owner: cx.weak_entity(),
        key: key.into(),
        value,
        bounds,
        update: Box::new(update),
    }
}
impl RenderOnce for Range {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let [min, max, step] = self.bounds;
        let field = w.use_keyed_state(self.key, cx, |_, cx| {
            let state = cx.new(|_| {
                SliderState::new()
                    .min(min)
                    .max(max)
                    .step(step)
                    .default_value(self.value)
            });
            cx.subscribe(
                &state,
                move |_: &mut Entity<SliderState>, _, SliderEvent::Change(v): &SliderEvent, cx| {
                    let _ = self
                        .owner
                        .update(cx, |s, cx| change(s, cx, |ed| (self.update)(ed, v.start())));
                },
            )
            .detach();
            state
        });
        let state = field.read(cx).clone();
        if state.read(cx).value().start() != self.value {
            state.update(cx, |v, cx| v.sync_value(self.value, cx));
        }
        Slider::new(&state)
    }
}
pub(super) fn select(
    id: impl Into<ElementId>,
    labels: Vec<String>,
    selected: usize,
    cx: &Context<Studio>,
    callback: impl Fn(&mut Editor, usize) -> Result<(), String> + 'static,
) -> impl IntoElement {
    let owner = cx.weak_entity();
    let callback = std::rc::Rc::new(callback);
    let trigger = crate::ui::shell::map_cities::config_select(
        id,
        labels.get(selected).cloned().unwrap_or_default(),
        *cx.global::<Palette>(),
    );
    div()
        .w(px(166.))
        .max_w_full()
        .min_w_0()
        .child(trigger.dropdown_menu(move |mut menu, _, _| {
            for (i, t) in labels.iter().enumerate() {
                let owner = owner.clone();
                let callback = callback.clone();
                menu = menu.item(
                    PopupMenuItem::new(t.clone())
                        .checked(i == selected)
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |s, cx| change(s, cx, |ed| callback(ed, i)));
                        }),
                )
            }
            menu
        }))
}

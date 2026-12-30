//! Author local resource stamps in the same coordinates as the terrain editor.
use super::*;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};

pub(super) fn kinds() -> impl Iterator<Item = (&'static str, &'static str, &'static str, u32)> {
    layers::KINDS.into_iter().chain([
        ("wind", "风向", "Wind direction", 0),
        ("windSpeed", "风速", "Wind speed", 0x5b9db0f3),
        ("erase", "擦除", "Erase", 0),
    ])
}
#[derive(Default)]
pub(super) struct Brush {
    pub(super) sliders: Vec<Entity<SliderState>>,
    pub(super) drag: Option<Vec2>,
}
impl Brush {
    pub(super) fn select(&mut self, tab: Tab, cx: &mut Context<Studio>) {
        self.drag = None;
        let Tab::Brush(i) = tab else { return };
        let radius = self
            .sliders
            .first()
            .map(|v| v.read(cx).value().start())
            .unwrap_or(256.);
        let wind = i == 8;
        self.sliders.clear();
        for (min, max, step, initial) in [
            (8., 4096., 8., radius),
            if wind {
                (0., 359., 1., 90.)
            } else {
                (1., 100., 1., 50.)
            },
        ] {
            let value = cx.new(|_| {
                SliderState::new()
                    .min(min)
                    .max(max)
                    .step(step)
                    .default_value(initial)
            });
            cx.subscribe(&value, |_, _, _: &SliderEvent, cx| cx.notify())
                .detach();
            self.sliders.push(value);
        }
    }
}
pub(super) fn controls(a: &Layout, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut tools = row().flex_wrap().flex_none();
    for (i, (kind, zh, en, _)) in kinds().enumerate() {
        tools = tools.child(ctl(
            kind,
            l.t(zh, en),
            a.tab == Tab::Brush(i),
            cx,
            move |s, _, cx| s.city_tab(Tab::Brush(i), false, cx),
        ));
    }
    let mut pane = scroll("resource-brushes")
        .gap_3()
        .child(heading(l.t("资源笔刷", "Resource brushes")))
        .child(tools);
    let wind = a.tab == Tab::Brush(8);
    for (i, slider) in a.paint.sliders.iter().enumerate() {
        if (wind && i == 0) || (a.tab == Tab::Brush(10) && i == 1) {
            continue;
        }
        let label = if wind {
            l.t("风向 (°)", "Wind direction (°)")
        } else if i == 0 {
            l.t("半径 (m)", "Radius (m)")
        } else {
            l.t("强度 (%)", "Strength (%)")
        };
        pane = pane
            .child(
                row()
                    .justify_between()
                    .child(div().child(label))
                    .child(muted(p, format!("{:.0}", slider.read(cx).value().start()))),
            )
            .child(Slider::new(slider));
    }
    let n = a.draft["strokes"].as_array().map_or(0, Vec::len);
    pane = pane
        .child(muted(
            p,
            l.t(
                "在地图上拖动绘制。风向只能放置在城市范围内。",
                "Drag on the map to paint. Place wind within a city.",
            ),
        ))
        .child(muted(p, format!("{n} / 16384")));
    if n != 0 {
        pane = pane.child(ctl(
            "map-undo-brush",
            l.t("撤销上一笔", "Undo last stroke"),
            false,
            cx,
            |s, _, cx| {
                s.mutate_map(cx, |a| {
                    a.draft["strokes"].as_array_mut().unwrap().pop();
                })
            },
        ));
    }
    stack().flex_1().child(pane)
}
impl Studio {
    pub(super) fn map_stamp(&mut self, uv: Vec2, begin: bool, cx: &mut Context<Self>) {
        if self.shell.working || uv.min_element() < 0. || uv.max_element() > 1. {
            return;
        }
        let l = self.language;
        let a = active(self);
        let Tab::Brush(i) = a.tab else { return };
        let Some((kind, _, _, _)) = kinds().nth(i) else {
            return;
        };
        let side = a.draft["sideMeters"].as_f64().unwrap_or(8192.) as f32;
        let q = (uv - Vec2::splat(0.5)) * Vec2::new(side, -side);
        let r = a.paint.sliders[0].read(cx).value().start();
        let value = a.paint.sliders[1].read(cx).value().start();
        if !begin
            && (kind == "wind"
                || a.paint
                    .drag
                    .is_none_or(|last| last.distance(q) < (r * 0.2).max(4.)))
        {
            return;
        }
        if kind == "wind"
            && !cities(&a.draft).iter().any(|c| {
                let n = |key: &str| c[key].as_f64().unwrap_or_default() as f32;
                let delta = (q - Vec2::new(n("x"), n("y"))).abs();
                delta.x <= n("size") * 0.5 && delta.y <= n("size") * 0.5
            })
        {
            return;
        }
        let strength = if kind == "wind" {
            value
        } else {
            (value * 65534. / 100.).round()
        };
        let strokes = a.draft["strokes"].as_array_mut().unwrap();
        if strokes.len() >= 16384 {
            self.failed = Some(
                l.t(
                    "已达到地图笔划上限。",
                    "The map stroke limit has been reached.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        let start = if begin { q } else { a.paint.drag.unwrap_or(q) };
        let n = ((start.distance(q) / r).ceil() as usize)
            .max(1)
            .min(16384 - strokes.len());
        for j in 1..=n {
            let point = start.lerp(q, j as f32 / n as f32);
            strokes
                .push(json!({"kind":kind,"x":point.x,"y":point.y,"radius":r,"strength":strength}));
        }
        a.paint.drag = Some(q);
        a.modified = true;
        self.saved = false;
        cx.notify()
    }
}

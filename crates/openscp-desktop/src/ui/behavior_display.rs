//! ModAssetWorkbench.vue, lines 1042-1119. Preview controls are local and
//! remain independent of both the document undo history and the model cache.
use super::*;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
use gpui_component::{Sizable, tooltip::Tooltip};

#[derive(IntoElement)]
struct Clock {
    hour: f32,
    owner: WeakEntity<Studio>,
}
impl RenderOnce for Clock {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let bound = w.use_keyed_state("asset-workbench-time", cx, |_, cx| {
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(24.)
                    .step(0.5)
                    .default_value(self.hour)
            });
            cx.subscribe(
                &slider,
                move |_: &mut Entity<SliderState>, _, SliderEvent::Change(n): &SliderEvent, cx| {
                    let _ = self.owner.update(cx, |s, cx| {
                        if let Some(b) = s.shell.flow.behavior.as_mut() {
                            b.assets.render.hour = n.start();
                            cx.notify();
                        }
                    });
                },
            )
            .detach();
            slider
        });
        let slider = bound.read(cx).clone();
        if slider.read(cx).value().start() != self.hour {
            slider.update(cx, |s, cx| s.sync_value(self.hour, cx));
        }
        Slider::new(&slider)
    }
}
pub(in super::super) fn toolbar(
    b: &Behaviors,
    p: Palette,
    cx: &Context<Studio>,
) -> impl IntoElement {
    let l = p.language;
    let r = b.assets.render;
    let mut bar = row()
        .id("asset-render-options")
        .flex_none()
        .max_w_full()
        .flex_wrap()
        .gap_1();
    let mut mode = row()
        .flex_none()
        .border_1()
        .border_color(rgb(p.line))
        .rounded(px(4.))
        .overflow_hidden();
    for (id, flag, label) in [
        ("asset-default", false, l.t("默认", "Default")),
        ("asset-refined", true, l.t("精细", "Refined")),
    ] {
        mode = mode.child(
            row()
                .id(id)
                .debug_selector(move || id.into())
                .h(px(26.))
                .px_2()
                .cursor_pointer().map(crate::ui::pressable)
                .text_size(px(12.))
                .text_color(rgb(if r.refined == flag { 0xffffff } else { p.muted }))
                .bg(rgb(if r.refined == flag {
                    p.primary
                } else {
                    p.surface
                }))
                .child(label)
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                    if let Some(b) = s.shell.flow.behavior.as_mut() {
                        b.assets.render.refined = flag;
                        cx.notify();
                    }
                })),
        );
    }
    bar = bar.child(mode);
    if r.refined {
        bar = bar.child(
            row()
                .id("asset-clock")
                .gap_1()
                .flex_none()
                .text_size(px(11.))
                .text_color(rgb(p.muted))
                .tooltip(move |w, cx| {
                    Tooltip::new(l.t(
                        "调整场景时段，预览昼夜光照。",
                        "Adjust the time to preview daylight and night lighting.",
                    )).rounded(crate::ui::control_radius())
                    .build(w, cx)
                })
                .child(l.t("时段", "Time"))
                .child(
                    div()
                        .w(px(86.))
                        .debug_selector(|| "asset-time-slider".into())
                        .child(Clock {
                            hour: r.hour,
                            owner: cx.weak_entity(),
                        }),
                )
                .child(div().min_w(px(34.)).child(format!(
                    "{:02}:{:02}",
                    r.hour as u32,
                    (r.hour.fract() * 60.) as u32
                ))),
        );
        for (id, label, on, hint) in [
            (
                "asset-power",
                l.t("供电", "Power"),
                r.powered,
                l.t("切换建筑供电", "Toggle building power"),
            ),
            (
                "asset-relief",
                l.t("浮雕", "Relief"),
                r.relief,
                l.t(
                    "使用第六个材质槽的高度贴图预览浮雕",
                    "Use the sixth material slot’s height map for relief",
                ),
            ),
            (
                "asset-neon",
                l.t("动态招牌", "Animated signs"),
                r.neon,
                l.t("霓虹招牌扫掠动画", "Animate neon sign decals"),
            ),
            (
                "asset-particles",
                l.t("渲染 Effect", "Render effects"),
                r.particles,
                b.assets.stage.particle_status(l).unwrap_or(l.t(
                    "按需加载并渲染粒子效果",
                    "Load and render particles on demand",
                )),
            ),
        ] {
            bar = bar.child(
                row()
                    .id(SharedString::from(format!("{id}-label")))
                    .gap(px(3.))
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(rgb(p.muted))
                    .tooltip(move |w, cx| Tooltip::new(hint).rounded(crate::ui::control_radius()).build(w, cx))
                    .child(div().debug_selector(move || id.into()).child(
                        Switch::new(id).small().checked(on).on_click(cx.listener(
                            move |s, on: &bool, _, cx| {
                                if let Some(b) = s.shell.flow.behavior.as_mut() {
                                    let r = &mut b.assets.render;
                                    match id {
                                        "asset-power" => r.powered = *on,
                                        "asset-relief" => r.relief = *on,
                                        "asset-neon" => r.neon = *on,
                                        _ => r.particles = *on,
                                    }
                                    cx.notify();
                                }
                            },
                        )),
                    ))
                    .child(label),
            );
        }
    }
    bar
}

//! RoadDraftSection.vue dropGap: each half-strip maps to the gap before
//! or after its centre. GPUI takes care of drag threshold and cancellation.
use super::*;
#[derive(Clone, Copy)]
pub(super) enum Origin {
    Library(usize),
    Row(usize),
}
#[derive(Clone, Copy)]
pub(super) struct StripDrag {
    pub(super) origin: Origin,
    pub(super) label: &'static str,
    pub(super) color: u32,
}
impl Render for StripDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded(px(4.))
            .bg(rgb(self.color))
            .text_color(rgb(0xffffff))
            .child(self.label)
    }
}
pub(super) fn drag_chip(
    source: &StripDrag,
    _: Point<Pixels>,
    _: &mut Window,
    cx: &mut App,
) -> Entity<StripDrag> {
    cx.new(|_| *source)
}
fn gap(index: usize, after: bool, p: Palette, cx: &Context<Studio>) -> Stateful<Div> {
    let dest = index + usize::from(after);
    div()
        .id(("road-drop", index * 2 + usize::from(after)))
        .debug_selector(move || format!("road-drop-{}-{}", index, usize::from(after)))
        .absolute()
        .top_0()
        .h_full()
        .w(relative(0.5))
        .when(after, |v| v.right_0())
        .when(!after, |v| v.left_0())
        .drag_over::<StripDrag>(move |style, _, _, _| {
            let style = style.bg(rgba(0x90cafa24)).border_color(rgb(p.primary));
            if after {
                style.border_r_4()
            } else {
                style.border_l_4()
            }
        })
        .on_drop(
            cx.listener(move |s, source: &StripDrag, _, cx| match source.origin {
                Origin::Library(kind) => s.road(InsertAt(kind, dest), cx),
                Origin::Row(i) if dest != i && dest != i + 1 => s.road(Drop(i, dest), cx),
                _ => {}
            }),
        )
}
pub(super) fn strip_row(
    parts: &[Value],
    selected: usize,
    total: f64,
    p: Palette,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    let l = p.language;
    let mut strips = div()
        .id("road-section")
        .flex()
        .w_full()
        .h(px(84.))
        .flex_none()
        .overflow_x_scroll();
    if parts.is_empty() {
        return strips.child(
            div()
                .id("road-empty")
                .border_1()
                .border_color(rgb(p.line))
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(muted(
                    p,
                    l.t("将道路组件拖放到此处。", "Drag a strip here."),
                ))
                .drag_over::<StripDrag>(move |d, _, _, _| d.border_2().border_color(rgb(p.primary)))
                .on_drop(cx.listener(|s, source: &StripDrag, _, cx| {
                    if let Origin::Library(kind) = source.origin {
                        s.road(InsertAt(kind, 0), cx);
                    }
                })),
        );
    }
    for (i, part) in parts.iter().enumerate() {
        let Some(&(_, zh, en, _, color, mark)) = STRIPS.iter().find(|v| part["kind"] == v.0) else {
            continue;
        };
        let width = part["width"].as_f64().unwrap_or_default();
        let label = l.t(zh, en);
        strips = strips.child(
            stack()
                .id(("road-strip", i))
                .debug_selector(move || format!("road-strip-{i}"))
                .relative()
                .flex_none()
                .min_w(px(44.))
                .w(relative((width / total.max(0.001)) as f32))
                .h_full()
                .bg(rgb(p.surface))
                .text_color(rgb(p.ink))
                .items_center()
                .justify_center()
                .border_2()
                .border_color(rgb(if i == selected { p.ring } else { p.side }))
                .cursor_pointer().map(crate::ui::pressable)
                .child(
                    div()
                        .h(px(34.))
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(19.))
                        .bg(rgb(match part["kind"].as_str() {
                            Some("walk" | "margin") => p.bg,
                            Some("forward" | "backward") => 0xb8c0ca,
                            _ => color,
                        }))
                        .when(
                            matches!(part["kind"].as_str(), Some("forward" | "backward")),
                            |v| v.text_color(rgb(0x1f2937)),
                        )
                        .child(mark),
                )
                .child(div().truncate().text_size(px(11.)).child(label))
                .child(div().text_size(px(11.)).child(if l.0 {
                    format!("{width} m")
                } else {
                    format!("{width} 米")
                }))
                .child(gap(i, false, p, cx))
                .child(gap(i, true, p, cx))
                .on_click(cx.listener(move |s, _, _, cx| s.road(Pick(i), cx)))
                .on_drag(
                    StripDrag {
                        origin: Origin::Row(i),
                        label,
                        color,
                    },
                    drag_chip,
                ),
        );
    }
    strips
}

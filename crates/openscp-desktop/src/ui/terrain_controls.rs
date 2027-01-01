//! Inspector tools share the viewport's native height pick and brush history.
use super::*;

pub(super) fn controls(ed: &Editor, l: Locale, cx: &Context<Studio>) -> Div {
    let p = *cx.global::<Palette>();
    let mut tools = div().flex().flex_col().flex_none().gap_2().child(
        row()
            .flex_wrap()
            .child(button(
                l.t("地形柔化", "Smooth terrain"),
                ed.tool == Tool::Smooth,
                Action::Select(Tool::Smooth),
                cx,
            ))
            .child(button(
                l.t("采样海拔 · I", "Sample height · I"),
                ed.tool == Tool::Sample,
                Action::Select(Tool::Sample),
                cx,
            )),
    );
    tools = tools.child(button(
        l.t("区域平整", "Flatten area"),
        ed.tool == Tool::Flatten,
        Action::Select(Tool::Flatten),
        cx,
    ));
    if ed.tool == Tool::Flatten {
        tools = tools.child(area_controls(ed, l, cx));
    }
    if ed.tool != Tool::Flatten
        && let Some(value) = ed.terrain.reference()
    {
        tools = tools.child(
            row()
                .flex_wrap()
                .child(caption(format!(
                    "{} {:.2} m",
                    l.t("找平目标", "Level target"),
                    value as f32 / ed.doc.scale - 1024.
                )))
                .child(
                    div()
                        .id("terrain-unpin")
                        .cursor_pointer().map(crate::ui::pressable)
                        .text_size(px(12.))
                        .text_color(rgb(p.brand))
                        .hover(|d| d.underline())
                        .child(l.t("解除", "Release"))
                        .on_click(cx.listener(|s, _, _, cx| {
                            if !s.busy
                                && let Some(ed) = &mut s.editor
                            {
                                ed.finish();
                                ed.terrain.release();
                                cx.notify()
                            }
                        })),
                ),
        );
    }
    if ed.tool == Tool::Sample {
        tools = tools.child(caption(l.t(
            "点击地形锁定海拔，随后用平整笔刷绘制。",
            "Click terrain to lock a height and switch to Level.",
        )));
    }
    if ed.tool.brush() || ed.tool == Tool::Sample {
        let mut readout = div()
            .flex()
            .flex_col()
            .gap_1()
            .rounded(px(4.))
            .bg(rgb(p.bg))
            .px_2()
            .py_2();
        if let Some(s) = ed.terrain_reading() {
            let offset = s.elevation - ed.doc.sea;
            readout = readout
                .child(caption(format!("X {:.1}   Y {:.1} m", s.xy.x, s.xy.y)))
                .child(caption(format!(
                    "{} {:.2} m",
                    l.t("海拔", "Elevation"),
                    s.elevation
                )))
                .child(caption(format!(
                    "{} {:.2} m",
                    if offset < 0. {
                        l.t("水深", "Depth")
                    } else {
                        l.t("高出海面", "Above sea")
                    },
                    offset.abs()
                )))
                .child(caption(format!("{} {:.1}%", l.t("坡度", "Grade"), s.grade)));
        } else {
            readout = readout.child(caption(l.t(
                "移动到地形上查看海拔和坡度。",
                "Hover over terrain for elevation and grade.",
            )));
        }
        tools = tools.child(readout).child(caption(format!(
            "{} {:.1} m",
            l.t("笔刷半径", "Brush radius"),
            ed.brush_radius_cells() * ed.terrain_cell_meters()
        )));
    }
    tools
}

fn area_controls(ed: &Editor, l: Locale, cx: &Context<Studio>) -> Div {
    let p = *cx.global::<Palette>();
    let (radius, amount, count) = ed.flatten_controls();
    let mut view = div().flex().flex_col().gap_1().flex_none();
    for (i, label, value, small, big) in [
        (0usize, l.t("半径", "Radius"), format!("{radius} m"), 8, 64),
        (1, l.t("平整力度", "Strength"), format!("{amount}%"), 1, 10),
    ] {
        let mut line = row().gap_1().justify_between();
        for (k, delta) in [-big, -small, small, big].into_iter().enumerate() {
            line = line.child(
                div()
                    .id(("flat-step", 4 * i + k))
                    .h(px(24.))
                    .flex_1()
                    .flex()
                    .justify_center()
                    .items_center()
                    .text_size(px(11.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(rgb(p.line))
                    .cursor_pointer().map(crate::ui::pressable)
                    .hover(move |d| d.bg(rgb(p.hover)))
                    .child(format!("{delta:+}"))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if !s.busy
                            && let Some(ed) = &mut s.editor
                        {
                            let (r, a, _) = ed.flatten_controls();
                            if i == 0 {
                                ed.set_flatten(r.saturating_add_signed(delta), a)
                            } else {
                                ed.set_flatten(r, a.saturating_add_signed(delta))
                            }
                            cx.notify();
                        }
                    })),
            );
        }
        view = view
            .child(
                row()
                    .justify_between()
                    .child(caption(label))
                    .child(caption(value)),
            )
            .child(line);
    }
    view=view.child(caption(format!("{count} / 4096 · {}",l.t("路径点","Path points"))))
        .child(caption(l.t("拖动后松开以平整。继续绘制可扩展同一区域，调整参数会开始新区域。","Release to flatten. Keep drawing to extend the area. Changing the settings starts a new area.")))
        .child(div().id("flat-reset").cursor_pointer().map(crate::ui::pressable).rounded(px(4.)).px_2().py_1().text_size(px(12.))
            .text_color(rgb(p.brand)).hover(move|d|d.bg(rgb(p.hover)))
            .child(l.t("开始新的平整区域","Start a new flat area"))
            .on_click(cx.listener(|s,_,_,cx|{
                if !s.busy && let Some(ed)=&mut s.editor{ed.finish();ed.reset_flatten();cx.notify();}
            })));
    if let Some(error) = ed.flatten_error() {
        let reason = if error == "mapEditor.areaTooLarge" {
            l.t(
                "区域过大，无法完整撤销。请分区绘制。",
                "Area exceeds the undo budget. Draw smaller areas.",
            )
        } else {
            l.t("区域平整失败", "Could not flatten this area")
        };
        view = view.child(caption(format!("{reason} · {error}")).text_color(rgb(p.danger)));
    }
    view
}

//! Inspector tools share the viewport's native height pick and brush history.
use super::*;

pub(super) fn controls(ed: &Editor, l: Locale, cx: &Context<Studio>) -> Div {
    let p = *cx.global::<Palette>();
    let mut tools = div().flex().flex_col().flex_none().gap_2().child(
        row()
            .flex_wrap()
            .child(button(
                l.t("平滑", "Smooth"),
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
    if let Some(value) = ed.terrain.reference() {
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
                        .cursor_pointer()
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
            ed.radius as f32 * ed.terrain_cell_meters()
        )));
    }
    tools
}

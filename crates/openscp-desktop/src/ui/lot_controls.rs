use super::*;
use crate::edit::LotAction;
use gpui_component::{switch::Switch, tooltip::Tooltip};

const COLORS: [[u8; 3]; 12] = [
    [218, 215, 204],
    [184, 179, 167],
    [128, 128, 128],
    [88, 92, 105],
    [67, 66, 65],
    [41, 47, 59],
    [182, 109, 90],
    [199, 152, 93],
    [208, 194, 148],
    [126, 154, 89],
    [66, 110, 68],
    [63, 121, 162],
];

pub(super) fn controls(ed: &Editor, l: Locale, cx: &Context<Studio>) -> Div {
    let lot = ed.doc.lot.as_ref().unwrap();
    let p = *cx.global::<Palette>();
    let i = ed.lot_slot;
    let mat = &lot.meta["colors"][i];
    let mut controls = div().flex().flex_col().gap_2().child(
        row()
            .justify_between()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(l.t("Lot 地面", "Lot ground")),
            )
            .child(caption(format!(
                "{} × {} m",
                lot.meta["size"][0], lot.meta["size"][1]
            ))),
    );
    let mut slots = row().justify_between();
    for (j, color) in lot.palette().iter().enumerate() {
        let ink = gpui::rgba(u32::from_be_bytes([
            (color[0] * 255.).round() as u8,
            (color[1] * 255.).round() as u8,
            (color[2] * 255.).round() as u8,
            255,
        ]));
        slots = slots.child(
            div()
                .id(("slot", j))
                .w(px(39.))
                .h(px(40.))
                .flex()
                .flex_col()
                .justify_center()
                .items_center()
                .border_1()
                .border_color(rgb(if i == j { p.brand } else { p.hover }))
                .rounded(px(4.))
                .cursor_pointer().map(crate::ui::pressable)
                .bg(rgb(if i == j { p.active } else { p.bg }))
                .child(
                    div()
                        .h(px(8.))
                        .w(px(27.))
                        .rounded(px(2.))
                        .bg(ink)
                        .opacity(if color[3] > 0. { 1. } else { 0.3 }),
                )
                .child(caption(format!(
                    "{}{}",
                    if color[3] > 0. { "" } else { "+" },
                    j + 1
                )))
                .on_click(
                    cx.listener(move |s, _, w, cx| s.action(Action::Lot(LotAction::Use(j)), w, cx)),
                ),
        );
    }
    controls = controls.child(slots).child(
        row()
            .justify_between()
            .child(button(
                l.t("绘制", "Paint"),
                ed.tool == Tool::Paint,
                Action::Select(Tool::Paint),
                cx,
            ))
            .child(button(
                l.t("擦除", "Erase"),
                ed.tool == Tool::Erase,
                Action::Select(Tool::Erase),
                cx,
            ))
            .child(button(
                l.t("取样", "Pick"),
                ed.tool == Tool::Sample,
                Action::Select(Tool::Sample),
                cx,
            )),
    );
    let mut colors = row().gap_1().flex_wrap();
    for (j, rgb8) in COLORS.into_iter().enumerate() {
        colors = colors.child(
            div()
                .id(("lot-color", j))
                .size(px(26.))
                .rounded(px(3.))
                .cursor_pointer().map(crate::ui::pressable)
                .bg(rgb(u32::from_be_bytes([0, rgb8[0], rgb8[1], rgb8[2]])))
                .when((0..3).all(|k| mat[k] == rgb8[k]), |d| {
                    d.border_2().border_color(rgb(p.brand))
                })
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.action(Action::Lot(LotAction::Color(rgb8)), w, cx)
                })),
        )
    }
    controls = controls
        .child(
            row()
                .justify_between()
                .child(caption(l.t("材质色", "Material")))
                .child(caption(format!(
                    "#{:02X}{:02X}{:02X}",
                    mat[0].as_u64().unwrap_or(0),
                    mat[1].as_u64().unwrap_or(0),
                    mat[2].as_u64().unwrap_or(0)
                ))),
        )
        .child(colors);
    for (id, label, value, base) in [
        (0usize, l.t("材质图案", "Pattern"), &mat[3], false),
        (1, l.t("底图", "Base tile"), &lot.meta["baseTile"], true),
    ] {
        if let Some(atlas) = &ed.doc.lot_atlas {
            let selected = value.as_i64().unwrap_or_default();
            let mut palette = div().id(("atlas", id)).flex().flex_col().gap_1();
            for r in 0..2 {
                let mut tiles = row().gap_0().justify_between();
                for j in r * 8..r * 8 + 8 {
                    let selected_tile = j as i64 == selected;
                    let delta = j as i64 - selected;
                    tiles = tiles.child(
                        div()
                            .id(("pattern", id * 16 + j))
                            .cursor_pointer().map(crate::ui::pressable)
                            .size(px(21.))
                            .flex_none()
                            .rounded(px(3.))
                            .border_2()
                            .border_color(rgb(if selected_tile { p.brand } else { p.surface }))
                            .hover(move |s| s.border_color(rgb(p.brand)))
                            .when_some(atlas.tiles[j].clone(), |tile, texture| {
                                tile.child(img(texture).size_full())
                            })
                            .tooltip(move |w, cx| {
                                Tooltip::new(format!("{label} · {j}")).rounded(crate::ui::control_radius()).build(w, cx)
                            })
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.action(Action::Lot(LotAction::Pattern(delta, base)), w, cx)
                            })),
                    );
                }
                palette = palette.child(tiles);
            }
            controls = controls
                .child(
                    row()
                        .justify_between()
                        .child(caption(label))
                        .child(caption(format!("{selected:02}"))),
                )
                .child(palette);
            continue;
        }
        controls = controls.child(
            row()
                .id(("lot-tile", id))
                .justify_between()
                .child(caption(label))
                .child(
                    row()
                        .child(button(
                            "‹",
                            false,
                            Action::Lot(LotAction::Pattern(-1, base)),
                            cx,
                        ))
                        .child(format!("{value:>2}"))
                        .child(button(
                            "›",
                            false,
                            Action::Lot(LotAction::Pattern(1, base)),
                            cx,
                        )),
                ),
        )
    }
    let raised = lot.meta["outlineSlots"][i] == true
        && lot.meta["borderWidths"][i].as_f64().is_some_and(|v| v > 0.);
    controls = controls.child(
        row()
            .justify_between()
            .child(caption(l.t("立体描边", "Raised edges")))
            .child(
                Switch::new("lot-edges")
                    .checked(raised)
                    .on_click(cx.listener(|s, value: &bool, w, cx| {
                        s.action(Action::Lot(LotAction::Raised(*value)), w, cx)
                    })),
            ),
    );
    if lot.applied {
        controls = controls.child(caption(l.t("已关联场景", "Linked to scene")))
    } else if lot.can_apply {
        controls = controls.child(button(
            l.t("将地面应用到场景", "Apply to scene"),
            false,
            Action::Lot(LotAction::Apply),
            cx,
        ))
    }
    controls.child(caption(if ed.doc.lot_atlas.is_some() {
        l.t("共享图集 · 实时预览", "Shared atlas · Live preview")
    } else {
        l.t("无图集，显示材质色", "Atlas unavailable · Solid colors")
    }))
}

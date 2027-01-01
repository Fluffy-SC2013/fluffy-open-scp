//! AssetLotPanel.vue and streetFacing.ts. The mounting edge is independent of
//! the scene transform; switching it must never rotate paths, lights or ground.
use super::*;
#[path="behavior_shelves.rs"]
pub(super) mod shelves;

impl Behaviors {
    pub(in crate::ui::shell) fn lot_facing(&self) -> usize {
        let data = &self.draft.data;
        data["streetFacingDegrees"]
            .as_u64()
            .or_else(|| data["menu"]["streetFacingDegrees"].as_u64())
            .filter(|n| matches!(n, 0 | 90 | 180 | 270))
            .unwrap_or_default() as usize
            / 90
    }
}

pub(super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let data = &b.draft.data;
    let mut body = stack().gap_3().flex_none();
    if !data["lotSize"].is_array() {
        return body.child(muted(
            p,
            l.t(
                "加载资产后显示地块信息。",
                "Load an asset to see its lot dimensions.",
            ),
        ));
    }
    let native = data["source"] == "native" || b.assets.native.is_some();
    let mut size = row().gap_2().flex_none();
    for (i, id, title) in [
        (
            0,
            "asset-width",
            l.t("地块宽度（X, m）", "Lot width (X, m)"),
        ),
        (
            1,
            "asset-depth",
            l.t("地块深度（Z, m）", "Lot depth (Z, m)"),
        ),
    ] {
        let key = Key::Size(i);
        let mut cell = stack().gap_1().flex_1().child(muted(p, title));
        if native {
            cell = cell.child(
                muted(p, key.display(data))
                    .p_2()
                    .bg(rgb(p.bg))
                    .rounded(crate::ui::control_radius()),
            );
        } else if let Some(e) = b.assets.editing.as_ref().filter(|v| v.key == key) {
            cell = cell.child(Input::new(&e.input).w_full()).child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        ctl(
                            "asset-field-apply",
                            l.t("应用", "Apply"),
                            true,
                            cx,
                            |s, _, cx| s.edit_behavior(cx, |_, _| {}),
                        )
                        .debug_selector(|| "asset-field-apply".into()),
                    )
                    .child(ctl(
                        "asset-field-cancel",
                        l.t("取消", "Cancel"),
                        false,
                        cx,
                        |s, _, cx| {
                            if let Some(b) = s.shell.flow.behavior.as_mut() {
                                b.assets.editing = None;
                                s.failed = None;
                                cx.notify();
                            }
                        },
                    )),
            );
        } else {
            cell = cell.child(
                item(id, false, cx, move |s, w, cx| start_edit(s, key, w, cx))
                    .debug_selector(move || id.into())
                    .bg(rgb(p.bg))
                    .border_1()
                    .border_color(rgb(p.line))
                    .rounded(crate::ui::control_radius())
                    .text_size(px(12.))
                    .child(key.display(data)),
            );
        }
        size = size.child(cell);
    }
    body = body.child(size);
    let current = b.lot_facing();
    let labels = [
        l.t("+Y 前", "+Y front"),
        l.t("−X 左", "−X left"),
        l.t("−Y 后", "−Y back"),
        l.t("+X 右", "+X right"),
    ];
    let edge = |i: usize| {
        let active = i == current;
        let (width, height) = if i % 2 == 0 { (78., 55.) } else { (55., 78.) };
        stack()
            .id(("asset-facing", i))
            .debug_selector(move || format!("asset-facing-{i}"))
            .flex_none()
            .w(px(width))
            .h(px(height))
            .items_center()
            .justify_center()
            .rounded(crate::ui::control_radius())
            .border_1()
            .border_color(rgb(if active { p.ring } else { p.line }))
            .cursor_pointer().map(crate::ui::pressable)
            .bg(rgb(p.bg))
            .when(active, |d| d.bg(rgb(p.active)))
            .hover(|d| d.border_color(rgb(p.ring)))
            .child(div().text_size(px(10.)).child(["▲", "◀", "▼", "▶"][i]))
            .child(div().text_size(px(10.)).child(labels[i]))
            .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    b.mutate(|d| d.data["streetFacingDegrees"] = json!(i * 90))
                });
            }))
    };
    let diagram = stack()
        .flex_none()
        .items_center()
        .gap_1()
        .child(edge(0))
        .child(
            row()
                .gap_1()
                .child(edge(1))
                .child(
                    row()
                        .justify_center()
                        .size(px(78.))
                        .bg(rgb(p.bg))
                        .border_1()
                        .border_color(rgb(p.line))
                        .rounded(crate::ui::control_radius())
                        .child(muted(p, l.t("地块", "Lot"))),
                )
                .child(edge(3)),
        )
        .child(edge(2));
    body.child(panel(p).p_2().gap_2().flex_none()
        .child(row().justify_between().child(heading(l.t("临街放置边","Street placement edge"))).child(muted(p,labels[current])))
        .child(muted(p,l.t("选择建筑在游戏里贴路的一边。工作台保留模型、地面和附属组件的原有布局。","Choose which edge meets the road in-game. The model, ground, and attachments keep their workbench layout.")))
        .child(diagram))
        .child(muted(p,if native{l.t("地块尺寸来自游戏包，只读。","Read-only lot dimensions from the game package.")}else{l.t("地块尺寸由模型包围盒推导，可手动调整。","The dimensions are derived from the model bounds and can be edited.")}))
}

use super::*;
use crate::edit::RouteAction as Cmd;
use gpui_component::switch::Switch;
pub(super) fn controls(ed: &Editor, l: Locale, cx: &Context<Studio>) -> Div {
    let mut panel = div().flex().flex_col().gap_2().flex_none();
    let action = |label: &'static str, cmd| button(label, false, Action::Route(cmd), cx);
    let mut create = row().flex_wrap();
    for (kind, name) in [
        ("road", l.t("道路", "Road")),
        ("highway", l.t("高速", "Highway")),
        ("rail", l.t("铁路", "Rail")),
        ("shipping", l.t("航运", "Shipping")),
        ("shore", l.t("岸线", "Shore")),
    ] {
        create = create.child(action(name, Cmd::New(kind)))
    }
    panel = panel
        .child(caption(l.t("新建路线", "New route")))
        .child(create);
    if let Some(lane) = ed.routes().get(ed.route.lane) {
        panel = panel
            .child(
                row()
                    .child(action("‹", Cmd::Cycle(-1)))
                    .child(caption(format!(
                        "{} / {}",
                        ed.route.lane + 1,
                        ed.routes().len()
                    )))
                    .child(action("›", Cmd::Cycle(1))),
            )
            .child(caption(format!(
                "{}  ·  {}  ·  {}",
                lane.id,
                match lane.kind.as_str() {
                    "highway" => l.t("高速", "Highway"),
                    "road" => l.t("道路", "Road"),
                    "rail" => l.t("铁路", "Rail"),
                    "shipping" => l.t("航运", "Shipping"),
                    "shore" => l.t("岸线", "Shore"),
                    "air" => l.t("航空", "Air"),
                    other => other,
                },
                lane.vertices.len()
            )))
            .child(caption(l.t(
                "单击空白处添加控制点，拖动已有点调整位置。",
                "Click to add a point. Drag a point to move it.",
            )));
        let snap = lane.snap_to_ground == Some(true);
        if lane.manual_elevation != Some(true)
            && matches!(lane.kind.as_str(), "road" | "highway" | "rail")
        {
            panel = panel.child(
                Switch::new("snap")
                    .label(l.t("贴合地形", "Follow terrain"))
                    .checked(snap)
                    .on_click(cx.listener(|s, v: &bool, w, cx| {
                        s.action(Action::Route(Cmd::Snap(*v)), w, cx)
                    })),
            )
        }
        panel = panel.child(
            Switch::new("smooth")
                .label(l.t("平滑路线", "Smooth route"))
                .checked(lane.smooth.unwrap_or(snap))
                .on_click(cx.listener(|s, v: &bool, w, cx| {
                    s.action(Action::Route(Cmd::Smooth(*v)), w, cx)
                })),
        );
        if let Some(i) = ed.route.point {
            let [x, y, z] = lane.vertices[i];
            panel = panel.child(caption(format!("#{}    X {x:.1}    Y {y:.1}", i + 1)));
            if !snap || lane.manual_elevation == Some(true) {
                panel = panel.child(
                    row()
                        .child(action("Z −", Cmd::Height(-1.)))
                        .child(caption(format!("{z:.1} m")))
                        .child(action("Z +", Cmd::Height(1.))),
                )
            }
            panel = panel.child(action(l.t("删除控制点", "Delete point"), Cmd::DeletePoint));
        }
        panel = panel.child(action(l.t("删除路线", "Delete route"), Cmd::DeleteRoute));
    }
    panel
}

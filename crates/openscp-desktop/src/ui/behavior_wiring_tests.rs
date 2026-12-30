use super::{
    Arc, Locale, Page, Palette, Studio, Value, apply_controls, id, mod_project_list, nodes,
};
use gpui::{AppContext, MouseButton, TestAppContext, VisualTestContext, point, px, size};
fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let rect = cx.debug_bounds(selector).expect(selector);
    assert!(
        rect.size.width > px(0.) && rect.size.height > px(0.),
        "{selector}"
    );
    cx.simulate_click(rect.center(), Default::default());
    cx.run_until_parked();
}
fn drag(cx: &mut VisualTestContext, source: &'static str, target: Option<&'static str>) {
    let start = cx.debug_bounds(source).expect(source).center();
    let end = target
        .map(|t| cx.debug_bounds(t).expect(t).center())
        .unwrap_or_else(|| start + point(px(26.), px(-18.)));
    let button = MouseButton::Left;
    cx.simulate_mouse_down(start, button, Default::default());
    cx.simulate_mouse_move(start + point(px(8.), px(0.)), button, Default::default());
    cx.simulate_mouse_move(end, button, Default::default());
    cx.simulate_mouse_up(end, button, Default::default());
    cx.run_until_parked();
}
fn leaf(data: &Value) -> Value {
    nodes(data).iter().find(|n| id(n) == "leaf-park-1").unwrap()["position"].clone()
}
#[test]
fn studio_behavior_wiring_drag_reject_undo_redo_save_and_reopen() {
    let (folder, services, project) = super::super::tests::isolated();
    let selected = services
        .block_on(mod_project_list(&services.state))
        .unwrap()
        .into_iter()
        .find(|p| p.rel_path == project)
        .unwrap();
    let mut app = TestAppContext::single();
    app.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let mut handle = None;
    let (_, cx) = app.add_window_view(|w, cx| {
        let studio = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.compact = true;
            s.shell.services = Some(Arc::new(services));
            s
        });
        handle = Some(studio.clone());
        gpui_component::Root::new(studio, w, cx)
    });
    let view = handle.unwrap();
    cx.simulate_resize(size(px(1360.), px(1024.)));
    cx.update(|w, cx| view.update(cx, |s, cx| s.go(Page::Projects, w, cx)));
    cx.run_until_parked();
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            s.choose_project(selected, cx);
            s.focus.focus(w);
        })
    });
    cx.run_until_parked();
    for selector in [
        "repo-develop",
        "asset-behavior",
        "asset-logic",
        "logic-add-building-info",
        "logic-add-park",
        "logic-unlink",
    ] {
        click(cx, selector);
    }
    let snapshot = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            view.read(cx)
                .shell
                .flow
                .behavior
                .as_ref()
                .unwrap()
                .draft
                .data
                .clone()
        })
    };
    let before = snapshot(cx);
    assert_eq!(before["logic"]["edges"].as_array().unwrap().len(), 2);
    drag(
        cx,
        "logic-port-leaf-park-1-out",
        Some("logic-port-asset-info"),
    );
    assert_eq!(snapshot(cx), before);
    cx.update(|_, cx| assert!(view.read(cx).failed.is_some()));
    drag(
        cx,
        "logic-port-leaf-park-1-out",
        Some("logic-port-core-1-leaf"),
    );
    let connected = snapshot(cx);
    assert_eq!(connected["logic"]["edges"].as_array().unwrap().len(), 3);
    assert!(
        connected["logic"]["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["source"] == "leaf-park-1"
                && e["target"] == "core-1"
                && e["targetHandle"] == "leaf")
    );
    click(cx, "behavior-undo");
    assert_eq!(snapshot(cx), before);
    click(cx, "behavior-redo");
    assert_eq!(snapshot(cx), connected);
    let original = cx
        .debug_bounds("logic-node-leaf-park-1")
        .unwrap()
        .size
        .width;
    click(cx, "logic-plus");
    assert!(
        cx.debug_bounds("logic-node-leaf-park-1")
            .unwrap()
            .size
            .width
            > original
    );
    click(cx, "logic-fit");
    drag(cx, "logic-node-leaf-park-1", None);
    let moved = snapshot(cx);
    assert_ne!(leaf(&moved), leaf(&connected));
    click(cx, "behavior-undo");
    assert_eq!(snapshot(cx), connected);
    click(cx, "behavior-redo");
    assert_eq!(snapshot(cx), moved);
    let card = cx
        .debug_bounds("logic-inline-leaf-park-1")
        .expect("inline park editor");
    let field = cx
        .debug_bounds("behavior-field-residentCapacity")
        .expect("park capacity");
    assert!(card.contains(&field.center()));
    click(cx, "behavior-field-residentCapacity");
    click(cx, "behavior-edit-residentCapacity");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("137");
    cx.run_until_parked();
    cx.update(|_,cx|{
        let s=view.read(cx);
        let b=s.shell.flow.behavior.as_ref().unwrap();
        assert_eq!(b.edit.as_ref().expect("input stays mounted").text(cx),"137","{:?}",s.failed);
    });
    let apply=cx.debug_bounds("behavior-apply").unwrap();
    assert!(card.contains(&apply.center()), "{apply:?} {card:?}");
    click(cx, "behavior-apply");
    cx.update(|_,cx|{
        let s=view.read(cx);
        assert!(s.failed.is_none() && s.shell.flow.behavior.as_ref().unwrap().edit.is_none(),"apply did not commit: {:?}",s.failed);
    });
    let edited = snapshot(cx);
    assert_eq!(
        edited["logic"]["params"]["leaf-park-1"]["residentCapacity"],
        137
    );
    assert_eq!(leaf(&edited), leaf(&moved));
    click(cx, "behavior-undo");
    assert_eq!(snapshot(cx), moved);
    click(cx, "behavior-redo");
    let moved = snapshot(cx);
    assert_eq!(moved, edited);
    cx.update(|_, cx| view.update(cx, |s, cx| s.change_language(cx)));
    cx.run_until_parked();
    click(cx, "behavior-save");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_none(), "{:?}", s.failed);
    });
    let saved: Value =
        serde_json::from_slice(&std::fs::read(folder.join("asset.lot.json")).unwrap()).unwrap();
    assert_eq!(saved["editor"]["workbench"]["logic"], moved["logic"]);
    for selector in ["behavior-back", "asset-behavior", "asset-logic"] {
        click(cx, selector);
    }
    assert_eq!(snapshot(cx)["logic"], moved["logic"]);
    assert!(cx.debug_bounds("logic-port-leaf-park-1-out").is_some());
}

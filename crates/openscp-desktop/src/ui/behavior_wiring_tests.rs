use super::{
    Arc, Locale, Page, Palette, Studio, Value, apply_controls, id, mod_project_list, nodes,
};
use gpui::{AppContext, TestAppContext, VisualTestContext, px, size};
fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let rect = cx.debug_bounds(selector).expect(selector);
    assert!(
        rect.size.width > px(0.) && rect.size.height > px(0.),
        "{selector}"
    );
    cx.simulate_click(rect.center(), Default::default());
    cx.run_until_parked();
}
#[test]
fn studio_behavior_form_automatic_links_undo_redo_save_and_reopen() {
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
        "asset-package",
        "asset-properties",
        "logic-add-building-info",
    ] {
        click(cx, selector);
    }
    let start = cx.debug_bounds("shift-start").unwrap().center();
    let end = start
        + gpui::point(
            cx.debug_bounds("shift-track").unwrap().size.width * 0.25,
            px(0.),
        );
    let btn = gpui::MouseButton::Left;
    cx.simulate_mouse_down(start, btn, Default::default());
    cx.simulate_mouse_move(end, btn, Default::default());
    cx.simulate_mouse_up(end, btn, Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
        assert_eq!(
            b.draft.data["logic"]["params"][&b.draft.selected]["schedule"],
            serde_json::json!([0, 0, 7, 7, 6, 6, 7, 6])
        );
    });
    click(cx, "behavior-undo");
    click(cx, "asset-logic");
    click(cx, "logic-add-park");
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
    cx.simulate_resize(size(px(1360.), px(1440.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("asset-utility-power.mode").is_some());
    let with_park = snapshot(cx);
    assert!(
        nodes(&with_park)
            .iter()
            .all(|n| super::attached(&with_park, n))
    );
    assert!(nodes(&with_park).iter().any(|n| id(n) == "leaf-park-1"));
    assert!(cx.debug_bounds("logic-port-leaf-park-1-out").is_none());
    click(cx, "behavior-undo");
    assert!(!nodes(&snapshot(cx)).iter().any(|n| id(n) == "leaf-park-1"));
    click(cx, "behavior-redo");
    assert_eq!(snapshot(cx), with_park);
    for (action, next) in [("asset-leaf-cancel", "98"), ("asset-leaf-apply", "99")] {
        click(cx, "leaf-edit-leaf-park-1");
        let bounds = cx
            .debug_bounds("asset-leaf-sheet")
            .expect("BehaviorLeafSheet");
        assert_eq!(bounds.size.width, px(420.));
        cx.update(|w, cx| {
            let field = view
                .read(cx)
                .shell
                .flow
                .behavior
                .as_ref()
                .unwrap()
                .assets
                .sheet
                .as_ref()
                .unwrap()
                .input("residentCapacity");
            field.update(cx, |v, cx| v.set_value(next, w, cx));
        });
        cx.run_until_parked();
        assert_eq!(snapshot(cx), with_park);
        click(cx, action);
        if action == "asset-leaf-cancel" {
            assert_eq!(snapshot(cx), with_park);
        } else {
            assert_eq!(
                snapshot(cx)["logic"]["params"]["leaf-park-1"]["residentCapacity"],
                99
            );
            click(cx, "behavior-undo");
            assert_eq!(snapshot(cx), with_park);
        }
    }
    cx.update(|_, cx| view.update(cx, |s, cx| s.change_language(cx)));
    cx.run_until_parked();
    click(cx, "behavior-save");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_none(), "{:?}", s.failed);
    });
    let saved: Value =
        serde_json::from_slice(&std::fs::read(folder.join("asset.lot.json")).unwrap()).unwrap();
    assert_eq!(saved["editor"]["workbench"]["logic"], with_park["logic"]);
    for selector in [
        "behavior-back",
        "asset-behavior",
        "asset-package",
        "asset-logic",
    ] {
        click(cx, selector);
    }
    assert_eq!(snapshot(cx)["logic"], with_park["logic"]);
}

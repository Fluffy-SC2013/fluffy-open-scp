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
    for (key, value) in [
        ("behavior-field-workers", "110"),
        ("behavior-field-w1", "200"),
        ("behavior-field-w2", "50"),
        ("behavior-field-w3", "0"),
        ("behavior-field-openingMinimum", "32"),
    ] {
        click(cx, key);
        cx.simulate_keystrokes("ctrl-a");
        cx.simulate_input(value);
        cx.run_until_parked();
        click(cx, "behavior-apply");
    }
    cx.update(|_, cx| {
        let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
        let info = &b.draft.data["logic"]["params"][&b.draft.selected];
        assert_eq!(info["workers"], 250, "{info}");
        assert_eq!(info["openingMinimum"], 32);
    });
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
    // Explicit amounts belong to the matching fieldset; garbage has no rate.
    cx.simulate_resize(size(px(1500.), px(2200.)));
    let core = cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let b = s.shell.flow.behavior.as_mut().unwrap();
            let key = id(nodes(&b.draft.data)
                .iter()
                .find(|n| n["kind"] == super::CORE)
                .unwrap())
            .to_owned();
            b.draft.selected = key.clone();
            b.mutate(|d| {
                for k in ["power", "water", "garbage"] {
                    d.data["logic"]["params"][&key][k] =
                        serde_json::json!({"mode":"explicit","amount":null,"rate":null});
                }
            });
            cx.notify();
            key
        })
    });
    cx.run_until_parked();
    for name in [
        "behavior-field-power.amount",
        "behavior-field-power.rate",
        "behavior-field-water.amount",
        "behavior-field-water.rate",
        "behavior-field-garbage.amount",
    ] {
        assert!(cx.debug_bounds(name).is_some(), "{name}");
    }
    assert!(cx.debug_bounds("behavior-field-garbage.rate").is_none());
    click(cx, "behavior-field-power.amount");
    cx.simulate_input("35");
    cx.run_until_parked();
    click(cx, "behavior-field-water.amount");
    assert_eq!(
        snapshot(cx)["logic"]["params"][&core]["power"]["amount"],
        35.
    );
    cx.simulate_input("2");
    cx.run_until_parked();
    click(cx, "behavior-field-garbage.amount");
    assert_eq!(
        snapshot(cx)["logic"]["params"][&core]["water"]["amount"],
        2.
    );
    cx.simulate_input("9");
    cx.run_until_parked();
    click(cx, "behavior-field-water.rate");
    assert_eq!(
        snapshot(cx)["logic"]["params"][&core]["garbage"]["amount"],
        9.
    );
    click(cx, "behavior-undo");
    assert!(snapshot(cx)["logic"]["params"][&core]["garbage"]["amount"].is_null());
    click(cx, "behavior-redo");
    assert_eq!(
        snapshot(cx)["logic"]["params"][&core]["garbage"]["amount"],
        9.
    );
    click(cx, "behavior-field-water.rate");
    cx.simulate_input("0");
    cx.run_until_parked();
    click(cx, "behavior-field-power.rate");
    cx.update(|_, cx| assert!(view.read(cx).failed.is_some()));
    assert!(snapshot(cx)["logic"]["params"][&core]["water"]["rate"].is_null());
    click(cx, "behavior-field-water.rate");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("5");
    cx.run_until_parked();
    click(cx, "behavior-field-power.rate");
    assert_eq!(snapshot(cx)["logic"]["params"][&core]["water"]["rate"], 5);
    click(cx, "logic-add-residence");
    click(cx, "leaf-edit-leaf-residence-1");
    assert!(cx.debug_bounds("asset-residence-profile").is_some());
    click(cx, "leaf-field-residentWorkers");
    cx.simulate_input("31");
    cx.run_until_parked();
    click(cx, "leaf-field-residentShoppers");
    cx.simulate_input("15");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let sheet = view
            .read(cx)
            .shell
            .flow
            .behavior
            .as_ref()
            .unwrap()
            .assets
            .sheet
            .as_ref()
            .unwrap();
        assert_eq!(sheet.input("residentWorkers").read(cx).value().as_ref(), "");
        assert_eq!(
            sheet.input("residentShoppers").read(cx).value().as_ref(),
            "15"
        );
    });
    click(cx, "asset-leaf-apply");
    cx.update(|_, cx| {
        let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
        assert!(
            !b.leaf_sheet_open(),
            "Apply must remain clickable after saving"
        );
    });
    let residential = &snapshot(cx)["logic"]["params"]["leaf-residence-1"];
    assert_eq!(residential["residentShoppers"], 15);
    assert!(residential["residentWorkers"].is_null());
}

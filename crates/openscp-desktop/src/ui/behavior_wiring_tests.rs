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
        "asset-logic",
        "logic-add-park",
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

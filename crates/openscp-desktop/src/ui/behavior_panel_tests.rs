use super::{Value, commands, service};

fn source() -> (std::path::PathBuf, Value) {
    let (folder, a, project) = super::super::super::tests::isolated();
    a.block_on(service::settings::settings_set_game_directory(
        &a.state,
        service::settings::GameDirectoryRequest {
            path: std::env::var("OPENSCP_GAME_DATA").unwrap(),
        },
    ))
    .unwrap();
    let lib = a
        .block_on(commands::panel_library(&a.state, project))
        .unwrap();
    assert!(lib["resources"].as_array().unwrap().len() > 100);
    (folder, lib)
}
#[test]
#[ignore = "offline comparison with the locally installed game and Vue panel editor"]
fn studio_panel_native_sources() {
    let (_, lib) = source();
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/studio-panel-parity-20261230");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("library.json"), serde_json::to_vec(&lib).unwrap()).unwrap();
}

#[cfg(windows)]
#[test]
#[ignore = "requires exported local sources and WebView2"]
fn studio_panel_native_render() {
    use super::native::{Request, Session};
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/studio-panel-parity-20261230");
    let lib: Value =
        serde_json::from_slice(&std::fs::read(dir.join("library.json")).unwrap()).unwrap();
    let request = Request {
        schema: lib["schema"].clone(),
        title: "Park".into(),
        hover: false,
        stage: 0,
        closed: false,
        annexes: false,
        controlnet: true,
        locale: "en-US",
    };
    let session = Session::start(std::sync::Arc::new(lib), dir.join("private-profile"));
    let frame = session.render(request).unwrap();
    eprintln!("{} {}", frame.report["dimensions"], frame.report["text"]);
    std::fs::write(dir.join("park.png"), frame.pixels).unwrap();
    std::fs::write(dir.join("park.json"), frame.report.to_string()).unwrap();
}

#[cfg(all(windows, feature = "overview-tests"))]
#[test]
#[ignore = "requires exported local panel sources and WebView2"]
fn studio_panel_canvas_interactions() {
    use super::{
        Arc, Locale, Page, Palette, Studio, apply_controls, json, mod_project_list, update,
    };
    use gpui::{AppContext, MouseButton, TestAppContext, VisualTestContext, point, px};
    fn click(cx: &mut VisualTestContext, id: &'static str) {
        let bounds = cx.debug_bounds(id).expect(id);
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    }
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/studio-panel-parity-20261230");
    let lib: Value =
        serde_json::from_slice(&std::fs::read(dir.join("library.json")).unwrap()).unwrap();
    let mut schema = lib["schema"].clone();
    schema["click"] = json!(["maintenance", "profit"]);
    schema["hover"] = json!(["feedback"]);
    let (_, services, project) = super::super::super::tests::isolated();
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
        let view = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.services = Some(Arc::new(services));
            s.shell.compact = true;
            s
        });
        handle = Some(view.clone());
        gpui_component::Root::new(view, w, cx)
    });
    let view = handle.unwrap();
    cx.simulate_resize(gpui::size(px(1350.), px(1150.)));
    cx.update(|w, cx| view.update(cx, |s, cx| s.go(Page::Projects, w, cx)));
    cx.run_until_parked();
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            s.choose_project(selected, cx);
            s.focus.focus(w);
        })
    });
    cx.run_until_parked();
    click(cx, "repo-develop");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert_eq!(s.shell.page, Page::Develop, "{:?}", s.failed);
        assert_eq!(s.shell.project.kind_name, "assets");
        assert!(s.failed.is_none(), "{:?}", s.failed);
        assert!(s.shell.flow.doc.is_some());
    });
    click(cx, "asset-behavior");
    cx.update(|_, cx| assert!(view.read(cx).shell.flow.behavior.is_some()));

    click(cx, "asset-package");
    click(cx, "asset-panels");
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            update(s, cx, |c| {
                c.library = Some(Arc::new(lib));
                c.mutate(|v| *v = schema);
            })
        })
    });
    cx.run_until_parked();
    let read = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let c = view
                .read(cx)
                .shell
                .flow
                .behavior
                .as_ref()
                .unwrap()
                .assets
                .panel
                .as_ref()
                .unwrap();
            (c.schema.clone(), c.mode, c.zoom, c.selected.clone())
        })
    };
    let hit = cx
        .debug_bounds("panel-hit-maintenance")
        .expect("actual SCRUI maintenance control");
    let before = read(cx).2;
    click(cx, "panel-zoom-0");
    assert!(read(cx).2 < before);
    click(cx, "panel-zoom-2");
    assert_eq!(before, read(cx).2);
    let start = hit.center();
    let end = cx.debug_bounds("panel-hit-profit").unwrap().center() + point(px(0.), px(28.));
    let button = MouseButton::Left;
    cx.simulate_mouse_down(start, button, Default::default());
    cx.simulate_mouse_move(start + point(px(8.), px(2.)), button, Default::default());
    cx.simulate_mouse_move(end, button, Default::default());
    cx.simulate_mouse_up(end, button, Default::default());
    cx.run_until_parked();
    assert_eq!(read(cx).0["click"], json!(["profit", "maintenance"]));
    click(cx, "panel-undo");
    assert_eq!(read(cx).0["click"], json!(["maintenance", "profit"]));
    click(cx, "panel-redo");
    assert_eq!(read(cx).0["click"], json!(["profit", "maintenance"]));
    click(cx, "panel-hit-maintenance");
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(read(cx).0["click"], json!(["maintenance", "profit"]));
    let before_pan = cx.debug_bounds("panel-hit-maintenance").unwrap().center();
    let empty = cx.debug_bounds("native-panel").unwrap().origin + point(px(20.), px(20.));
    let delta = point(px(19.), px(12.));
    cx.simulate_mouse_down(empty, button, Default::default());
    cx.simulate_mouse_move(empty + delta, button, Default::default());
    cx.simulate_mouse_up(empty + delta, button, Default::default());
    cx.run_until_parked();
    assert_eq!(
        before_pan + delta,
        cx.debug_bounds("panel-hit-maintenance").unwrap().center()
    );
    click(cx, "panel-hit-power");
    assert_eq!(read(cx).3.as_deref(), Some("power"));
    click(cx, "panel-remove");
    assert_eq!(read(cx).0["power"], false);
    click(cx, "panel-mode-hover");
    assert_eq!(read(cx).1, "hover");
    // GPUI 0.2.2 retains prior debug bounds across Frame::clear. Check
    // the active SCRUI controls themselves, not historical selectors.
    let check_surface = |cx: &mut VisualTestContext, hover, hits: &[&str]| {
        cx.update(|_, cx| {
            view.read(cx)
                .shell
                .flow
                .behavior
                .as_ref()
                .unwrap()
                .assets
                .panel
                .as_ref()
                .unwrap()
                .assert_surface(hover, hits)
        })
    };
    check_surface(cx, true, &["feedback"]);
    click(cx, "panel-mode-click");
    assert_eq!(read(cx).1, "click");
    cx.update(|_, cx| view.update(cx, |s, cx| s.change_language(cx)));
    cx.run_until_parked();
    check_surface(cx, false, &["maintenance", "profit"]);
}

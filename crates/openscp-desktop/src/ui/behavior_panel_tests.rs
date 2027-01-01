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
#[ignore = "requires OPENSCP_GAME_DATA and WebView2"]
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
    let (_, services, project) = super::super::super::tests::isolated();
    services
        .block_on(service::settings::settings_set_game_directory(
            &services.state,
            service::settings::GameDirectoryRequest {
                path: std::env::var("OPENSCP_GAME_DATA").unwrap(),
            },
        ))
        .unwrap();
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
    let start = std::time::Instant::now();
    click(cx, "panel-custom");
    eprintln!("panel custom click {:?}", start.elapsed());
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            assert!(s.failed.is_none(), "{:?}", s.failed);
            update(s, cx, |c| {
                assert!(
                    c.schema.is_object(),
                    "custom mode did not open: {:?}",
                    c.load_error
                );
                assert!(c.library.is_some());
                c.mutate(|v| {
                    v["click"] = json!(["maintenance", "profit"]);
                    v["hover"] = json!(["feedback"]);
                });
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
    let before = read(cx).2;
    click(cx, "panel-zoom-0");
    assert!(read(cx).2 < before);
    click(cx, "panel-zoom-2");
    assert_eq!(before, read(cx).2);
    // Fit recenters the new layout. Use the post-zoom hit target.
    let hit = cx.debug_bounds("panel-hit-maintenance").unwrap();
    let start = hit.center();
    let end = cx.debug_bounds("panel-hit-profit").unwrap().center() + point(px(0.), px(28.));
    let button = MouseButton::Left;
    cx.simulate_mouse_down(start, button, Default::default());
    cx.simulate_mouse_move(start + point(px(8.), px(2.)), button, Default::default());
    assert!(cx.update(|_, cx| cx.has_active_drag()));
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

#[test]
fn studio_panel_maps_only_installed_text_and_keeps_custom_control_language() {
    use super::native;
    use serde_json::json;
    for (detected, expected, single) in [
        (json!({"zh-CN":"zh-tw"}), ["zh-tw", "zh-tw"], Some("zh-CN")),
        (json!({"en-US":"en-us"}), ["en-us", "en-us"], Some("en-US")),
        (json!({"zh-CN":"en-us"}), ["en-us", "en-us"], Some("zh-CN")),
        (json!({"en-US":"zh-cn"}), ["zh-cn", "zh-cn"], Some("en-US")),
        (
            json!({"en-US":"zh-tw","zh-CN":"en-us"}),
            ["zh-tw", "en-us"],
            None,
        ),
        (
            json!({"en-US":"en-us","zh-CN":"zh-cn"}),
            ["en-us", "zh-cn"],
            None,
        ),
    ] {
        let mut lib = json!({"nativeLocales":detected});
        native::localize_resources(&mut lib);
        assert_eq!(lib["tableLocales"]["en-us"], expected[0]);
        assert_eq!(lib["tableLocales"]["zh-cn"], expected[1]);
        assert_eq!(lib["singleLocale"].as_str(), single);
        assert_eq!(lib["nativeLocales"], detected);
    }
    let mut empty = json!({"nativeLocales": {}});
    native::localize_resources(&mut empty);
    assert!(empty.get("tableLocales").is_none());
}

#[cfg(windows)]
#[test]
#[ignore = "requires OPENSCP_GAME_DATA and WebView2"]
fn studio_panel_installed_languages_and_save_roundtrip() {
    use super::{
        Config, load_library,
        native::{Request, Session},
    };
    let (root, a, project) = super::super::super::tests::isolated();
    a.block_on(service::settings::settings_set_game_directory(
        &a.state,
        service::settings::GameDirectoryRequest {
            path: std::env::var("OPENSCP_GAME_DATA").unwrap(),
        },
    ))
    .unwrap();
    let mut c = Config::read(&a, &project).unwrap();
    let lib = load_library(&a, project.clone()).unwrap();
    let mut schema = lib["schema"].clone();
    c.mutate(|v| *v = schema.clone());
    c.library = Some(lib.clone());
    let saved = Config::commit(&a, &project, c.request().unwrap()).unwrap();
    c.accept(saved);
    assert!(!c.dirty());
    let reopened = Config::read(&a, &project).unwrap();
    assert_eq!(reopened.schema, schema);
    // manifest::save commits an immutable path derived from the actual schema bytes.
    let mut expected = lib["dependency"].clone();
    expected["schema"] = serde_json::json!(format!(
        "schemas/panel/{}.json",
        reopened.saved["schemaRevision"].as_str().unwrap()
    ));
    assert_eq!(reopened.saved["dependency"], expected);
    eprintln!(
        "installed languages {:?}, single {}",
        lib["tableLocales"], lib["singleLocale"]
    );
    let session = Session::start(lib.clone(), root.join("panel-preview-webview"));
    schema["click"] = serde_json::json!(["maintenance", "profit-index"]);
    for (locale, caption, other) in [
        ("zh-CN", "利润指标", "Profit index"),
        ("en-US", "Profit index", "利润指标"),
        ("zh-CN", "利润指标", "Profit index"),
    ] {
        let frame = session
            .render(Request {
                schema: schema.clone(),
                title: "Studio".into(),
                hover: false,
                stage: 0,
                closed: false,
                annexes: false,
                controlnet: true,
                locale,
            })
            .unwrap();
        let text = frame.report["text"].as_str().unwrap();
        eprintln!("{locale} {text:?}");
        assert!(
            text.contains(caption) && !text.contains(other),
            "{locale}: {text}"
        );
        let native = text.lines().next().unwrap();
        let chinese = lib["singleLocale"].as_str().unwrap_or(locale) == "zh-CN";
        assert_eq!(native.contains("Expenses"), !chinese, "{locale}: {native}");
    }
}

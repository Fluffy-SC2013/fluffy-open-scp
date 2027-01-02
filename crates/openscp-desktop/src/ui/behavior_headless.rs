//! GPUI TestPlatform, no windows on the user's desktop.
use super::{
    Arc, Locale, Page, Palette, Studio, Value, apply_controls, json, mod_project_list, service,
};
use gpui::{AppContext, px};
use gpui::{TestAppContext, VisualTestContext};

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx.debug_bounds(id).expect(id);
    assert!(
        bounds.size.width > px(0.) && bounds.size.height > px(0.),
        "{id}"
    );
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}

#[test]
fn studio_create_asset_edit_menu_save_reopen_and_change_language() {
    let (folder, services, project) = super::super::tests::isolated();
    std::fs::create_dir_all(folder.join("documents/reference")).unwrap();
    std::fs::write(folder.join("documents/reference/readme.txt"), "sample").unwrap();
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
    assert!(cx.debug_bounds("lod-tab-main").is_some());
    assert!(cx.debug_bounds("lod-tab-annex").is_some());
    assert!(cx.debug_bounds("asset-logic").is_none());
    let first = cx.debug_bounds("asset-behavior").unwrap();
    assert!(first.size.height >= px(248.));
    click(cx, "lod-tab-annex");
    assert!(cx.debug_bounds("asset-behavior").is_some());
    click(cx, "asset-behavior");
    let file = folder.join("asset.lot.json");
    assert!(!file.exists());
    assert!(
        cx.debug_bounds("asset-folder-documents/reference")
            .is_some()
    );
    for expected in [false, true] {
        click(cx, "asset-folder-documents");
        cx.update(|_, cx| {
            assert_eq!(
                view.read(cx)
                    .shell
                    .flow
                    .behavior
                    .as_ref()
                    .unwrap()
                    .assets
                    .tree
                    .expanded
                    .contains("documents"),
                expected
            )
        });
    }
    click(cx, "asset-folder-documents/reference");
    assert!(
        cx.debug_bounds("asset-file-documents/reference/readme.txt")
            .is_some()
    );
    click(cx, "asset-package");
    assert!(cx.debug_bounds("asset-summary-menu-label").is_some());
    for expected in [true, false] {
        click(cx, "asset-summary-toggle-0");
        cx.update(|_, cx| {
            assert_eq!(
                view.read(cx)
                    .shell
                    .flow
                    .behavior
                    .as_ref()
                    .unwrap()
                    .assets
                    .summary_toggles[0],
                expected
            )
        });
    }
    let edit_manifest = |cx: &mut VisualTestContext, index: usize, text: &str| {
        cx.update(|w, cx| {
            let input = super::manifest::test_field(
                view.read(cx).shell.flow.behavior.as_ref().unwrap(),
                index,
            );
            input.update(cx, |v, cx| v.set_value(text.to_owned(), w, cx))
        });
        cx.run_until_parked();
    };
    click(cx, "asset-basic");
    edit_manifest(cx, 3, "OpenSCP Studio");
    click(cx, "asset-save-config");
    let manifest = || {
        serde_json::from_slice::<Value>(&std::fs::read(folder.join("package.json")).unwrap())
            .unwrap()
    };
    assert_eq!(manifest()["author"], "OpenSCP Studio");
    assert!(!file.exists());
    click(cx, "asset-advanced");
    let mut next = manifest();
    edit_manifest(cx, 4, "{");
    click(cx, "asset-save-config");
    assert_eq!(manifest(), next);
    cx.update(|_, cx| assert!(view.read(cx).failed.is_some()));
    click(cx, "asset-json-reset");
    next["description"] = json!("GPUI asset regression");
    edit_manifest(cx, 4, &next.to_string());
    click(cx, "asset-save-config");
    assert_eq!(manifest(), next);
    click(cx, "asset-menu");
    click(cx, "label");
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            let b = s.shell.flow.behavior.as_mut().unwrap();
            b.assets
                .editing
                .as_ref()
                .unwrap()
                .input
                .update(cx, |input, cx| input.set_value("New park", w, cx));
        })
    });
    click(cx, "asset-field-apply");
    click(cx, "menu-add");
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.edit_behavior(cx, |b, _| {
                b.mutate(|d| {
                    d.data["menu"]["enabled"] = json!(true);
                    d.data["menu"]["entries"][0]["categoryInstance"] = json!("899BEA70");
                })
            });
            s.change_language(cx);
        })
    });
    cx.run_until_parked();
    click(cx, "asset-parts");
    click(cx, "asset-paths");
    click(cx, "asset-new-path-type-1");
    click(cx, "asset-add-path");
    let canvas = cx.debug_bounds("asset-path-board").unwrap();
    for dx in [-70., 0., 70.] {
        cx.simulate_click(
            canvas.center() + gpui::point(px(dx), px(1.)),
            Default::default(),
        );
        cx.run_until_parked();
    }
    click(cx, "asset-path-pop");
    cx.simulate_click(
        canvas.center() + gpui::point(px(70.), px(1.)),
        Default::default(),
    );
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
        let path = &b.draft.data["paths"][0];
        assert!(!b.assets.drawing_path);
        assert_eq!(path["type"], "vehicle");
        assert_eq!(path["pointIds"].as_array().unwrap().len(), 3);
    });
    assert!(cx.debug_bounds("asset-add-path").is_some());
    // Click a middle point, enter a precise height, then exercise the same
    // path history bindings as the viewport without touching other units.
    click(cx, "asset-path-select-1");
    cx.simulate_keystrokes("g");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
        assert_eq!(b.assets.tools.mode, 1);
        assert_eq!(
            b.assets.inspector.selected,
            Some(super::inspector::Unit::Path(1))
        );
    });
    click(cx, "asset-coordinate-z");
    cx.update(|w, cx| {
        let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
        let input = b.assets.editing.as_ref().unwrap().input.clone();
        input.update(cx, |v, cx| v.set_value("5.75", w, cx));
    });
    cx.run_until_parked();
    click(cx, "asset-field-apply");
    click(cx, "asset-path-select-1");
    for (keys, count) in [
        ("delete", 2),
        ("ctrl-z", 3),
        ("ctrl-shift-z", 2),
        ("ctrl-z", 3),
    ] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        cx.update(|_, cx| {
            let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
            let data = &b.draft.data;
            assert_eq!(
                super::array(&data["paths"][0]["pointIds"]).len(),
                count,
                "{keys}"
            );
            if count == 3 {
                assert_eq!(data["pathPointUnits"][1]["point"][2], 5.75);
                assert_eq!(data["pathPointUnits"][0]["tangent"][2], 5.75);
            }
        });
    }
    cx.simulate_keystrokes("ctrl-z");
    cx.run_until_parked();
    click(cx, "path-continue-0");
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .shell
                .flow
                .behavior
                .as_ref()
                .unwrap()
                .assets
                .drawing_path
        )
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(
            !view
                .read(cx)
                .shell
                .flow
                .behavior
                .as_ref()
                .unwrap()
                .assets
                .drawing_path
        )
    });
    assert!(cx.debug_bounds("asset-add-path").is_some());
    assert!(cx.debug_bounds("path-rename-0").is_some());
    click(cx, "asset-new-path-type-0");
    click(cx, "asset-add-path");
    let canvas = cx.debug_bounds("asset-path-board").unwrap();
    for y in [-30., 30.] {
        cx.simulate_click(
            canvas.center() + gpui::point(px(0.), px(y)),
            Default::default(),
        );
        cx.run_until_parked();
    }
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    // New drawing and existing groups live on one page. The third path
    // deliberately shares the second one's entry; grouping is per route.
    click(cx, "asset-add-path");
    for y in [-40., 40.] {
        cx.simulate_click(
            canvas.center() + gpui::point(px(90.), px(y)),
            Default::default(),
        );
        cx.run_until_parked();
    }
    click(cx, "asset-path-finish");
    let check_routes = |cx: &mut VisualTestContext, expected, drawing| {
        cx.update(|_, cx| {
            let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
            let data = &b.draft.data;
            assert_eq!(super::paths::highlight(b), expected);
            assert_eq!(super::paths::drawing(b), drawing);
            assert_eq!(super::array(&data["paths"]).len(), 3);
            assert_eq!(super::array(&data["pathPointUnits"]).len(), 7);
            let mut snapshot = json!({"pathPointUnits":data["pathPointUnits"]});
            super::inspector::projection(b, &mut snapshot);
            assert_eq!(snapshot["pathPointUnits"], data["pathPointUnits"]);
        });
        for name in ["path-group-0", "path-group-1", "path-group-2"] {
            assert!(cx.debug_bounds(name).is_some(), "{name}");
        }
    };
    click(cx, "parts-tab-0");
    click(cx, "asset-paths");
    check_routes(cx, None, false);
    // Pick a segment of the last path while all three are visible.
    cx.simulate_click(
        canvas.center() + gpui::point(px(90.), px(0.)),
        Default::default(),
    );
    cx.run_until_parked();
    check_routes(cx, Some(2), false);
    click(cx, "path-name-0");
    check_routes(cx, Some(0), false);
    click(cx, "path-name-0");
    check_routes(cx, None, false);
    click(cx, "asset-path-select-1");
    check_routes(cx, Some(0), false);
    click(cx, "parts-tab-0");
    click(cx, "asset-paths");
    check_routes(cx, None, false);
    click(cx, "path-continue-0");
    check_routes(cx, Some(0), true);
    click(cx, "asset-path-finish");
    check_routes(cx, Some(0), false);
    click(cx, "asset-parts");
    click(cx, "parts-tab-0");
    assert!(cx.debug_bounds("auto-place").is_some());
    click(cx, "parts-light-1");
    click(cx, "parts-mode-3");
    click(cx, "parts-lot");
    cx.update(|_, cx| {
        let s = view.read(cx);
        let data = &s.shell.flow.behavior.as_ref().unwrap().draft.data;
        assert_eq!(data["pendingScene"]["units"].as_array().unwrap().len(), 9);
    });
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.edit_behavior(cx, |b, _| {
                let unit = super::inspector::Unit::Pending(0);
                let before = b.draft.clone();
                let previous = b.assets.inspector.selected;
                b.assets.inspector.selected = Some(unit);
                for mode in 1..=3 {
                    let count = b.undo.len();
                    b.assets.tools.mode = mode;
                    super::gizmo::exercise_drag(b);
                    assert_ne!(b.draft.data, before.data);
                    assert_eq!(b.undo.len(), count + 1);
                    b.draft = b.undo.pop().unwrap();
                    assert_eq!(b.draft.data, before.data);
                }
                b.assets.tools.mode = 0;
                super::inspector::delete(b, unit);
                assert_eq!(
                    super::array(&b.draft.data["pendingScene"]["units"]).len(),
                    8
                );
                assert!(b.assets.inspector.selected.is_none());
                b.history(false);
                assert_eq!(b.draft.data, before.data);
                let i = super::array(&before.data["pathPointUnits"])
                    .iter()
                    .position(|r| r["tangent"][1].as_f64().is_some_and(|n| n.abs() > 0.001))
                    .unwrap();
                b.assets.inspector.selected = Some(super::inspector::Unit::Path(i));
                for mode in [2, 3] {
                    b.assets.tools.mode = mode;
                    super::gizmo::exercise_drag(b);
                    let row = &b.draft.data["pathPointUnits"][i];
                    assert_eq!(row["point"], before.data["pathPointUnits"][i]["point"]);
                    assert_ne!(row["tangent"], before.data["pathPointUnits"][i]["tangent"]);
                    assert!(row.get("transform").is_none());
                    b.history(false);
                    assert_eq!(b.draft.data, before.data);
                }
                b.assets.inspector.selected = previous;
                b.assets.tools = Default::default();
            });
        })
    });
    click(cx, "asset-schema");
    cx.update(|_, cx| {
        let s = view.read(cx);
        let b = s.shell.flow.behavior.as_ref().unwrap();
        assert!(
            b.assets.section == super::Section::Schema,
            "Schema tab did not select"
        );
        assert!(
            super::export::snapshot(b, s.language).is_ok(),
            "{:?}",
            super::export::snapshot(b, s.language).err()
        );
    });
    let lines = cx.debug_bounds("asset-schema-lines").unwrap();
    assert!(
        lines.size.height > px(60.) && lines.size.width > px(120.),
        "{lines:?}"
    );
    click(cx, "asset-schema-find");
    cx.simulate_input("units");
    cx.run_until_parked();
    cx.simulate_keystrokes("escape ctrl-c");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("units")
        );
    });
    click(cx, "asset-schema-copy");
    assert!(cx.debug_bounds("asset-export").is_some());
    cx.update(|_, cx| {
        let s = view.read(cx);
        let b = s.shell.flow.behavior.as_ref().unwrap();
        let doc = super::export::snapshot(b, s.language).unwrap();
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some(serde_json::to_string_pretty(&doc).unwrap().as_str())
        );
        let old = serde_json::from_slice::<serde_json::Value>(&b.base.revision).unwrap_or_default();
        assert_ne!(doc["units"], old["units"]);
        assert!(doc["units"].as_array().unwrap().len() >= 9);
        assert!(b.changed(cx));
    });
    click(cx, "asset-package");
    click(cx, "asset-panels");
    assert!(cx.debug_bounds("panel-custom").is_some());
    super::panels::exercise_canvas(&view, cx);
    click(cx, "asset-parts");
    super::trial::check_coordinates(&view, cx);
    click(cx, "asset-model");
    // The four diagram edges change the street binding without rotating
    // the authored paths, props or lights. Check the value after each click.
    let authored = cx.update(|_, cx| {
        let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
        assert!(b.assets.section == super::Section::Model);
        b.draft.data["pendingScene"].clone()
    });
    for (edge, degrees) in [
        ("asset-facing-1", 90),
        ("asset-facing-2", 180),
        ("asset-facing-3", 270),
        ("asset-facing-0", 0),
    ] {
        click(cx, edge);
        cx.update(|_, cx| {
            let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
            assert_eq!(b.draft.data["streetFacingDegrees"], degrees);
            assert_eq!(b.draft.data["pendingScene"], authored);
        });
    }
    click(cx, "asset-facing-2");
    for (action, facing) in [("behavior-undo", 0), ("behavior-redo", 2)] {
        click(cx, action);
        cx.update(|_, cx| {
            let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
            assert_eq!(b.lot_facing(), facing);
            assert_eq!(b.draft.data["pendingScene"], authored);
        });
    }
    click(cx, "asset-material");
    cx.update(|_, cx| {
        let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
        assert!(b.assets.section == super::Section::Material);
    });
    click(cx, "asset-package");
    click(cx, "asset-properties");
    cx.update(|_, cx| {
        let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
        assert!(b.assets.section == super::Section::Properties);
    });
    click(cx, "asset-logic");
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.add_behavior("building-info", cx);
            s.add_behavior("park", cx);
        })
    });
    cx.run_until_parked();
    click(cx, "asset-dependencies");
    click(cx, "behavior-save");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_none(), "{:?}", s.failed);
        assert!(!s.shell.flow.changed(cx));
        let b = s.shell.flow.behavior.as_ref().unwrap();
        let (persisted, _) =
            super::workflow::load_behavior(s.shell.services.as_ref().unwrap(), &b.project).unwrap();
        assert_eq!(b.base.revision, persisted.revision);
        assert_eq!(b.base.authored, persisted.authored);
        assert_eq!(persisted.authored["streetFacingDegrees"], 180);
        assert!(
            b.report.as_ref().unwrap().errors.is_empty(),
            "{:?}",
            b.report.as_ref().unwrap().errors
        );
    });
    click(cx, "behavior-back");
    assert!(cx.debug_bounds("lod-tab-main").is_some());
    cx.update(|_, cx| {
        let assets = &view.read(cx).shell.flow.behavior.as_ref().unwrap().assets;
        assert!(!assets.editing_primary && !assets.child);
    });
    click(cx, "asset-behavior");
    assert!(cx.debug_bounds("asset-scene").is_some());
    assert!(cx.debug_bounds("asset-ground").is_some());
    for (i, id) in [
        "asset-resize-tree",
        "asset-resize-library",
        "asset-resize-inspector",
    ]
    .into_iter()
    .enumerate()
    {
        let from = cx.debug_bounds(id).unwrap().center();
        let delta = if i == 2 {
            gpui::point(px(0.), px(23.))
        } else {
            gpui::point(px(19.), px(0.))
        };
        let left = gpui::MouseButton::Left;
        cx.simulate_mouse_down(from, left, Default::default());
        cx.simulate_mouse_move(from + delta, left, Default::default());
        cx.simulate_mouse_up(from + delta, left, Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
            assert_ne!(b.assets.split.sizes[i], [0.17, 0.26, 0.52][i], "{id}");
            assert!(!b.changed(cx));
        });
    }
    let center = cx.debug_bounds("asset-3d-preview").unwrap().center();
    let below = center + gpui::point(px(0.), px(18.));
    let left = gpui::MouseButton::Left;
    for (from, to, dy) in [(center, below, 18.), (below, center, 0.)] {
        cx.simulate_mouse_down(from, left, Default::default());
        cx.simulate_mouse_move(to, left, Default::default());
        cx.simulate_mouse_up(to, left, Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
            let camera = b.assets.camera;
            assert!((camera.pitch + dy * 0.6f32.to_radians()).abs() < 1e-6);
            assert_eq!(camera.yaw, 0.);
            assert_eq!(camera.pan, glam::Vec2::ZERO);
            assert!(!b.changed(cx));
        });
    }
    assert!(cx.debug_bounds("asset-time-slider").is_none());
    click(cx, "asset-refined");
    assert!(cx.debug_bounds("asset-time-slider").is_some());
    for label in [
        "asset-power",
        "asset-relief",
        "asset-neon",
        "asset-particles",
    ] {
        click(cx, label);
    }
    cx.update(|_, cx| {
        let s = view.read(cx);
        let r = s.shell.flow.behavior.as_ref().unwrap().assets.render;
        assert!(r.refined && !r.powered && r.relief && r.neon && r.particles);
        assert!(!s.shell.flow.changed(cx));
    });
    let track = cx.debug_bounds("asset-time-slider").unwrap();
    cx.simulate_click(
        track.center() + gpui::point(px(18.), px(0.)),
        Default::default(),
    );
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        let display = s.shell.flow.behavior.as_ref().unwrap().assets.render;
        assert!(
            display.hour > 12. && (display.hour * 2.).fract() == 0.,
            "time={}",
            display.hour
        );
        assert!(!s.shell.flow.changed(cx));
    });
    click(cx, "asset-default");
    click(cx, "asset-edit-lock");
    cx.update(|_, cx| {
        let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
        assert!(b.assets.locked && !b.changed(cx));
    });
    click(cx, "asset-edit-lock");
    click(cx, "asset-inspect-3");
    click(cx, "asset-telemetry-reload");
    cx.update(|_, cx| {
        let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
        assert!(!b.assets.locked && !b.changed(cx));
        assert!(matches!(b.assets.inspector.summary, Some(Ok(_))));
    });
    click(cx, "asset-inspect-0");
    cx.update(|_, cx| {
        assert!(
            !view
                .read(cx)
                .shell
                .flow
                .behavior
                .as_ref()
                .unwrap()
                .assets
                .render
                .refined
        );
    });
    // Frame::clear retains debug_bounds for previously painted controls.
    // The live render mode above determines whether the clock is mounted.
    // Shift+drag must go through the real canvas instead of orbiting the camera.
    // The empty test project has no model or GPU camera. Use a known
    // orthographic projection that puts the nine grid lights in the center.
    let canvas = cx.debug_bounds("asset-3d-preview").unwrap();
    let delta = gpui::point(px(70.), px(55.));
    let (from, to) = (canvas.center() - delta, canvas.center() + delta);
    cx.update(|_, cx| {
        view.read(cx)
            .shell
            .flow
            .behavior
            .as_ref()
            .unwrap()
            .assets
            .stage
            .test_projection(Some((
                glam::Mat4::from_translation(glam::Vec3::Z * 0.5),
                1024.,
            )));
    });
    let shift = gpui::Modifiers {
        shift: true,
        ..Default::default()
    };
    cx.simulate_mouse_down(from, left, shift);
    cx.simulate_mouse_move(to, left, shift);
    cx.simulate_mouse_up(to, left, shift);
    cx.run_until_parked();
    cx.update(|_, cx| {
        let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
        assert_eq!(b.assets.camera.yaw, 0.);
        assert_eq!(b.assets.inspector.selection().len(), 9);
        assert!(!b.changed(cx));
        b.assets.stage.test_projection(None);
    });
    // The outliner and the viewport share shortcuts and selection state.
    click(cx, "asset-unit-0");
    let next = cx.debug_bounds("asset-unit-1").unwrap().center();
    let count = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
            (
                b.assets.inspector.selection().len(),
                super::array(&b.draft.data["pendingScene"]["units"]).len(),
                b.assets.tools.mode,
            )
        })
    };
    for n in [2, 1] {
        cx.simulate_click(
            next,
            gpui::Modifiers {
                control: true,
                ..Default::default()
            },
        );
        cx.run_until_parked();
        assert_eq!(count(cx).0, n);
    }
    let end = cx.debug_bounds("asset-unit-2").unwrap().center();
    cx.simulate_click(
        end,
        gpui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    cx.run_until_parked();
    assert_eq!(count(cx).0, 3);
    for (keys, expected) in [
        ("ctrl-c ctrl-v", (3, 3, 1)),
        ("r", (3, 3, 2)),
        ("s", (3, 3, 3)),
        ("g", (3, 3, 1)),
        ("escape", (3, 3, 0)),
        ("delete", (0, 0, 0)),
        ("ctrl-z", (0, 3, 0)),
        ("ctrl-y", (0, 0, 0)),
        ("ctrl-z ctrl-z", (0, 0, 0)),
    ] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        assert_eq!(count(cx), expected, "{keys}");
    }
    click(cx, "asset-unit-0");
    click(cx, "asset-edit-lock");
    cx.simulate_keystrokes("ctrl-v delete r");
    cx.run_until_parked();
    assert_eq!(count(cx), (1, 0, 0));
    click(cx, "asset-edit-lock");
    click(cx, "asset-unit-eye-0");
    cx.update(|_, cx| {
        let b = view.read(cx).shell.flow.behavior.as_ref().unwrap();
        let mut snapshot = json!({});
        let rev = super::inspector::projection(b, &mut snapshot);
        let projected: Value = serde_json::from_slice(&rev).unwrap();
        assert_eq!(super::array(&projected["units"]).len(), 8);
        assert!(!b.changed(cx));
    });
    click(cx, "asset-unit-eye-0");
    click(cx, "asset-inspect-1");
    click(cx, "asset-coordinate-x");
    cx.simulate_keystrokes("r ctrl-v");
    cx.run_until_parked();
    assert_eq!(count(cx), (1, 0, 0));
    cx.update(|w, cx| {
        let input = view
            .read(cx)
            .shell
            .flow
            .behavior
            .as_ref()
            .unwrap()
            .assets
            .editing
            .as_ref()
            .unwrap()
            .input
            .clone();
        input.update(cx, |v, cx| v.set_value("3.25", w, cx));
    });
    cx.run_until_parked();
    click(cx, "asset-field-apply");
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx)
                .shell
                .flow
                .behavior
                .as_ref()
                .unwrap()
                .draft
                .data["lightUnits"][0]["transform"]["matrix"][9],
            3.25
        )
    });
    click(cx, "behavior-undo");
    click(cx, "asset-inspect-2");
    assert!(cx.debug_bounds("outerRadius").is_some());
    click(cx, "asset-inspect-3");
    click(cx, "asset-inspect-0");
    cx.update(|_, cx| {
        let s = view.read(cx);
        let data = &s.shell.flow.behavior.as_ref().unwrap().draft.data;
        assert_eq!(data["menu"]["label"], "New park");
        assert_eq!(
            data["logic"]["params"]["leaf-park-1"]["residentCapacity"],
            90
        );
    });
    click(cx, "asset-parts");
    click(cx, "parts-tab-0");
    assert!(cx.debug_bounds("auto-place").is_some());
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.edit_behavior(cx, |b, _| {
                b.mutate(|d| {
                    let lights = d.data["lightUnits"].as_array_mut().unwrap();
                    assert_eq!(lights.len(), 9);
                    lights[0]["diffuse"] = json!(1.125);
                    lights[0]["transform"]["matrix"][9] = json!(3.25);
                    lights[0]["color"] = json!([0.25, 0.5, 1.0]);
                    lights[0]["cullDistance"] = json!("Max");
                })
            })
        })
    });
    cx.run_until_parked();
    click(cx, "behavior-save");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_none(), "{:?}", s.failed);
        assert!(
            !s.shell.flow.changed(cx),
            "Editor still dirty after saving light units, {:?}",
            s.failed
        );
        assert_eq!(
            s.shell.flow.behavior.as_ref().unwrap().base.authored["lightUnits"][0]["diffuse"],
            1.125
        );
    });
    let scene: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let light = scene["units"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["kind"] == "light")
        .unwrap();
    assert_eq!(
        scene["units"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|u| u["kind"] == "light")
            .count(),
        9
    );
    assert_eq!(light["lightType"], "Spot");
    assert_eq!(light["volumetricStrength"], 1);
    assert_eq!(light["length"], 12);
    assert_eq!(light["diffuse"], 1.125);
    assert_eq!(light["transform"]["matrix"][9], 3.25);
    assert_eq!(light["color"], json!([0.25, 0.5, 1.0]));
    assert_eq!(light["cullDistance"], "Max");
    assert!(scene["editor"]["workbench"].get("lightUnits").is_none());
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(folder.join("package.json")).unwrap()).unwrap();
    assert_eq!(
        manifest["dependencies"]["menu"]["categories"],
        json!(["0x899BEA70"])
    );
    assert_eq!(
        scene["editor"]["workbench"]["paths"][0]["pointIds"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        super::array(&scene["editor"]["workbench"]["paths"]).len(),
        3
    );
    let mut entries = manifest["dependencies"]["resources"]["pathEntries"]
        .as_array()
        .unwrap()
        .clone();
    entries.sort_by_key(|v| v.to_string());
    assert_eq!(entries, vec![json!("0x03106C2E"), json!("0x418A18B1")]);
    let compiled = service::asset_build_m1::workbench_logic::compile(&scene, &|_| false).unwrap();
    assert_eq!(compiled.menu.unwrap()["title"], "New park");
    assert!(compiled.behaviors.iter().any(|b| b["type"] == "park"));
    // A concurrent edit after the form opened must survive a stale save.
    click(cx, "asset-package");
    click(cx, "asset-basic");
    edit_manifest(cx, 3, "Pending change");
    let mut external = manifest.clone();
    external["description"] = json!("Other editor");
    let bytes = serde_json::to_vec_pretty(&external).unwrap();
    let path = folder.join("package.json");
    std::fs::write(&path, &bytes).unwrap();
    click(cx, "asset-save-config");
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_some());
        assert!(s.shell.flow.changed(cx));
        let b = s.shell.flow.behavior.as_ref().unwrap();
        assert_eq!(b.assets.manifest.current(cx)["author"], "Pending change");
    });
}

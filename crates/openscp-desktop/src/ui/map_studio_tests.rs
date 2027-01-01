use super::{
    BuildJobStatus, Locale, ModProjectCreateRequest, ModProjectView, Page, Palette, PathBuf,
    Services, Studio, Tab, active, apply_controls, command, config, json, layers,
    mod_project_create, persist,
};
use gpui::{AppContext, px};
use gpui::{TestAppContext, VisualTestContext, size};

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx.debug_bounds(id).expect(id);
    assert!(
        bounds.size.width > px(0.) && bounds.size.height > px(0.),
        "{id}: {bounds:?}"
    );
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}

fn setup(kind: &str) -> (Services, ModProjectView) {
    use openscp_app::Paths;
    use std::fs;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/gpui-studio-maps-20261230")
        .join(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(root.join("workspace")).unwrap();
    let root = root.canonicalize().unwrap();
    let store = sc_store::Store::open(root.join("openscp.db")).unwrap();
    store
        .set_workspace_config(&root.join("workspace").to_string_lossy())
        .unwrap();
    drop(store);
    let app = Services::open(Paths {
        local: root.clone(),
        roaming: root.clone(),
        resources: root,
    })
    .unwrap();
    let project = app
        .block_on(mod_project_create(
            &app.state,
            ModProjectCreateRequest {
                name: "Map Studio".into(),
                author: Some("Terrain test".into()),
                description: Some("Map author".into()),
                mod_type: Some(kind.into()),
                group_id: None,
            },
        ))
        .unwrap();
    (app, project)
}

#[test]
fn studio_map_edit_draws_three_panes_before_metadata_and_cancels_stale_reads() {
    use crate::ui::shell::workbench::repo::Tab as ProjectTab;
    let (app, project) = setup("map");
    let manifest = PathBuf::from(project.folder_path.as_ref().unwrap()).join("package.json");
    let mut platform = TestAppContext::single();
    platform.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let mut view = None;
    let (_, cx) = platform.add_window_view(|w, cx| {
        let state = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.compact = true;
            s.shell.services = Some(std::sync::Arc::new(app));
            s.choose_project(project, cx);
            s
        });
        view = Some(state.clone());
        gpui_component::Root::new(state, w, cx)
    });
    let view = view.unwrap();
    cx.simulate_resize(size(px(1440.), px(960.)));
    cx.run_until_parked();
    let ticket = cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            assert_eq!(s.shell.project.kind_name, "map");
            assert!(
                s.shell
                    .project
                    .entries
                    .iter()
                    .any(|e| e.relative_path == "package.json")
            );
            s.show_tab(ProjectTab::Develop, w, cx);
            assert_eq!(s.shell.page, Page::Develop);
            assert!(s.shell.working && s.shell.reading && s.shell.flow.cities.is_none());
            let ticket = s.shell.read_generation;
            s.show_tab(ProjectTab::Develop, w, cx);
            assert_eq!(s.shell.read_generation, ticket);
            ticket
        })
    });
    // Draw this exact frame, before advancing the service executor. A normal
    // simulate_click drains it, hiding regressions in the pending workspace.
    cx.update(|w, cx| w.draw(cx).clear());
    let files = cx
        .debug_bounds("map-project-tree")
        .expect("tree before metadata");
    let center = cx
        .debug_bounds("studio-map-local-loading")
        .expect("local map loader");
    let sidebar = cx
        .debug_bounds("map-scene-inspector")
        .expect("sidebar before metadata");
    assert!(files.size.width > px(100.) && sidebar.size.width > px(170.));
    assert!(center.size.height > px(160.) && center.size.width > px(200.));
    assert!(files.right() <= center.left() && center.right() <= sidebar.left());
    for id in [
        "studio-map-file-package",
        "studio-map-settings",
        "studio-map-save",
        "map-tab-0",
        "map-tab-1",
        "map-tab-2",
        "map-tab-3",
        "map-tab-4",
    ] {
        assert!(cx.debug_bounds(id).is_some(), "{id}");
    }
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            assert!(s.shell.reading && s.shell.flow.cities.is_none());
            s.navigate(Page::Files, cx);
            assert!(!s.shell.working && !s.shell.reading && s.shell.read_generation != ticket);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert_eq!(s.shell.page, Page::Files);
        assert!(s.failed.is_none() && s.shell.flow.cities.is_none());
    });
    // A malformed project must keep the frame, surface its error, and
    // recover through the local retry button after the source is restored.
    let original = std::fs::read(&manifest).unwrap();
    std::fs::write(&manifest, "{").unwrap();
    click(cx, "repo-develop");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert_eq!(s.shell.page, Page::Develop);
        assert!(s.failed.is_some() && s.shell.flow.cities.is_none());
    });
    std::fs::write(&manifest, original).unwrap();
    click(cx, "studio-map-retry");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_none(), "{:?}", s.failed);
        assert_eq!(s.shell.page, Page::Develop);
        assert!(
            s.shell.flow.cities.as_ref().is_some_and(|a| a.welcome),
            "{:?}",
            s.failed
        );
        assert!(!s.busy && !s.shell.working && !s.shell.reading);
    });

    // File selection has its own request token. Changing the selection must
    // not supersede the map read or let an old preview replace package.json.
    std::fs::write(manifest.with_file_name("notes.txt"), "saved notes").unwrap();
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.open_map_config(cx);
            let ticket = s.shell.read_generation;
            s.open_terrain_source("notes.txt", cx);
            assert!(s.shell.project.map_scene.preview.is_some());
            s.open_terrain_source("package.json", cx);
            assert!(s.shell.reading && s.shell.project.map_scene.pending_package);
            assert_eq!(s.shell.read_generation, ticket);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.shell.project.map_scene.preview.is_none());
        assert!(!s.shell.project.map_scene.pending_package);
        assert!(
            s.shell
                .flow
                .cities
                .as_ref()
                .is_some_and(|a| a.configuring && !a.welcome)
        );
        assert!(s.failed.is_none(), "{:?}", s.failed);
    });
}

#[test]
fn studio_package_generators_add_reset_and_render_both_previews() {
    let (app, project) = setup("map");
    let app = std::sync::Arc::new(app);
    let name = project.rel_path.clone();
    let load = || command(&app, &name, "map-editor-open", json!({}), Locale(false)).unwrap();
    let initial = load();
    assert_eq!(initial["draft"]["generation"]["mode"], "empty");
    let mut platform = TestAppContext::single();
    platform.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let timer = platform.executor();
    let mut view = None;
    let (_, cx) = platform.add_window_view(|w, cx| {
        let state = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.compact = true;
            s.shell.page = Page::Develop;
            s.shell.services = Some(app.clone());
            s.shell.project.kind_name = "map".into();
            s.shell.project.selected = Some(project);
            s.install_cities(name.clone(), initial.clone(), Tab::Generation, cx);
            s
        });
        view = Some(state.clone());
        gpui_component::Root::new(state, w, cx)
    });
    let view = view.unwrap();
    cx.simulate_resize(size(px(1440.), px(960.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("studio-map-file-package").is_some());
    assert!(cx.debug_bounds("studio-map-config").is_some());
    click(cx, "studio-landscape");
    let seed = cx.update(|_, cx| {
        let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
        assert_eq!(a.draft["generation"]["landform"]["style"], "random");
        assert_eq!(a.draft["generation"]["processing"]["leveling"], 0);
        a.draft["generation"]["seed"].as_u64().unwrap() as u32
    });
    click(cx, "studio-next-landform");
    cx.update(|_, cx| {
        let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
        assert_eq!(a.draft["generation"]["seed"], seed.wrapping_add(1));
    });
    click(cx, "studio-map-layers");
    click(cx, "studio-map-layer-preset");
    click(cx, "studio-map-file-package");
    click(cx, "studio-package-layers");
    click(cx, "package-resource-layer-1");
    cx.update(|_, cx| {
        let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
        assert_eq!(a.tab, Tab::Resources(1));
        assert_eq!(layers::list(&a.draft)[1]["id"], "wm-soil");
    });
    click(cx, "package-add-layer");
    cx.update(|_, cx| {
        let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
        assert_eq!(a.tab, Tab::Resources(6));
        assert_eq!(layers::list(&a.draft)[6]["kind"], "forest");
    });
    click(cx, "package-preset");
    timer.advance_clock(std::time::Duration::from_millis(181));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
        assert_eq!(a.tab, Tab::Resources(0));
        assert_eq!(layers::list(&a.draft).len(), 6);
        assert!(a.stats.is_some(), "generation preview is missing");
    });
    assert!(cx.debug_bounds("package-layer-images").is_some());
    click(cx, "studio-package-entries");
    for id in [
        "map-package-field/regionName",
        "map-package-field/labels/zh-TW/cityName",
    ] {
        assert!(cx.debug_bounds(id).is_some(), "{id}");
    }
}

#[test]
fn studio_map_package_responsive_fields() {
    let mut platform = TestAppContext::single();
    platform.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let mut view = None;
    let (_, cx) = platform.add_window_view(|w, cx| {
        let state = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.compact = true;
            s.shell.page = Page::Develop;
            s.shell.project.kind_name = "map".into();
            s.shell.project.selected = Some(ModProjectView {
                id: 1, name:"Map".into(), rel_path: "map".into(), group_id:None,
                description:None, status:"draft".into(), created_at:0, updated_at:0,
                folder_path:None, folder_exists:false,
            });
            let initial = json!({
                "manifest":{"name":"Map", "version":"1.0", "author":"Studio"},
                "draft":{"sideMeters":8192, "seaLevel":-870, "biome":"snow",
                    "cities":[{"uid":"1026","x":0,"y":0,"size":8192,"nameZh":"雪原","nameEn":"Tundra"}],
                    "generation":{"mode":"empty"}, "resourceLayers":layers::preset(42)},
                "recipe":{"language":"zh-CN","labels":{"zh-CN":["地图","地区说明","雪原","城市说明"]}}
            });
            s.install_cities("map".into(), initial, Tab::Entries("zh-CN"), cx);
            let a = active(&mut s);
            a.configuring = true;
            a.discovery = Some(json!({"ready":true,"directory":"SimCityData"}));
            s
        });
        view = Some(state.clone());
        gpui_component::Root::new(state, w, cx)
    });
    let view = view.unwrap();
    // Exercise the real form inside the two sidebars, including a resize in place.
    for (width, expected) in [(1920., 3), (1000., 2), (760., 1)] {
        cx.simulate_resize(size(px(width), px(960.)));
        cx.run_until_parked();
        let form = cx.debug_bounds("package-form").unwrap();
        let language = cx.debug_bounds("map-select-map-main-language").unwrap();
        let text = cx
            .debug_bounds("map-select-text-map-main-language")
            .unwrap();
        let name = cx.debug_bounds("map-package-field/regionName").unwrap();
        let detail = cx
            .debug_bounds("map-package-field/regionDescription")
            .unwrap();
        let cols = cx.update(|_, cx| {
            view.read(cx)
                .shell
                .flow
                .cities
                .as_ref()
                .unwrap()
                .package_columns
        });
        assert_eq!(cols, expected, "{width}: {form:?}");
        assert_eq!(language.origin.x, name.origin.x);
        assert_eq!(language.size, name.size);
        assert!(language.size.width > px(100.) && language.size.height == px(28.));
        assert!(text.origin.x <= language.origin.x + px(14.));
        assert!(
            text.right() > language.right() - px(46.) && text.right() < language.right() - px(12.)
        );
        assert!(detail.right() <= form.right() + px(1.));
        if cols == 1 {
            assert!(detail.origin.y >= name.bottom());
        } else {
            assert!(detail.origin.x >= name.right() + px(10.));
            assert_eq!(detail.origin.y, name.origin.y);
        }
        if width == 1920. {
            assert!(language.size.width <= px(289.) && detail.size.width > name.size.width);
        }
    }
    cx.simulate_resize(size(px(1920.), px(960.)));
    cx.run_until_parked();
    click(cx, "studio-package-cities");
    let city = cx.debug_bounds("map-select-package-city").unwrap();
    let name = cx.debug_bounds("map-package-field/nameZh").unwrap();
    assert_eq!(city.size, name.size);
    assert_eq!(city.origin.y, name.origin.y);
    for (tab, selector) in [
        ("studio-package-size", "map-package-field/seaLevel"),
        ("studio-package-basic", "map-package-field/version"),
        ("studio-package-layers", "map-select-blend"),
        ("studio-package-generation", "map-select-config-biome"),
    ] {
        click(cx, tab);
        assert_eq!(
            cx.debug_bounds(selector).expect(selector).size,
            city.size,
            "{tab}"
        );
    }
    cx.update(|_, cx| view.update(cx, |s, cx| s.change_language(cx)));
    cx.run_until_parked();
    assert_eq!(
        cx.debug_bounds("map-select-config-biome").unwrap().size,
        city.size
    );
    click(cx, "studio-package-images");
    cx.update(|_, cx| assert!(view.read(cx).shell.flow.show_images));
    for (id, tab) in [
        ("studio-package-dependencies", Tab::Sources),
        ("studio-package-overview", Tab::Overview),
        ("studio-package-advanced", Tab::Advanced),
    ] {
        click(cx, id);
        cx.update(|_, cx| assert_eq!(view.read(cx).shell.flow.cities.as_ref().unwrap().tab, tab));
    }
    assert!(cx.debug_bounds("map-advanced-json-lines").unwrap().size.height > px(100.));
    click(cx, "map-advanced-json-copy");
    cx.update(|_, cx| {
        let text = cx.read_from_clipboard().unwrap().text().unwrap();
        let manifest = serde_json::from_str::<serde_json::Value>(&text).unwrap();
        assert_eq!(manifest["map_editor"]["cities"][0]["nameZh"], "雪原");
        assert!(manifest["map_recipe"].is_object());
    });
}

#[test]
fn studio_blank_map_generation_layers_brush_save_and_reopen() {
    let (app, project) = setup("map");
    let app = std::sync::Arc::new(app);
    let name = project.rel_path.clone();
    let load = || command(&app, &name, "map-editor-open", json!({}), Locale(false)).unwrap();
    let initial = load();
    assert_eq!(initial["draft"]["generation"]["mode"], "empty");
    let mut platform = TestAppContext::single();
    platform.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let timer = platform.executor();
    let mut view = None;
    let (_, cx) = platform.add_window_view(|w, cx| {
        let state = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.compact = true;
            s.shell.page = Page::Develop;
            s.shell.services = Some(app.clone());
            s.shell.project.kind_name = "map".into();
            s.shell.project.selected = Some(project);
            s.install_cities(name.clone(), initial.clone(), Tab::Generation, cx);
            s
        });
        view = Some(state.clone());
        gpui_component::Root::new(state, w, cx)
    });
    let view = view.unwrap();
    cx.simulate_resize(size(px(1440.), px(960.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("studio-map-file-package").is_some());
    assert!(cx.debug_bounds("studio-map-config").is_some());
    click(cx, "studio-map-file-package");
    for (id, expected) in [
        ("studio-package-size", Tab::Region),
        ("studio-package-cities", Tab::City(0)),
        ("studio-package-layers", Tab::Resources(0)),
        ("studio-package-basic", Tab::Package),
        ("studio-package-overview", Tab::Overview),
        ("studio-package-advanced", Tab::Advanced),
        ("studio-package-generation", Tab::Generation),
    ] {
        click(cx, id);
        cx.update(|_, cx| {
            let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
            assert!(a.configuring);
            assert_eq!(a.tab, expected, "{id}");
        });
    }
    for expected in [true, false] {
        click(cx, "studio-terrain-advanced");
        cx.update(|_, cx| {
            let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
            assert_eq!(a.advanced_terrain, Some(expected));
            assert_eq!(a.tab, Tab::Generation);
        });
    }
    click(cx, "studio-map-return");
    click(cx, "studio-landscape");
    click(cx, "studio-map-layers");
    click(cx, "studio-map-layer-preset");
    click(cx, "studio-map-paint");
    click(cx, "map-plan");
    timer.advance_clock(std::time::Duration::from_millis(179));
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .shell
                .flow
                .cities
                .as_ref()
                .unwrap()
                .stats
                .is_none()
        )
    });
    timer.advance_clock(std::time::Duration::from_millis(2));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
        assert!(a.stats.is_some(), "auto preview did not update");
    });
    // No virtual-clock advance between drag, erase and undo. Only intersected
    // raster tiles are replaced and a gesture with many stamps undoes once.
    click(cx, "studio-map-brush-coal");
    let base = cx.update(|_, cx| {
        view.read(cx)
            .shell
            .flow
            .cities
            .as_ref()
            .unwrap()
            .raster
            .as_ref()
            .unwrap()
            .images
            .iter()
            .map(|v| v.id)
            .collect::<Vec<_>>()
    });
    let center = cx.debug_bounds("map-plan").unwrap().center();
    let end = center + gpui::point(px(82.), px(-25.));
    cx.simulate_mouse_down(center, gpui::MouseButton::Left, Default::default());
    cx.simulate_mouse_move(end, gpui::MouseButton::Left, Default::default());
    cx.simulate_mouse_up(end, gpui::MouseButton::Left, Default::default());
    cx.run_until_parked();
    let count = cx.update(|_, cx| {
        let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
        let raster = a.raster.as_ref().unwrap();
        assert_eq!(raster.sample(256, 256)[2], 41942);
        let changed = base
            .iter()
            .zip(&raster.images)
            .filter(|(id, img)| **id != img.id)
            .count();
        eprintln!("brush updated {changed} / 64 tiles");
        assert!((1..24).contains(&changed));
        let n = a.draft["strokes"].as_array().unwrap().len();
        assert!(n > 4);
        n
    });
    click(cx, "studio-map-erase");
    click(cx, "map-plan");
    cx.update(|_, cx| {
        let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
        assert_eq!(a.raster.as_ref().unwrap().sample(256, 256), [0; 9]);
    });
    click(cx, "studio-map-undo-brush");
    cx.update(|_, cx| {
        let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
        assert_eq!(a.draft["strokes"].as_array().unwrap().len(), count);
        assert_eq!(a.raster.as_ref().unwrap().sample(256, 256)[2], 41942);
    });
    click(cx, "studio-map-undo-brush");
    cx.update(|_, cx| {
        let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
        assert_eq!(a.draft["strokes"].as_array().unwrap().len(), 1);
    });
    click(cx, "studio-map-components");
    for id in [
        "studio-map-air",
        "studio-map-autoShore",
        "studio-map-visible-0",
        "studio-map-visible-1",
        "studio-map-visible-2",
        "studio-map-visible-3",
    ] {
        let rect = cx.debug_bounds(id).unwrap();
        cx.simulate_click(
            gpui::point(rect.left() + px(12.), rect.center().y),
            Default::default(),
        );
        cx.run_until_parked();
    }
    cx.update(|_, cx| {
        let s = view.read(cx);
        let a = s.shell.flow.cities.as_ref().unwrap();
        assert!(a.tab == Tab::Components);
        assert_eq!(s.map_visibility, [false; 4]);
        assert_eq!(
            a.draft["air"],
            !initial["draft"]["air"].as_bool().unwrap_or(true)
        );
        assert_eq!(
            a.draft["autoShore"],
            !initial["draft"]["autoShore"].as_bool().unwrap_or(false)
        );
    });
    click(cx, "studio-map-size");
    cx.update(|_, cx| {
        let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
        assert!(
            a.tab == Tab::Region
                && a.form.value.get("air").is_none()
                && a.form.value.get("autoShore").is_none()
        );
    });
    assert!(load()["draft"]["strokes"].as_array().unwrap().is_empty());
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let a = active(s);
            assert_eq!(a.draft["generation"]["realistic"], true);
            assert_eq!(a.draft["generation"]["amplitude"], 140.);
            assert_eq!(layers::list(&a.draft).len(), 6);
            assert_eq!(a.draft["strokes"][0]["kind"], "forest");
            assert!(a.modified);
            s.change_language(cx);
        })
    });
    cx.run_until_parked();
    click(cx, "studio-map-overview");
    let payload = cx.update(|_, cx| {
        let a = view.read(cx).shell.flow.cities.as_ref().unwrap();
        assert!(a.tab == Tab::Overview);
        json!({"revision":a.state["revision"],"draft":a.draft,"recipe":a.recipe})
    });
    let saved = persist(&app, &name, &initial, payload, Locale(true)).unwrap();
    assert_eq!(load()["draft"], saved["draft"]);
    assert_eq!(saved["draft"]["strokes"][0]["kind"], "forest");
    assert_eq!(
        saved["draft"]["resourceLayers"][5]["terrainMask"],
        "sedimentary_basin"
    );
    assert_eq!(saved["draft"]["generation"]["amplitude"], 140.);
}

#[test]
fn studio_height_import_preserves_waterline_and_calibration() {
    let mut draft = json!({"seaLevel":-870.,"routes":[{"kind":"shipping","vertices":[[10.,2.,-863.]]}],"generation":{"mode":"noise","realistic":true,"offset":3.}});
    config::imported(
        &mut draft,
        "map.png",
        &json!({"asset":"a.png","peakMeters":175.}),
    );
    assert_eq!(draft["generation"]["offset"], 25.);
    assert_eq!(draft["generation"]["reliefScale"], 1.);
    assert_eq!(draft["seaLevel"], -848.);
    assert_eq!(draft["routes"][0]["vertices"][0][2], -841.);
    config::imported(
        &mut draft,
        "Heightmaps_test_520m.png",
        &json!({"asset":"b.png","lakeCutoff":0.25}),
    );
    assert_eq!(draft["generation"]["grayView"]["lake"]["threshold"], 130.);
    assert_eq!(draft["generation"]["grayView"]["coast"]["datum"], -848.);
    assert!(draft["generation"]["realistic"].is_null());
    assert_eq!(draft["generation"]["asset"], "b.png");
}
#[test]
fn studio_map_gray_calibration_caps_and_independent_sea_level() {
    let mut draft =
        json!({"seaLevel":-812.0,"generation":{"mode":"noise","offset":31.,"maxElevation":125.}});
    config::imported(
        &mut draft,
        "Heightmaps_test_520m.png",
        &json!({"asset":"ridge.png","lakeCutoff":0.25}),
    );
    let mut form = config::fields(&draft);
    assert!(form["maxElevation"].is_null());
    assert_eq!(draft["generation"]["offset"], 0.);
    for n in [-1024., 0., 1024.] {
        assert_eq!(
            config::elevation_input(&draft, &form, "/maxElevation", n),
            Ok(None)
        );
    }
    for n in [-1024.001, 1024.001, f64::NAN] {
        assert!(config::elevation_input(&draft, &form, "/maxElevation", n).is_err());
    }
    assert!(config::elevation_input(&draft, &form, "/grayView/threshold", 520.).is_err());
    assert!(config::elevation_input(&draft, &form, "/grayView/threshold", -1.).is_err());
    assert!(config::elevation_input(&draft, &form, "/grayView/relief", 10001.).is_err());
    let level = config::elevation_input(&draft, &form, "/grayView/relief", 260.)
        .unwrap()
        .unwrap();
    assert_eq!(level, 65.);
    form["grayView"]["zoom"] = json!(2.0);
    form["grayView"]["x"] = json!(42.);
    form["grayView"]["y"] = json!(66.);
    form["grayView"]["relief"] = json!(260.);
    form["grayView"]["threshold"] = json!(level);
    config::update(&mut draft, &form);
    assert_eq!(config::fields(&draft)["grayView"], form["grayView"]);
    assert_eq!(draft["generation"]["grayView"]["lake"]["threshold"], 130.);
    assert_eq!(draft["seaLevel"], -812.);
    draft["generation"]["grayView"]["coast"]["relative"] = json!(false);
    assert!(config::elevation_input(&draft, &form, "/grayView/relief", 65.).is_err());
    assert_eq!(
        config::elevation_input(&draft, &form, "/grayView/relief", 170.),
        Ok(None)
    );
}
fn build_saved(app: &Services, root: &str) {
    let request = app
        .enqueue(root.to_owned(), Some("Studio map".into()))
        .unwrap();
    let id = request["jobId"]
        .as_str()
        .or_else(|| request["id"].as_str())
        .unwrap();
    // The build queue owns the production 45 minute timeout. Debug builds
    // hash every source package again before compiling an 8192 m region.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(46 * 60);
    eprintln!("Actions job {id} at {root}");
    loop {
        let job = app
            .queue()
            .list(root)
            .into_iter()
            .find(|v| v.id == id)
            .unwrap();
        match job.status {
            BuildJobStatus::Finished => {
                let result = job.result.unwrap();
                eprintln!(
                    "map package {:?}, sha256 {:?}",
                    result["path"], result["sha256"]
                );
                assert!(result["sha256"].as_str().is_some_and(|v| v.len() == 64));
                return;
            }
            BuildJobStatus::Failed => panic!("{:?}", job.error),
            _ => {
                assert!(std::time::Instant::now() < deadline, "build timeout");
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
}

#[test]
#[ignore = "requires OPENSCP_TERRAIN_PACKAGE"]
fn studio_resource_paint_overview_reopen_and_build() {
    use openscp_app::resources::{Document, commit, open};
    let (app, project) = setup("map_resources");
    let name = project.rel_path.clone();
    let root = project.folder_path.clone().unwrap();
    let path = std::env::var("OPENSCP_TERRAIN_PACKAGE").unwrap();
    let doc = Document::new(json!({"packagePath":path,"group":"A0B60DDE"}), None).unwrap();
    let coal = 0xd779c976;
    assert!(!doc.layer_coverage(0, coal).unwrap().1);
    let mut platform = TestAppContext::single();
    platform.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let mut view = None;
    let (_, cx) = platform.add_window_view(|w, cx| {
        let state = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.compact = true;
            s.shell.page = Page::Develop;
            s.shell.project.kind_name = "map_resources".into();
            s.shell.project.selected = Some(project);
            s
        });
        view = Some(state.clone());
        gpui_component::Root::new(state, w, cx)
    });
    let view = view.unwrap();
    cx.simulate_resize(size(px(1440.), px(960.)));
    cx.run_until_parked();
    click(cx, "studio-resource-empty-overview");
    click(cx, "studio-resource-back");
    click(cx, "studio-resource-advanced");
    assert!(cx.debug_bounds("studio-resource-package").is_some());
    cx.update(|_, cx| view.update(cx, |s, cx| s.shell.flow.fields.install(doc, true, cx)));
    cx.run_until_parked();
    click(cx, "studio-grid-mode-1");
    click(cx, "studio-resource-grid");
    click(cx, "studio-resource-overview");
    cx.update(|_, cx| view.update(cx, |s, cx| s.change_language(cx)));
    cx.run_until_parked();
    click(cx, "studio-open-city-0");
    let schema = cx.update(|_, cx| {
        let doc = view.read(cx).shell.flow.fields.doc.as_ref().unwrap();
        assert_eq!(doc.count(), 1, "{:?}", doc.snapshot()["strokes"]);
        assert!(doc.layer_coverage(0, coal).unwrap().1);
        doc.snapshot()
    });
    let rev = commit(&app, &name, schema.clone(), None).unwrap();
    let mut saved = open(&app, &name).unwrap().unwrap();
    assert_eq!(saved.revision.as_deref(), Some(rev.as_str()));
    assert_eq!(saved.snapshot(), schema);
    assert!(saved.layer_coverage(0, coal).unwrap().1);
    saved.undo();
    assert!(!saved.layer_coverage(0, coal).unwrap().1);
    saved.redo().unwrap();
    assert!(saved.layer_coverage(0, coal).unwrap().1);
    build_saved(&app, &root);
}
#[test]
#[ignore = "requires OPENSCP_HALF_COAST_SOURCE_DIR"]
fn studio_saved_half_coast_discovery_and_actions() {
    let (app, project) = setup("map");
    let name = project.rel_path;
    let root = project.folder_path.unwrap();
    let l = Locale(false);
    command(&app,&name,"initialize",json!({"mod_type":"map","workflow":"half-coast","author":"Terrain test","description":"Map author"}),l).unwrap();
    let initial = command(&app, &name, "map-editor-open", json!({}), l).unwrap();
    let found=command(&app,&name,"map-editor-discover-sources",json!({"directory":std::env::var("OPENSCP_HALF_COAST_SOURCE_DIR").unwrap(),"language":initial["recipe"]["language"]}),l).unwrap();
    assert_eq!(found["ready"], true, "{found}");
    let mut payload =
        json!({"revision":initial["revision"],"draft":initial["draft"],"recipe":initial["recipe"]});
    for key in ["sources", "shared_sources"] {
        payload["recipe"][key] = found[key].clone();
    }
    eprintln!("Saving map with discovered source packages");
    let saved = persist(&app, &name, &initial, payload, l).unwrap();
    eprintln!("Reopening map with discovered source packages");
    assert_eq!(saved["recipe"]["sources"], found["sources"]);
    let reopened = command(&app, &name, "map-editor-open", json!({}), l).unwrap();
    assert_eq!(reopened["draft"], saved["draft"]);
    // The distribution step reads the installation setting for the shared map UI,
    // independently of the package paths persisted in the recipe.
    app.block_on(super::settings_set_game_directory(
        &app.state,
        super::GameDirectoryRequest {
            path: std::env::var("OPENSCP_HALF_COAST_SOURCE_DIR").unwrap(),
        },
    ))
    .unwrap();
    build_saved(&app, &root);
}

#[test]
fn studio_exit_fraction_follows_distance_and_ignores_duplicate_points() {
    let points = [
        glam::Vec2::ZERO,
        glam::Vec2::ZERO,
        glam::Vec2::new(100., 0.),
        glam::Vec2::new(100., 300.),
    ];
    assert_eq!(
        super::exits::nearest(&points, glam::Vec2::new(90., 100.)),
        Some(0.5)
    );
    assert_eq!(super::exits::nearest(&points[..2], glam::Vec2::ZERO), None);
}

#[test]
#[ignore = "requires a native graphics device"]
fn studio_saved_map_opens_3d_and_returns_to_project_settings() {
    let (app, project) = setup("map");
    let name = project.rel_path.clone();
    let initial = command(&app, &name, "map-editor-open", json!({}), Locale(false)).unwrap();
    let mut payload =
        json!({"revision":initial["revision"],"draft":initial["draft"],"recipe":initial["recipe"]});
    config::set_mode(&mut payload["draft"], "landscape");
    persist(&app, &name, &initial, payload, Locale(false)).unwrap();
    let layout = openscp_app::workflow::map_layout(&app, &name)
        .unwrap()
        .unwrap();
    let full = command(&app, &name, "map-editor-open", json!({}), Locale(false)).unwrap();
    for key in ["manifest", "revision", "draft", "recipe"] {
        assert_eq!(layout[key], full[key], "{key}");
    }
    let mut platform = TestAppContext::single();
    platform.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    // TestPlatform has no HWND to host the native swap chain. Load the
    // real 3D document and GPU resources, then mount only the toolbar
    // control for hit-testing. Live rendering is covered in region/brush.rs.
    struct Toolbar(gpui::Entity<Studio>);
    impl gpui::Render for Toolbar {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            use gpui::ParentElement;
            let link = self.0.update(cx, |s, cx| s.map_settings_link(cx));
            gpui::div().children(link)
        }
    }
    let mut view = None;
    let (_, cx) = platform.add_window_view(|w, cx| {
        let state = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.compact = true;
            s.shell.services = Some(std::sync::Arc::new(app));
            s.shell.page = Page::Develop;
            s.shell.project.kind_name = "map".into();
            s.shell.project.selected = Some(project);
            s
        });
        view = Some(state.clone());
        let toolbar = cx.new(|cx| {
            cx.observe(&state, |_, _, cx| cx.notify()).detach();
            Toolbar(state)
        });
        gpui_component::Root::new(toolbar, w, cx)
    });
    let view = view.unwrap();
    cx.simulate_resize(size(px(1440.), px(960.)));
    cx.update(|_, cx| view.update(cx, |s, cx| s.open_map_config(cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert_eq!(s.shell.page, Page::Editor, "{:?}", s.failed);
        assert!(s.editor.is_some(), "{:?}", s.failed);
    });
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            use gpui::{Bounds, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, point};
            let start = point(px(420.), px(350.));
            let end = start + point(px(54.), px(-24.));
            s.bounds = Bounds::new(point(px(120.), px(40.)), size(px(900.), px(740.)));
            let ed = s.editor.as_mut().unwrap();
            ed.tool = crate::edit::Tool::Route;
            let camera = ed.camera;
            let routes = ed.routes().to_vec();
            s.camera_down(
                &MouseDownEvent {
                    button: MouseButton::Right,
                    position: start,
                    ..Default::default()
                },
                w,
                cx,
            );
            assert!(s.camera_move(
                &MouseMoveEvent {
                    pressed_button: Some(MouseButton::Right),
                    position: end,
                    ..Default::default()
                },
                cx
            ));
            s.camera_up(
                &MouseUpEvent {
                    button: MouseButton::Right,
                    position: end,
                    ..Default::default()
                },
                w,
                cx,
            );
            let ed = s.editor.as_ref().unwrap();
            assert!(ed.routes() == routes);
            assert_eq!(camera.yaw, ed.camera.yaw);
            assert_eq!(camera.pitch, ed.camera.pitch);
            assert_ne!(camera.pivot, ed.camera.pivot);
            assert!(s.navigation_drag.is_none());
        })
    });
    click(cx, "studio-map-settings");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert_eq!(s.shell.page, Page::Develop, "{:?}", s.failed);
        assert!(
            s.shell
                .flow
                .cities
                .as_ref()
                .is_some_and(|a| a.project == name && a.tab == Tab::Generation && a.configuring)
        );
    });
    // Go to another global tab while the saved scene is still being
    // prepared, then return through the existing Editor tab. That tab must
    // reopen the project rather than display an empty standalone viewport.
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            s.open_saved_terrain(cx);
            assert!(s.loading && s.busy && s.project_terrain);
            s.navigate(Page::Overview, cx);
            assert!(!s.busy && !s.loading && s.editor.is_none());
            s.go(Page::Editor, w, cx);
            assert_eq!(s.shell.page, Page::Develop);
            assert!(s.shell.reading && s.shell.flow.cities.is_none());
            s.navigate(Page::Files, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert_eq!(s.shell.page, Page::Files);
        assert!(!s.busy && !s.loading && s.editor.is_none());
        assert!(s.shell.flow.cities.is_none() && s.failed.is_none());
    });
}

#[path = "map_live.rs"]
mod live;

#[path = "map_palette_tests.rs"]
mod palette_tests;

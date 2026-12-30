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
        assert_eq!(s.shell.page, Page::Workflow, "{:?}", s.failed);
        assert_eq!(s.shell.project.kind_name, "assets");
        assert!(s.failed.is_none(), "{:?}", s.failed);
        assert!(s.shell.flow.doc.is_some());
    });
    click(cx, "asset-behavior");
    let file = folder.join("asset.lot.json");
    assert!(!file.exists());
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
    click(cx, "asset-paths");
    click(cx, "asset-add-path");
    let canvas = cx.debug_bounds("asset-path-board").unwrap();
    for dx in [-70., 0., 70.] {
        cx.simulate_click(
            canvas.center() + gpui::point(px(dx), px(1.)),
            Default::default(),
        );
        cx.run_until_parked();
    }
    click(cx, "asset-parts");
    assert!(cx.debug_bounds("auto-place").is_some());
    click(cx, "parts-light-1");
    click(cx, "parts-mode-3");
    click(cx, "parts-lot");
    cx.update(|_, cx| {
        let s = view.read(cx);
        let data = &s.shell.flow.behavior.as_ref().unwrap().draft.data;
        assert_eq!(data["pendingScene"]["units"].as_array().unwrap().len(), 9);
    });
    click(cx, "asset-panels");
    assert!(cx.debug_bounds("panel-custom").is_some());
    super::panels::exercise_canvas(&view, cx);
    super::trial::check_coordinates(&view, cx);
    click(cx, "asset-material");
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
        assert!(
            b.report.as_ref().unwrap().errors.is_empty(),
            "{:?}",
            b.report.as_ref().unwrap().errors
        );
    });
    click(cx, "behavior-back");
    click(cx, "asset-behavior");
    assert!(cx.debug_bounds("asset-scene").is_some());
    assert!(cx.debug_bounds("asset-ground").is_some());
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
    assert!(cx.debug_bounds("auto-place").is_some());
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.edit_behavior(cx, |b, _| {
                b.mutate(|d| {
                    let lights = d.data["lightUnits"].as_array_mut().unwrap();
                    assert_eq!(lights.len(), 9);
                    lights[0]["diffuse"] = json!(1.125);
                    lights[0]["cullDistance"] = json!("Max");
                })
            })
        })
    });
    click(cx, "behavior-save");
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
        manifest["dependencies"]["resources"]["pathEntries"],
        json!(["0x418A18B1"])
    );
    let compiled = service::asset_build_m1::workbench_logic::compile(&scene, &|_| false).unwrap();
    assert_eq!(compiled.menu.unwrap()["title"], "New park");
    assert!(compiled.behaviors.iter().any(|b| b["type"] == "park"));
}

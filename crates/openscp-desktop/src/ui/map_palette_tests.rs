//! Exercise the native five-tab inspector independently of HWND presentation.
use super::*;
use crate::{
    document::{self, Loaded, Open},
    edit::{Editor, Tool},
};
use gpui::{div, prelude::*};
struct Inspector(gpui::Entity<Studio>);
impl gpui::Render for Inspector {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let inspector = self.0.update(cx, |s, cx| {
            let ed = s.editor.as_ref().unwrap();
            crate::ui::map_palette::controls(ed, ed.map().unwrap(), s.language, cx)
        });
        div()
            .h_full()
            .w(px(366.))
            .flex()
            .flex_col()
            .child(inspector)
    }
}
#[test]
fn studio_map_native_sidebar_edits_scene_and_reopens() {
    let (app, project) = setup("map");
    let name = project.rel_path.clone();
    let initial = command(&app, &name, "map-editor-open", json!({}), Locale(false)).unwrap();
    let mut payload =
        json!({"revision":initial["revision"],"draft":initial["draft"],"recipe":initial["recipe"]});
    config::set_mode(&mut payload["draft"], "legacy");
    payload["draft"]["resourceLayers"] = layers::preset(15);
    payload["draft"]["routes"] = json!([
        {"id":"route-1","kind":"highway","vertices":[[-900.,0.,0.],[900.,0.,0.]],"snapToGround":true,"manualElevation":true},
        {"id":"route-2","kind":"rail","vertices":[[-1000.,100.,0.],[1000.,100.,0.]]}]);
    persist(&app, &name, &initial, payload, Locale(false)).unwrap();
    let root = PathBuf::from(project.folder_path.as_ref().unwrap());
    let Loaded::Doc(doc) = document::open(&root, Open::Auto).unwrap() else {
        panic!("map")
    };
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
            s.shell.page = Page::Editor;
            s.shell.project.kind_name = "map".into();
            s.shell.project.selected = Some(project);
            s.editor = Some(Editor::new(doc));
            s
        });
        view = Some(state.clone());
        let pane = cx.new(|cx| {
            cx.observe(&state, |_, _, cx| cx.notify()).detach();
            Inspector(state)
        });
        gpui_component::Root::new(pane, w, cx)
    });
    let view = view.unwrap();
    cx.simulate_resize(size(px(800.), px(940.)));
    cx.run_until_parked();
    for id in [
        "map-generator-0",
        "map-generator-5",
        "map-city-0",
        "map-route-0",
        "map-route-1",
    ] {
        let r = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"));
        assert!(
            r.size.width > px(260.) && r.size.height >= px(29.),
            "{id} {r:?}"
        );
    }
    eprintln!("Selecting last generator");
    click(cx, "map-generator-5");
    cx.update(|_, cx| {
        let ed = view.read(cx).editor.as_ref().unwrap();
        assert_eq!((ed.map_tab, ed.map_sidebar.generator), (2, 5));
    });
    assert!(cx.debug_bounds("layer-5-seed").is_some());
    click(cx, "map-tab-0");
    eprintln!("Selecting city");
    click(cx, "map-city-0");
    assert!(cx.debug_bounds("city-0-nameZh").is_some());
    click(cx, "city-0-nameEn");
    eprintln!("Editing localized city name");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("lanzhou");
    click(cx, "city-0-nameZh");
    cx.update(|_, cx| {
        let ed = view.read(cx).editor.as_ref().unwrap();
        assert_eq!(ed.map().unwrap().city_names_en().next(), Some("lanzhou"));
    });
    click(cx, "map-tab-1");
    click(cx, "map-add-greatwork");
    cx.update(|_, cx| {
        view.update(cx, |s, _| {
            let ed = s.editor.as_mut().unwrap();
            use crate::ui::map_palette::WorkTool;
            assert_eq!(ed.map_sidebar.great_work, Some(WorkTool::Place));
            let set = |ed: &mut Editor, x: f32| {
                ed.edit_settings(|d| d["greatWorks"] = json!([[450., 350.], [x, 350.]]))
            };
            set(ed, 1650.).unwrap();
            set(ed, 2610.).unwrap();
            assert!(set(ed, 4100.).is_err());
            assert!(set(ed, 450.).is_err());
            ed.history(false);
            assert_eq!(ed.map().unwrap().great_works(), &[[450., 350.], [1650., 350.]]);
            ed.history(true);
            assert_eq!(ed.map().unwrap().great_works(), &[[450., 350.], [2610., 350.]]);
        })
    });
    click(cx, "map-tab-0");
    click(cx, "map-work-site-1");
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).editor.as_ref().unwrap().map_sidebar.great_work,
            Some(crate::ui::map_palette::WorkTool::Move(1)));
    });
    click(cx, "map-remove-greatwork");
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let ed = s.editor.as_mut().unwrap();
            assert_eq!(ed.map().unwrap().great_works(), &[[450., 350.]]);
            ed.history(false);
            cx.notify();
        })
    });
    cx.run_until_parked();
    eprintln!("Editing roads");
    click(cx, "map-route-0");
    cx.update(|_, cx| {
        let ed = view.read(cx).editor.as_ref().unwrap();
        assert!(ed.tool == Tool::Route && ed.route.lane == 0 && ed.map_sidebar.city.is_none());
    });
    click(cx, "map-tab-1");
    click(cx, "map-add-rail");
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let ed = s.editor.as_mut().unwrap();
            assert_eq!(ed.map_tab, 0);
            assert_eq!(ed.routes().len(), 3);
            assert_eq!(ed.routes()[2].manual_elevation, Some(true));
            ed.camera.frame_map(&ed.doc);
            let view = glam::Vec2::new(1072., 850.);
            for (ndc, down) in [
                (glam::Vec2::new(-0.18, 0.), true),
                (glam::Vec2::new(0.18, 0.), false),
            ] {
                let hit = ed.brush_hit(ndc, view).unwrap();
                let target = (hit / ed.doc.size[0] as f32 - 0.5) * ed.doc.extent;
                ed.route_pointer(ndc, view, down).unwrap();
                let p = ed.routes()[2].vertices.last().unwrap();
                assert!(target.distance(glam::Vec2::new(p[0], p[1])) < 0.1);
            }
            ed.finish();
            assert_eq!(ed.routes()[2].vertices.len(), 2);
            ed.history(false);
            assert!(ed.routes()[2].vertices.is_empty());
            ed.history(false);
            assert_eq!(ed.routes().len(), 2);
            ed.history(true);
            assert_eq!(ed.routes().len(), 3);
            ed.history(false);
            ed.tool = Tool::Pan;
            cx.notify();
        })
    });
    eprintln!("Checking dimensions and brush properties");
    click(cx, "map-tab-3");
    assert!(cx.debug_bounds("map-height-offset").is_some());
    click(cx, "map-tab-4");
    for (id, tool) in [
        ("map-brush-smooth", Tool::Smooth),
        ("map-brush-erase", Tool::Erase),
    ] {
        click(cx, id);
        cx.update(|_, cx| assert!(view.read(cx).editor.as_ref().unwrap().tool == tool, "{id}"));
        click(cx, "clear-map-tool");
    }
    click(cx, "map-brush-wind");
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let ed = s.editor.as_mut().unwrap();
            assert!(ed.map_sidebar.wind);
            ed.map_sidebar.wind_direction = 315;
            let center = glam::Vec2::splat(ed.doc.size[0] as f32 * 0.5);
            ed.line(center, center + glam::Vec2::splat(10.));
            ed.finish();
            assert_eq!(ed.map().unwrap().field_count(), 1);
            ed.history(false);
            assert_eq!(ed.map().unwrap().field_count(), 0);
            ed.history(true);
            cx.notify();
        })
    });
    click(cx, "map-brush-coal");
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let ed = s.editor.as_mut().unwrap();
            assert!(
                !ed.map_sidebar.wind
                    && ed.tool == Tool::Paint
                    && ed.map().unwrap().field_layer() == 2
            );
            ed.edit_settings(|d| d["resourceLayers"][2]["enabled"] = json!(false))
                .unwrap();
            ed.edit_settings(|d| d["generation"]["offset"] = json!(24.))
                .unwrap();
            ed.history(false);
            assert_eq!(ed.map().unwrap().terrain_offset(), 0.);
            ed.history(true);
            ed.doc.save(None).unwrap();
            s.change_language(cx);
        })
    });
    cx.run_until_parked();
    let (saved, _) = openscp_project::MapProject::open(&root).unwrap();
    assert_eq!(saved.great_works(), &[[450., 350.], [2610., 350.]]);
    assert_eq!(saved.city_names_en().next(), Some("lanzhou"));
    assert_eq!(
        saved.generators().nth(2),
        Some(("wm-forest", "forest", false))
    );
    let state = command(&app, &name, "map-editor-open", json!({}), Locale(false)).unwrap();
    assert_eq!(state["recipe"]["labels"]["en-US"][2], "lanzhou");
    assert_eq!(
        state["recipe"]["labels"]["zh-CN"][2],
        initial["recipe"]["labels"]["zh-CN"][2]
    );
    assert_eq!(saved.city_wind(0), Some(315));
    assert_eq!(saved.field_count(), 1);
    assert_eq!(saved.lanes().len(), 2);
}

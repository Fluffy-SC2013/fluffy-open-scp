//! Exercise the real Studio and switch controls on TestPlatform. A completed
//! frame is injected, with no GPU, services, filesystem, or animation loop.
use super::{
    Locale, Page, Palette, Plan, Region3DPlot, RegionSummaryDto, Shot, Studio, Summary, Vec2,
    apply_controls,
};
use gpui::{
    AppContext, Entity, MouseButton, RenderImage, ScrollDelta, ScrollWheelEvent, TestAppContext,
    VisualTestContext, point, px, size,
};
use std::sync::Arc;

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let bounds = cx.debug_bounds(name).expect(name);
    assert!(
        bounds.size.width > px(0.) && bounds.size.height > px(0.),
        "{name} {bounds:?}"
    );
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}
fn install_frame(view: &Entity<Studio>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let m = &mut s.shell.tools.map;
            m.sources
                .paths
                .push("SimCity_RegionTerrain0.package".into());
            m.regions.push(RegionSummaryDto {
                group: "00000001".into(),
                display_name: Some("模拟地区".into()),
                display_name_en: Some("Sample".into()),
                numeric_id: "1".into(),
                plot_count: 1,
            });
            m.group = Some(0);
            let site = |x, kind: &str| Region3DPlot {
                x,
                y: 0.,
                z: 0.,
                uid: kind.to_owned(),
                kind: kind.to_owned(),
                name: Some("测试城市".into()),
                name_en: Some("Test city".into()),
                info: None,
            };
            let data = Plan {
                engine: None,
                sites: vec![site(0., "city"), site(3800., "greatwork")],
                summaries: (0..2)
                    .map(|_| Summary {
                        environment: Some("00000001".into()),
                        coverage: [Some(25.); 9],
                    })
                    .collect(),
                extent: 16384.,
                origin: Vec2::splat(-8192.),
                spacing: 16.,
                sea: -870.,
                peak: 40.,
                water: false,
                available: [true, true, false, true, true, false, false],
                status: "ready".into(),
                roads: true,
            };
            m.camera = data.home();
            m.frame = Some((
                Shot {
                    size: [1024, 640],
                    camera: m.camera,
                    layers: [true; 4],
                    resource: None,
                    opacity: 0.75,
                },
                Arc::new(RenderImage::new(vec![image::Frame::new(
                    image::RgbaImage::new(2, 2),
                )])),
            ));
            m.preview = Some(data);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

#[test]
fn map_panel_inline_pick_layers_camera_and_fullscreen() {
    let mut app = TestAppContext::single();
    app.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let mut owner = None;
    let (_, cx) = app.add_window_view(|w, cx| {
        let view = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.compact = true;
            s.shell.page = Page::Maps;
            s
        });
        owner = Some(view.clone());
        gpui_component::Root::new(view, w, cx)
    });
    let view = owner.unwrap();
    cx.simulate_resize(size(px(1420.), px(940.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("region-empty").is_some());
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.shell.tools.map.scope_error = Some("test package read error".into());
            cx.notify();
        })
    });
    cx.run_until_parked();
    let warning = cx
        .debug_bounds("map-scope-error")
        .expect("package scope error");
    assert!(warning.size.height > px(0.));
    assert!(warning.bottom() < cx.debug_bounds("region-empty").unwrap().top());
    cx.update(|_, cx| {
        view.update(cx, |s, _| {
            assert!(s.failed.is_none());
            s.shell.tools.map.scope_error = None;
        })
    });
    install_frame(&view, cx);
    let initial = cx.debug_bounds("map-stage").unwrap();
    let details = cx.debug_bounds("region-inspector").unwrap();
    assert!(details.left() > initial.right());
    assert_eq!(details.size.width, px(280.));
    click(cx, "map-stage");
    cx.update(|_, cx| assert_eq!(view.read(cx).shell.tools.map.selected, Some(0)));
    assert!(cx.debug_bounds("region-city-resources").is_some());
    let great_work = cx.update(|_, cx| {
        let m = &view.read(cx).shell.tools.map;
        let data = m.preview.as_ref().unwrap();
        let shot = m.frame.as_ref().unwrap().0;
        let uv = shot
            .camera
            .project(
                super::orbit::anchor(&data.sites[1], data.sea),
                shot.aspect(),
            )
            .unwrap();
        initial.origin + point(initial.size.width * uv.x, initial.size.height * uv.y)
    });
    cx.simulate_click(great_work, Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).shell.tools.map.selected, Some(1)));
    // TestPlatform retains selectors after unmount. Verify the replacement
    // view by its own bounds and the newly selected record.
    let title = cx
        .debug_bounds("region-greatwork")
        .expect("great work title");
    assert!(details.contains(&title.center()));

    click(cx, "region-resource-1");
    assert!(cx.debug_bounds("region-opacity").is_some());
    click(cx, "region-resource-3"); // Missing city groundwater must be disabled.
    cx.update(|_, cx| assert_eq!(view.read(cx).shell.tools.map.resource, Some(0)));
    click(cx, "region-resource-1");
    cx.update(|_, cx| assert_eq!(view.read(cx).shell.tools.map.resource, None));
    for id in [
        "region-layer-0",
        "region-layer-1",
        "region-layer-2",
        "region-layer-3",
    ] {
        click(cx, id);
    }
    click(cx, "map-stage");
    cx.update(|_, cx| {
        let map = &view.read(cx).shell.tools.map;
        assert_eq!(map.controls, [false; 4]);
        assert_eq!(map.selected, Some(1));
    });
    let home = cx.update(|_, cx| view.read(cx).shell.tools.map.camera);
    let center = initial.center();
    for button in [MouseButton::Middle, MouseButton::Right] {
        let start = cx.update(|_, cx| view.read(cx).shell.tools.map.camera);
        let end = center + point(px(37.), px(14.));
        cx.simulate_mouse_down(center, button, Default::default());
        cx.simulate_mouse_move(end, button, Default::default());
        cx.simulate_mouse_up(end, button, Default::default());
        let now = cx.update(|_, cx| view.read(cx).shell.tools.map.camera);
        if button == MouseButton::Right {
            let size = Vec2::new(initial.size.width.into(), initial.size.height.into());
            let moved = now.project(start.target, size.x / size.y).unwrap();
            assert!(((moved - 0.5) * size).abs_diff_eq(Vec2::new(37., 14.), 0.01));
            assert_eq!(start.radius, now.radius);
        } else {
            assert_eq!(start.target, now.target);
            assert_ne!(start.eye(), now.eye());
        }
    }
    cx.simulate_event(ScrollWheelEvent {
        position: center,
        delta: ScrollDelta::Pixels(point(px(0.), px(68.))),
        ..Default::default()
    });
    cx.update(|_, cx| {
        let m = &view.read(cx).shell.tools.map;
        assert_ne!(m.camera.target, home.target);
        assert!(m.camera.radius < home.radius);
    });
    click(cx, "region-reset");
    cx.update(|_, cx| assert_eq!(view.read(cx).shell.tools.map.camera, home));
    click(cx, "region-full");
    assert!(cx.debug_bounds("map-stage").unwrap().size.width > initial.size.width);
    let stage = cx.debug_bounds("map-stage").unwrap();
    assert!(stage.right() > details.right());
    let plots = cx.debug_bounds("region-layer-0").unwrap();
    assert!(plots.left() > stage.left() + stage.size.width * 0.7);
    assert!(cx.debug_bounds("region-layer-1").unwrap().top() > plots.bottom());
    click(cx, "region-resource-5");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.map_fullscreen() && s.shell.page == Page::Maps);
        assert_eq!(s.shell.tools.map.resource, Some(4));
        assert!(s.editor.is_none());
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(
        cx.debug_bounds("map-stage").unwrap().size.width,
        initial.size.width
    );
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            assert!(!s.map_fullscreen());
            assert_eq!(s.shell.tools.map.resource, Some(4));
            assert_eq!(s.shell.tools.map.selected, Some(1));
            s.language = Locale(true);
            apply_controls(Palette::new(s.language, false), cx);
            cx.notify();
        });
        w.refresh();
    });
    cx.run_until_parked();
    click(cx, "region-full");
    click(cx, "region-full");
    assert_eq!(
        cx.debug_bounds("map-stage").unwrap().size.width,
        initial.size.width
    );

    cx.simulate_resize(size(px(880.), px(700.)));
    cx.run_until_parked();
    let canvas = cx.debug_bounds("map-stage").unwrap();
    let inspector = cx.debug_bounds("region-inspector").unwrap();
    assert!(canvas.size.height > px(200.), "{canvas:?}");
    assert!(
        inspector.top() > canvas.bottom(),
        "{inspector:?} {canvas:?}"
    );
    assert!(inspector.size.width > px(420.));
}

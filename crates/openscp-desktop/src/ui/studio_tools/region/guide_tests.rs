use super::{Guide, Locale, Page, Palette, RegionSummaryDto, Studio, apply_controls};
use gpui::{AppContext, Entity, TestAppContext, VisualTestContext, px, size};

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx.debug_bounds(id).expect(id);
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}

fn setup(app: &mut TestAppContext) -> (Entity<Studio>, &mut VisualTestContext) {
    app.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let mut view = None;
    let (_, cx) = app.add_window_view(|w, cx| {
        let s = cx.new(|cx| {
            let mut studio = Studio::new(w, cx);
            studio.smoke = true;
            studio.shell.compact = true;
            studio.shell.page = Page::Maps;
            studio
        });
        view = Some(s.clone());
        gpui_component::Root::new(s, w, cx)
    });
    cx.simulate_resize(size(px(1280.), px(800.)));
    cx.run_until_parked();
    (view.unwrap(), cx)
}

#[test]
fn map_guide_handles_missing_sources_and_exit() {
    let mut app = TestAppContext::single();
    let (view, cx) = setup(&mut app);
    let reload = cx.debug_bounds("map-reload").unwrap();
    let guide = cx.debug_bounds("map-guide").unwrap();
    assert!(guide.left() > reload.right());
    assert_eq!(guide.center().y, reload.center().y);
    click(cx, "map-guide");
    let card = cx.debug_bounds("tour-card").unwrap();
    cx.update(|_, cx| {
        let m = &view.read(cx).shell.tools.map;
        let anchor = m.guide.as_ref().unwrap().anchor.bounds().unwrap();
        assert!(anchor.right() <= reload.left() && !card.intersects(&anchor));
    });
    click(cx, "tour-close");
    cx.update(|_, cx| assert!(view.read(cx).shell.tools.map.guide.is_none()));
    click(cx, "map-guide");
    cx.update(|_, cx| assert!(view.read(cx).shell.tools.map.guide.is_some()));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).shell.tools.map.guide.is_none()));
    click(cx, "map-guide");
    cx.update(|_, cx| view.update(cx, |s, cx| s.navigate(Page::Raster, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.shell.page == Page::Raster && s.shell.tools.map.guide.is_none());
    });
}

#[test]
fn map_guide_targets_group_in_reordered_menu_and_reselects() {
    let mut app = TestAppContext::single();
    let (view, cx) = setup(&mut app);
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let m = &mut s.shell.tools.map;
            let entry = |group: &str| RegionSummaryDto {
                group: group.into(),
                display_name: Some(group.into()),
                display_name_en: Some(group.into()),
                numeric_id: "1".into(),
                plot_count: 16,
            };
            let missing = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tmp/map-guide-20270101/missing/SimCity_RegionTerrain0.package");
            m.sources.paths = vec![missing.display().to_string()];
            m.regions = vec![entry("BC357A2B"), entry("c04182e4")];
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, "map-guide");
    let button = cx.update(|_, cx| {
        view.read(cx)
            .shell
            .tools
            .map
            .guide
            .as_ref()
            .unwrap()
            .anchor
            .bounds()
            .unwrap()
    });
    assert!(cx.debug_bounds("tour-card").unwrap().top() > button.bottom());
    cx.simulate_click(button.center(), Default::default());
    cx.run_until_parked();
    let option = cx.debug_bounds("map-guide-option").unwrap();
    let card = cx.debug_bounds("tour-card").unwrap();
    cx.update(|_, cx| {
        let g = view.read(cx).shell.tools.map.guide.as_ref().unwrap();
        assert!(g.anchor.bounds().unwrap().contains(&option.center()));
        assert!(card.right() < option.left());
    });
    click(cx, "map-guide-option");
    let render = cx.debug_bounds("region-render").unwrap();
    cx.update(|_, cx| {
        let m = &view.read(cx).shell.tools.map;
        let g = m.guide.as_ref().unwrap();
        assert_eq!(m.group, Some(1));
        assert_eq!(g.tour.index, 1);
        assert!(g.anchor.bounds().unwrap().contains(&render.center()));
    });
    // A failed render must leave the guide attached for the normal retry.
    for action in ["region-render", "tour-next"] {
        click(cx, action);
        cx.update(|_, cx| {
            let m = &view.read(cx).shell.tools.map;
            assert!(m.loader.error.is_some() && !m.loader.busy());
            assert_eq!(m.guide.as_ref().unwrap().tour.index, 1);
        });
    }
    click(cx, "tour-previous");
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            s.change_language(cx);
            s.theme(false, w, cx);
        })
    });
    cx.simulate_resize(size(px(960.), px(600.)));
    cx.run_until_parked();
    click(cx, "tour-next");
    let card = cx.debug_bounds("tour-card").unwrap();
    assert!(card.right() <= px(960.) && card.bottom() <= px(600.));
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let m = &mut s.shell.tools.map;
            assert_eq!(m.guide.as_ref().unwrap().tour.index, 1);
            m.select_group(0, cx);
            assert_eq!(m.guide.as_ref().unwrap().tour.index, 0);
            m.select_group(1, cx);
            m.guide_rendered();
            assert!(m.guide.is_none());
        })
    });
}

#[test]
fn map_guide_validates_overrides() {
    let file = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/map-guide-20270101")
        .join(format!("{}.json", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let config = super::DEFAULT.replace("C04182E4", "BC357A2B");
    std::fs::write(&file, &config).unwrap();
    assert_eq!(
        Guide::load(Some(file.clone())).unwrap().region().1,
        "BC357A2B"
    );
    for bad in [
        config.replace("BC357A2B", "invalid"),
        config.replace("render\"", "bad\""),
        config.replace("SimCity_RegionTerrain0", "../bad"),
    ] {
        std::fs::write(&file, bad).unwrap();
        assert!(Guide::load(Some(file.clone())).is_err());
    }
    std::fs::remove_file(file).unwrap();
}

use super::{
    Arc, GameDirectoryRequest, Guide, Locale, Page, Palette, PathBuf, Services, Spot, Studio,
    apply_controls, matches_row, rows, service, settings_set_game_directory,
};
use gpui::{AppContext, Bounds, Entity, Pixels, TestAppContext, VisualTestContext, px, size};

fn fixture(
    app: &mut TestAppContext,
    data: Option<String>,
) -> (Entity<Studio>, &mut VisualTestContext) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/product-tour-20270101")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(root.join("workspace")).unwrap();
    let root = root.canonicalize().unwrap();
    sc_store::Store::open(root.join("openscp.db"))
        .unwrap()
        .set_workspace_config(&root.join("workspace").to_string_lossy())
        .unwrap();
    let svc = Services::open(service::Paths {
        local: root.clone(),
        roaming: root,
        resources: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri"),
    })
    .unwrap();
    if let Some(path) = data {
        svc.block_on(settings_set_game_directory(
            &svc.state,
            GameDirectoryRequest { path },
        ))
        .unwrap();
    }
    app.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx)
    });
    let mut handle = None;
    let (_, cx) = app.add_window_view(|w, cx| {
        let view = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.services = Some(Arc::new(svc));
            s
        });
        handle = Some(view.clone());
        gpui_component::Root::new(view, w, cx)
    });
    let view = handle.unwrap();
    cx.simulate_resize(size(px(1280.), px(800.)));
    cx.update(|w, cx| view.update(cx, |s, cx| s.go(Page::Packages, w, cx)));
    cx.run_until_parked();
    (view, cx)
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let rect = cx.debug_bounds(name).expect(name);
    cx.simulate_click(rect.center(), Default::default());
    cx.run_until_parked();
}

fn target(view: &Entity<Studio>, cx: &mut VisualTestContext, index: usize) -> Bounds<Pixels> {
    let card = cx.debug_bounds("tour-card").expect("visible guide");
    let rect = cx.update(|w, cx| {
        let studio = view.read(cx);
        let g = studio.shell.browser.guide.as_ref().expect("active guide");
        let bounds = g.anchor.bounds();
        eprintln!(
            "step {} {:?} at {:?}, card {:?}, error {:?}",
            g.tour.index, g.spot, bounds, card, studio.failed
        );
        assert_eq!(g.tour.index, index);
        let viewport = w.viewport_size();
        assert!(card.bottom() <= viewport.height && card.right() <= viewport.width);
        assert!(card.size.height > px(100.) && card.size.width >= px(300.));
        bounds.expect("target in viewport")
    });
    assert!(!rect.intersects(&card));
    rect
}

#[test]
fn package_guide_missing_source_and_dismissal() {
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(&mut app, None);
    let refresh = cx.debug_bounds("package-refresh").unwrap();
    let guide = cx.debug_bounds("package-guide").unwrap();
    assert!(guide.left() > refresh.right());
    assert_eq!(guide.center().y, refresh.center().y);
    click(cx, "package-guide");
    target(&view, cx, 0);
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).shell.browser.guide.as_ref().unwrap().spot,
            Some(Spot::Import)
        );
    });
    click(cx, "tour-close");
    cx.update(|_, cx| assert!(view.read(cx).shell.browser.guide.is_none()));
    click(cx, "package-guide");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).shell.browser.guide.is_none()));
    click(cx, "package-guide");
    cx.update(|_, cx| view.update(cx, |s, cx| s.navigate(Page::Overview, cx)));
    cx.update(|_, cx| assert!(view.read(cx).shell.browser.guide.is_none()));
}

#[test]
fn package_guide_config_override_and_constraints() {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/product-tour-20270101")
        .join(format!("{}.json", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let json = super::DEFAULT.replace("SimCity_App.package", "Custom.package");
    std::fs::write(&file, &json).unwrap();
    let g = Guide::load(Some(file.clone())).unwrap();
    assert!(matches!(g.tour.current(),super::Target::Package {file} if file=="Custom.package"));
    for bad in [
        json.replace("Custom.package", "../bad.package"),
        json.replace("propertyTab", "unknown"),
        json.replace("propertyTab", "details"),
        json.replace("\"preview\"", "\"details\""),
        json.replace("\"unit\"", "\"menu2\""),
    ] {
        std::fs::write(&file, &bad).unwrap();
        assert!(Guide::load(Some(file.clone())).is_err());
    }
    std::fs::remove_file(file).unwrap();
}

#[test]
#[ignore = "read-only SimCity_App, SimCity_Graphics and SimCity_DLC0 packages and DX12"]
fn package_guide_real_clicks_and_arbitrary_unit() {
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(
        &mut app,
        Some(std::env::var("OPENSCP_HALF_COAST_SOURCE_DIR").unwrap()),
    );
    click(cx, "package-guide");
    let first = target(&view, cx, 0);
    cx.simulate_click(first.center(), Default::default());
    cx.run_until_parked();
    target(&view, cx, 1);
    click(cx, "tour-previous");
    target(&view, cx, 0);
    click(cx, "tour-next");
    target(&view, cx, 1);
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            s.change_language(cx);
            s.theme(false, w, cx);
        })
    });
    cx.simulate_resize(size(px(960.), px(600.)));
    cx.run_until_parked();
    let graphics = target(&view, cx, 1);
    cx.simulate_click(graphics.center(), Default::default());
    cx.run_until_parked();
    target(&view, cx, 2);
    click(cx, "tour-next");
    let tab = target(&view, cx, 3);
    cx.update(|_, cx| {
        let b = &view.read(cx).shell.browser;
        assert_eq!(b.workspace.tabs.len(), 3);
        assert!(
            b.current
                .as_ref()
                .unwrap()
                .package
                .path
                .ends_with("SimCity_DLC0.package")
        );
    });
    cx.simulate_click(tab.center(), Default::default());
    cx.run_until_parked();
    cx.simulate_resize(size(px(1280.), px(800.)));
    cx.run_until_parked();
    let row = target(&view, cx, 4);
    let expected = cx.update(|_, cx| {
        let b = &view.read(cx).shell.browser;
        assert_eq!(b.filter, Some(rows::PROP));
        let entries = &b.current.as_ref().unwrap().resources.items;
        assert!(matches_row(&entries[1], "unit"));
        entries[1].tgi.clone()
    });
    // Select a different Unit from the highlighted first row.
    cx.simulate_click(
        row.center() + gpui::point(px(0.), row.size.height),
        Default::default(),
    );
    cx.run_until_parked();
    target(&view, cx, 5);
    click(cx, "tour-next");
    let preview = target(&view, cx, 6);
    assert!(
        cx.debug_bounds("pkg-mode-preview")
            .unwrap()
            .contains(&preview.center())
    );
    cx.update(|_, cx| {
        let b = &view.read(cx).shell.browser;
        assert_eq!(b.selected.as_ref(), Some(&expected));
        assert!(b.workspace.unit && b.hex.is_some());
    });
    cx.simulate_click(preview.center(), Default::default());
    cx.run_until_parked();
    let viewer = target(&view, cx, 7);
    assert!(
        cx.debug_bounds("property-viewer")
            .unwrap()
            .contains(&viewer.center())
    );
    cx.update(|_, cx| {
        let b = &view.read(cx).shell.browser;
        assert!(b.workspace.preview_mode && b.props.is_some());
        assert_eq!(b.selected.as_ref(), Some(&expected));
    });
    click(cx, "tour-previous");
    target(&view, cx, 6);
    click(cx, "tour-next");
    let viewer = target(&view, cx, 7);
    cx.simulate_click(viewer.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        let b = &s.shell.browser;
        assert!(
            s.asset_viewer_open() && b.deck.model.is_some(),
            "{:?}",
            s.failed
        );
        assert!(b.guide.is_none() && b.deck.loading.is_none());
        assert_eq!(b.selected.as_ref(), Some(&expected));
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(!s.asset_viewer_open());
        assert!(s.shell.browser.guide.is_none());
    });
}

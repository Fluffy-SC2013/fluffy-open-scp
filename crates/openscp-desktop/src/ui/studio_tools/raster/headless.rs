//! Exercise the real sidebar route using GPUI's in-memory TestPlatform.
use super::{Locale, Page, Palette, Services, Studio, apply_controls, service};
use gpui::{AppContext, TestAppContext, VisualTestContext, px};
use std::{path::PathBuf, sync::Arc};

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).expect(selector);
    assert!(
        bounds.size.width > px(0.) && bounds.size.height > px(0.),
        "{selector}: {bounds:?}"
    );
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked()
}

#[test]
fn raster_standalone_generate_paint_history_and_replace() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/raster-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(root.join("managed")).unwrap();
    let root = root.canonicalize().unwrap();
    let store = sc_store::Store::open(root.join("openscp.db")).unwrap();
    store
        .set_workspace_config(&root.join("managed").to_string_lossy())
        .unwrap();
    drop(store);
    let services = Arc::new(
        Services::open(service::Paths {
            local: root.clone(),
            roaming: root.clone(),
            resources: root.clone(),
        })
        .unwrap(),
    );
    let mut app = TestAppContext::single();
    app.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let mut view = None;
    let (_, cx) = app.add_window_view(|w, cx| {
        let owner = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.compact = true;
            s.shell.services = Some(services.clone());
            s
        });
        view = Some(owner.clone());
        gpui_component::Root::new(owner, w, cx)
    });
    let view = view.unwrap();
    cx.simulate_resize(gpui::size(px(1360.), px(920.)));
    cx.update(|w, cx| view.update(cx, |s, cx| s.go(Page::Raster, w, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("raster-generate").is_none());
    cx.update(|w, cx| view.update(cx, |s, cx| s.raster_profile(1, w, cx)));
    cx.run_until_parked();
    let left = cx.debug_bounds("raster-composer").unwrap();
    let right = cx.debug_bounds("raster-inspector").unwrap();
    assert!(right.left() - left.right() > px(280.));
    for n in [
        "raster-design-0",
        "raster-design-1",
        "raster-design-2",
        "raster-design-3",
        "raster-design-4",
        "raster-design-5",
    ] {
        assert!(cx.debug_bounds(n).is_some())
    }
    click(cx, "raster-generate");
    let pixels = cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.shell.page == Page::Raster && s.editor.is_none());
        let art = s.shell.tools.raster.desk.art.as_ref().unwrap();
        assert_eq!(art.style.name, "ORBIT HOTEL");
        assert_eq!(art.size, [128, 64]);
        assert_eq!(art.style.recipe.as_ref().unwrap().seed, 2076);
        art.pixels.clone()
    });
    click(cx, "raster-plus-0");
    click(cx, "raster-slot-3");
    cx.update(|_, cx| {
        let desk = &view.read(cx).shell.tools.raster.desk;
        assert_eq!(desk.brush.width, 5);
        assert_eq!(desk.brush.slot, 3)
    });
    click(cx, "raster-board");
    let edited = cx.update(|_, cx| {
        view.read(cx)
            .shell
            .tools
            .raster
            .desk
            .art
            .as_ref()
            .unwrap()
            .pixels
            .clone()
    });
    assert!(pixels != edited, "stroke failed to change the mask");
    for (action, expected) in [("raster-action-0", &pixels), ("raster-action-1", &edited)] {
        click(cx, action);
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert!(s.shell.tools.raster_dirty());
            assert!(s.shell.tools.raster.desk.art.as_ref().unwrap().pixels == *expected);
        });
    }
    let data = cx.update(|_, cx| {
        super::files::schema(
            view.read(cx).shell.tools.raster.desk.art.as_ref().unwrap(),
            true,
        )
    });
    for (kind, file) in [
        (super::Format::Json, "sign.raster.json"),
        (super::Format::Png, "sign.png"),
        (super::Format::Package, "sign.package"),
    ] {
        let path = root.join(file);
        super::files::save(
            &services,
            path.clone(),
            kind,
            data.clone(),
            None,
            String::new(),
            Locale(false),
        )
        .unwrap();
        if kind == super::Format::Package {
            let pkg = dbpf::Package::open(path).unwrap();
            assert_eq!(pkg.entries().len(), 1);
            let bytes = pkg.read(&pkg.entries()[0]).unwrap();
            let raster = rw4::RasterImage::parse(&bytes).unwrap();
            assert!(raster.decode_top_mip_rgba().unwrap() == edited);
        } else {
            let art = super::files::import(&path, 1, Locale(true)).unwrap();
            assert!(art.pixels == edited);
            if kind == super::Format::Json {
                assert_eq!(art.style.recipe.unwrap().seed, 2076)
            }
        }
    }
    let narrow = cx.debug_bounds("raster-board").unwrap();
    click(cx, "raster-toggle");
    // The TestPlatform remembers selectors after a subtree is detached. Measure
    // the same surviving drawing surface before and after both transitions.
    cx.update(|_, cx| assert!(!view.read(cx).shell.tools.raster.desk.fold[0]));
    let wide = cx.debug_bounds("raster-board").unwrap();
    assert!(
        wide.size.width > narrow.size.width + px(460.),
        "{narrow:?} -> {wide:?}"
    );
    click(cx, "raster-toggle");
    cx.update(|_, cx| assert!(view.read(cx).shell.tools.raster.desk.fold[0]));
    assert_eq!(
        narrow.size.width,
        cx.debug_bounds("raster-board").unwrap().size.width
    );
    click(cx, "raster-plus-0");
    cx.update(|_, cx| assert_eq!(view.read(cx).shell.tools.raster.desk.brush.width, 6));
    for answer in ["取消", "放弃修改"] {
        cx.update(|w, cx| view.update(cx, |s, cx| s.raster_profile(2, w, cx)));
        cx.run_until_parked();
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
        cx.update(|_, cx| {
            let s = view.read(cx);
            let r = &s.shell.tools.raster;
            assert!(s.shell.page == Page::Raster && s.editor.is_none());
            if answer == "取消" {
                assert_eq!(r.profile, Some(1));
                assert!(r.desk.art.as_ref().unwrap().pixels == edited)
            } else {
                assert_eq!(r.profile, Some(2));
                assert!(r.desk.art.is_none())
            }
        });
    }
    // Select visual motifs without changing the destination material.
    click(cx, "decal-family-1");
    click(cx, "decal-subject-13");
    cx.update(|_, cx| {
        let desk = &view.read(cx).shell.tools.raster.desk;
        assert_eq!(desk.recipe(cx).unwrap().title(), "MID TECH FACTORY");
    });
    click(cx, "decal-family-2");
    click(cx, "decal-subject-17");
    click(cx, "decal-family-3");
    click(cx, "decal-subject-21");
    click(cx, "decal-adjust-0-2");
    click(cx, "decal-adjust-1-2");
    click(cx, "decal-palette-5");
    click(cx, "decal-next");
    click(cx, "raster-design-1");
    let check = |cx: &mut VisualTestContext, seed| {
        cx.update(|_, cx| {
            let d = &view.read(cx).shell.tools.raster.desk;
            let art = d.art.as_ref().unwrap();
            let r = art.style.recipe.as_ref().unwrap();
            assert_eq!(art.profile, 2);
            assert_eq!((r.mode, r.seed, r.palette), (21, seed, 5));
            assert_eq!((r.options.direction, r.options.detail), (2, 2));
            assert_eq!(d.recipe(cx).as_ref(), Some(r));
            assert!(r.generate() == art.pixels);
        })
    };
    check(cx, 2083);
    click(cx, "raster-design-2");
    check(cx, 2085);
    click(cx, "raster-action-0");
    check(cx, 2083);
    click(cx, "raster-action-1");
    check(cx, 2085);
    let zh = cx.debug_bounds("decal-adjust-0-2").unwrap();
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            s.language = Locale(true);
            apply_controls(Palette::new(s.language, false), cx);
            w.refresh();
        })
    });
    cx.run_until_parked();
    assert_ne!(
        cx.debug_bounds("decal-adjust-0-2").unwrap().size.width,
        zh.size.width
    );
    cx.update(|w, cx| view.update(cx, |s, cx| s.raster_blank([64, 128], w, cx)));
    cx.run_until_parked();
    cx.simulate_prompt_answer("Discard");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.shell.page == Page::Raster && s.editor.is_none());
        assert_eq!(
            s.shell.tools.raster.desk.art.as_ref().unwrap().size,
            [64, 128]
        );
    });

    // Stack on narrow windows, then reach the last inspector section by
    // scrolling the same container users scroll. The earlier wide selectors
    // alone do not establish that the controls are actually clickable here.
    cx.simulate_resize(gpui::size(px(690.), px(960.)));
    cx.run_until_parked();
    cx.update(|w, cx| {
        let s = view.read(cx);
        s.shell.tools.raster.desk.small_screen.scroll_to_bottom();
        w.refresh();
    });
    cx.run_until_parked();
    let inspector = cx.debug_bounds("raster-inspector").unwrap();
    let settings = cx.debug_bounds("raster-section-5").unwrap();
    assert!(inspector.size.width > px(440.), "{inspector:?}");
    assert!(
        settings.top() > px(70.) && settings.bottom() <= px(960.),
        "{settings:?}"
    );
    click(cx, "raster-slot-2");
    click(cx, "raster-section-5");
    cx.update(|_, cx| {
        let d = &view.read(cx).shell.tools.raster.desk;
        assert_eq!(d.brush.slot, 2);
        assert!(d.fold[5]);
    });
    cx.simulate_resize(gpui::size(px(1360.), px(920.)));
    cx.update(|w, cx| view.update(cx, |s, cx| s.raster_profile(0, w, cx)));
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Discard");
    cx.run_until_parked();
    cx.update(|w, cx| view.update(cx, |s, cx| s.raster_blank([64, 64], w, cx)));
    cx.run_until_parked();
    click(cx, "raster-auto");
    cx.update(|_, cx| {
        let d = &view.read(cx).shell.tools.raster.desk;
        assert!(d.planner.enabled);
        assert!(d.art.as_ref().unwrap().pixels.iter().all(|&v| v == 0));
    });
    // Rapid edits must apply the last complete seed, including its metadata.
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            for seed in [76, 38, 1204] {
                s.lot_seed(seed, w, cx);
            }
        })
    });
    cx.run_until_parked();
    let edited = cx.update(|_, cx| {
        view.read(cx)
            .shell
            .tools
            .raster
            .desk
            .planner
            .cards()
            .unwrap()
            .layers
            .pixels
            .clone()
    });
    click(cx, "raster-apply-plan");
    let plan = cx.update(|_, cx| {
        let d = &view.read(cx).shell.tools.raster.desk;
        assert!(!d.planner.enabled);
        let art = d.art.as_ref().unwrap();
        assert!(art.pixels.contains(&255));
        assert_eq!(art.style.meta["lot"]["autoLayout"]["seed"], 1204);
        assert!(art.pixels == *edited);
        assert_eq!(art.style.meta["lot"]["colors"][0][3], 3);
        art.pixels.clone()
    });
    click(cx, "raster-action-0");
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .shell
                .tools
                .raster
                .desk
                .art
                .as_ref()
                .unwrap()
                .pixels
                .iter()
                .all(|&c| c == 0)
        )
    });
    click(cx, "raster-action-1");
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .shell
                .tools
                .raster
                .desk
                .art
                .as_ref()
                .unwrap()
                .pixels
                == plan
        )
    });
}

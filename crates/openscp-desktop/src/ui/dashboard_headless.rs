//! In-memory GPUI TestPlatform. Any persistent test data uses a separate store in the project scratch directory.
use super::{Locale, Page, Palette, Studio, apply_controls, stack};
use gpui::{Context, Entity, Window, prelude::*, px};
use gpui::{TestAppContext, VisualTestContext};

struct OverviewFixture(Entity<Studio>);
impl Render for OverviewFixture {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *cx.global::<Palette>();
        self.0.update(cx, |s, cx| {
            stack()
                .flex_row()
                .size_full()
                .text_size(px(13.))
                .when(!s.shell.compact, |root| root.child(s.sidebar(p, cx)))
                .child(s.overview(p, w, cx))
        })
    }
}
fn fixture(cx: &mut TestAppContext) -> (Entity<Studio>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let (fixture, cx) = cx.add_window_view(|w, cx| {
        let view = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.compact = true;
            // Hold the service gate so route clicks cannot start a real database.
            s.shell.working = true;
            s.shell.dashboard.loaded = true;
            s
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        OverviewFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    (view, cx)
}
fn resize(cx: &mut VisualTestContext, width: f32, height: f32) {
    cx.simulate_resize(gpui::size(px(width), px(height)));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
}

#[test]
fn overview_breakpoints_and_route_clicks() {
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(&mut app);
    for width in [1800., 1101., 850., 720., 600.] {
        resize(cx, width, 1800.);
        let page = cx.debug_bounds("overview-content").expect("overview");
        assert_eq!(page.size.width, px((width - 32.).min(1440.)));
        let a = cx.debug_bounds("Package").expect("packages");
        let b = cx.debug_bounds("Boxes").expect("assets");
        assert_eq!(a.origin.y == b.origin.y, width > 850.);
        let rec = cx.debug_bounds("recent-packages").expect("history");
        let events = cx.debug_bounds("recent-events").expect("events");
        assert_eq!(rec.origin.y == events.origin.y, width > 850.);
        let logs = cx.debug_bounds("logs").expect("runtime");
        assert!(logs.right() <= page.right());
        assert!(rec.origin.y > logs.bottom());
    }
    resize(cx, 1440., 1800.);
    for (id, target) in [
        ("open-docs", Page::Docs),
        ("open-dbpf", Page::Packages),
        ("logs", Page::Runtime),
        ("overview-view-all", Page::Packages),
    ] {
        let bounds = cx.debug_bounds(id).expect(id);
        cx.simulate_click(bounds.center(), Default::default());
        cx.update(|_, cx| assert_eq!(view.read(cx).shell.page, target, "{id}"));
    }
}

fn example_stats() -> super::PackageStatisticsResponse {
    use super::service::stats::{
        ExtensionStat, PackageStat, PackageStatisticsResponse, TotalsStat,
    };
    let extensions: Vec<_> = (1..=9u64)
        .map(|v| ExtensionStat {
            ext: format!("t{v}"),
            type_id: v as u32,
            known: v != 1,
            count: v,
            stored_size: v * 100,
            decompressed_size: v * 200,
        })
        .collect();
    let packages = (0..5)
        .map(|i| PackageStat {
            name: format!("SimCity_RegionTerrain{i}_a_very_long_name_for_a_package.package"),
            path: format!("D:/test/{i}.package"),
            file_size: 900,
            entry_count: 9,
            known_decompressed: 1760,
            unknown_decompressed: 40,
            extensions: vec![extensions[i].clone()],
        })
        .collect();
    PackageStatisticsResponse {
        packages,
        extensions,
        failed: vec![],
        totals: TotalsStat {
            file_size: 4500,
            stored_size: 4500,
            decompressed_size: 9000,
            known_decompressed: 8800,
            unknown_decompressed: 200,
            known_count: 44,
            unknown_count: 1,
            entry_count: 45,
        },
    }
}

#[test]
fn expanded_breakdown_remains_in_page_flow_and_switches_language() {
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(&mut app);
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let d = &mut s.shell.dashboard;
            let stats = example_stats();
            d.charts = super::charts::Charts::new(&stats);
            d.stats = Some(stats);
            d.history = (0..24)
                .map(|id| super::service::Package {
                    path: format!("D:/sources/SimCity_RegionTerrain{id}_test.package"),
                    id,
                    size: 123,
                    entry_count: 100,
                    open_count: 7,
                    version: 1,
                    last_opened_at: 0,
                })
                .collect();
            d.events = vec![super::service::ActivityEvent {
                id: 1,
                level: "warn".into(),
                created_at: 1,
                topic: "runtime.key_event".into(),
                operation_id: None,
                message: "test".into(),
                payload: Some(serde_json::json!({"eventID":42})),
            }];
            cx.notify();
        })
    });
    for (width, columns) in [(1680., 4), (960., 2), (690., 1)] {
        resize(cx, width, 2500.);
        let mix = cx.debug_bounds("mix").unwrap();
        let coverage = cx.debug_bounds("coverage").unwrap();
        let chart = cx.debug_bounds("overview-histogram").unwrap();
        assert_eq!(chart.size.height, px(228.));
        assert!(chart.bottom() < mix.bottom());
        assert_eq!(mix.origin.y == coverage.origin.y, columns > 1);
        let entries = cx.debug_bounds("entries").unwrap();
        let capacity = cx.debug_bounds("capacity").unwrap();
        let dominant = cx.debug_bounds("dominant").unwrap();
        assert_eq!(entries.origin.y == capacity.origin.y, columns > 1);
        assert_eq!(entries.origin.y == dominant.origin.y, columns == 4);
        assert!(entries.origin.y > mix.bottom().max(coverage.bottom()));
        let toggle = cx.debug_bounds("breakdown").unwrap();
        assert!(toggle.origin.y > dominant.bottom());
        assert!(toggle.size.width < px(260.));
    }
    for id in ["count-bar-0", "entry-spark-0", "capacity-spark-4"] {
        let target = cx.debug_bounds(id).expect(id);
        assert!(
            target.size.width > px(0.) && target.size.height > px(0.),
            "{id} {target:?}"
        );
        cx.simulate_mouse_move(target.center(), None, Default::default());
        let popup = cx.debug_bounds("overview-tooltip").expect("chart hover");
        assert!(
            popup.origin.y >= target.center().y && popup.right() <= px(690.),
            "{id} {popup:?}"
        );
    }
    cx.simulate_mouse_move(gpui::point(px(1.), px(1.)), None, Default::default());
    let before = cx.debug_bounds("overview-timings").unwrap();
    let toggle = cx.debug_bounds("breakdown").unwrap();
    cx.simulate_click(toggle.center(), Default::default());
    assert!(cx.debug_bounds("breakdown-title").is_some());
    let first = cx.debug_bounds("package-detail-0").unwrap();
    let fifth = cx.debug_bounds("package-detail-4").unwrap();
    let after = cx.debug_bounds("overview-timings").unwrap();
    assert!(fifth.origin.y > first.bottom());
    assert!(after.origin.y > fifth.bottom() && after.origin.y > before.origin.y);
    cx.simulate_click(toggle.center(), Default::default());
    assert_eq!(
        cx.debug_bounds("overview-timings").unwrap().origin.y,
        before.origin.y
    );
    cx.update(|_, cx| view.update(cx, |s, cx| s.change_language(cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("breakdown").unwrap().size.width > toggle.size.width);
    cx.update(|_, cx| assert!(view.read(cx).shell.dashboard.loaded));
}

#[test]
fn loading_failure_and_scrolling_keep_header_inside_page() {
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(&mut app);
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.shell.dashboard.loaded = false;
            cx.notify();
        })
    });
    resize(cx, 1200., 410.);
    assert!(cx.debug_bounds("overview-loading").is_some());
    assert!(cx.debug_bounds("Package").is_none());
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.shell.working = false;
            s.failed = Some("offline".into());
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("overview-error").is_some());
    // TestPlatform retains the previous debug selector map, even for
    // removed nodes. Verify the actual flow ends at the error.
    let error = cx.debug_bounds("overview-error").unwrap();
    let page = cx.debug_bounds("overview-content").unwrap();
    assert!((page.bottom() - error.bottom()).abs() < px(1.));
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.shell.dashboard.loaded = true;
            s.failed = None;
            cx.notify();
        })
    });
    cx.run_until_parked();
    let header = cx.debug_bounds("open-docs").unwrap();
    cx.simulate_event(gpui::ScrollWheelEvent {
        position: gpui::point(px(250.), px(220.)),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-24.))),
        ..Default::default()
    });
    assert!(cx.debug_bounds("open-docs").unwrap().origin.y < header.origin.y);
}

#[test]
fn isolated_package_index_and_timing_clear_round_trip() {
    use super::{Services, service};
    use std::{path::PathBuf, sync::Arc};
    // Seed the local DB before opening the service so Windows never takes
    // its legacy-data fallback. Never use Application::system in this test.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/overview-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let local_db = dir.join("openscp.db");
    let store = sc_store::Store::open(&local_db).unwrap();
    let overlay = dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
        dbpf::ResourceId {
            type_id: 0x00b1b104,
            group: 0,
            instance: 1,
        },
        vec![1u8, 2, 3, 4],
    )])
    .unwrap();
    let path = dir.join("test.PACKAGE");
    std::fs::write(&path, &overlay).unwrap();
    let package = sc_store::PackageInput {
        path: path.to_string_lossy().into_owned(),
        size: overlay.len() as i64,
        entry_count: 1,
        version: 1,
    };
    store.record_package_open(&package).unwrap();
    let samples = [("model_load", 215.), ("texture_compose", 17.5)].map(|(stage, duration_ms)| {
        sc_store::RenderTelemetryInput {
            session_key: "overview".into(),
            stage: stage.into(),
            trigger: "test".into(),
            duration_ms,
            metadata: None,
        }
    });
    store.record_render_telemetry(&samples).unwrap();
    assert!(local_db.is_file());
    let application = Arc::new(
        Services::open(service::Paths {
            local: dir.clone(),
            roaming: dir.clone(),
            resources: dir.clone(),
        })
        .unwrap(),
    );
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(&mut app);
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.shell.services = Some(application);
            s.shell.dashboard.loaded = false;
            s.shell.working = false;
            s.refresh(cx);
        })
    });
    cx.run_until_parked();
    resize(cx, 1300., 1800.);
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_none(), "{:?}", s.failed);
        let d = &s.shell.dashboard;
        assert_eq!(d.history.len(), 1);
        assert_eq!(d.history[0].path, package.path);
        assert_eq!(d.stats.as_ref().unwrap().totals.entry_count, 1);
        assert_eq!(d.charts.counts.len(), 1);
        let t = d.telemetry.as_ref().unwrap();
        assert_eq!(t.window_days, 7);
        assert_eq!(t.total_count, 2);
        assert_eq!(t.stages[0].stage, "model_load");
    });
    let before = cx.update(|_, cx| view.read(cx).shell.dashboard.generation);
    cx.update(|_, cx| view.update(cx, |s, cx| s.refresh(cx)));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).shell.dashboard.generation, before));
    let button = cx.debug_bounds("clear-telemetry").unwrap();
    for (action, remaining) in [("取消", 2), ("清空", 0)] {
        cx.simulate_click(button.center(), Default::default());
        assert!(cx.has_pending_prompt());
        assert_eq!(store.render_telemetry_summary(7).unwrap().total_count, 2);
        cx.simulate_prompt_answer(action);
        cx.run_until_parked();
        assert_eq!(
            store.render_telemetry_summary(7).unwrap().total_count,
            remaining
        );
        cx.update(|_, cx| {
            let d = &view.read(cx).shell.dashboard;
            assert_eq!(d.telemetry.as_ref().unwrap().total_count, remaining);
            assert!(d.telemetry_error.is_none());
        });
    }
    assert_eq!(store.list_packages(100).unwrap()[0].path, package.path);
}

#[test]
fn overview_with_open_sidebar_preserves_card_and_action_bounds() {
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(&mut app);
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.shell.compact = false;
            let stats = example_stats();
            s.shell.dashboard.charts = super::charts::Charts::new(&stats);
            s.shell.dashboard.stats = Some(stats);
            cx.notify();
        })
    });
    for dark in [true, false] {
        for width in [960., 1101., 1280., 1920.] {
            resize(cx, width, 1800.);
            let page = cx.debug_bounds("overview-content").unwrap();
            assert_eq!(page.size.width, px((width - 244. - 32.).min(1440.)));
            let docs = cx.debug_bounds("open-docs").unwrap();
            let packages = cx.debug_bounds("open-dbpf").unwrap();
            assert_eq!(docs.size.height, px(28.));
            assert_eq!(packages.origin.x - docs.right(), px(8.));
            assert!(packages.right() <= page.right());
            assert_eq!(cx.debug_bounds("Package").unwrap().size.height, px(64.));
            for id in [
                "logs",
                "coverage",
                "dominant",
                "overview-timings",
                "recent-events",
            ] {
                let child = cx.debug_bounds(id).unwrap();
                assert!(
                    child.origin.x >= page.origin.x && child.right() <= page.right() + px(1.),
                    "{id}: {child:?} in {page:?}"
                );
            }
            cx.update(|_, cx| assert_eq!(cx.global::<Palette>().dark, dark));
        }
        if dark {
            cx.update(|w, cx| {
                view.update(cx, |s, cx| {
                    s.change_language(cx);
                    s.theme(false, w, cx);
                })
            });
        }
    }
}

#[test]
fn history_watch_key_and_unique_paths_match_use_package_stats() {
    let package = |path: &str| super::service::Package {
        id: 1,
        path: path.to_string(),
        size: 12,
        entry_count: 2,
        version: 1,
        open_count: 1,
        last_opened_at: 100,
    };
    let old = [
        package("A.Package"),
        package("A.Package"),
        package("A.package"),
        package("temp.zip"),
    ];
    assert_eq!(super::statistic_paths(&old), ["A.Package", "A.package"]);
    let mut current = old.clone();
    current[0].id += 1;
    current[0].open_count += 1;
    assert!(!super::history_changed(&old, &current));
    assert!(super::history_changed(&old, &current[..3]));
    for field in 0..5 {
        let mut current = old.clone();
        let item = &mut current[0];
        match field {
            0 => item.path.push('z'),
            1 => item.size += 1,
            2 => item.entry_count += 1,
            3 => item.version += 1,
            _ => item.last_opened_at += 1,
        }
        assert!(super::history_changed(&old, &current));
    }
}

#[test]
fn snapshot_survives_a_statistics_error_and_a_background_refresh() {
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(&mut app);
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let stats = example_stats();
            let d = &mut s.shell.dashboard;
            d.charts = super::charts::Charts::new(&stats);
            d.stats = Some(stats);
            d.unavailable = Some("index unavailable".into());
            cx.notify();
        })
    });
    resize(cx, 1320., 1800.);
    let mix = cx.debug_bounds("mix").unwrap();
    assert!(mix.size.height > px(228.));
    let error_y = mix.origin.y;
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let d = &mut s.shell.dashboard;
            d.unavailable = None;
            d.scanning = true;
            cx.notify();
        })
    });
    cx.run_until_parked();
    let refreshing = cx.debug_bounds("mix").unwrap();
    assert_eq!(refreshing.size, mix.size);
    assert!(refreshing.origin.y < error_y);
}

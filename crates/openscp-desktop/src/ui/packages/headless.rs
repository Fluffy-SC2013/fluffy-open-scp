//! All drawing and input stay inside GPUI TestPlatform. No package manager,
//! database, graphics adapter, file dialog or system clipboard is opened.
use super::{Locale, Page, Palette, Studio, Tgi, apply_controls, package, rows, stack};
use gpui::{Context, Entity, TestAppContext, VisualTestContext, Window, prelude::*, px};
struct Pane(Entity<Studio>);
impl Render for Pane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *cx.global::<Palette>();
        self.0.update(cx, |s, cx| {
            stack()
                .size_full()
                .child(s.package_detail(p, cx).size_full())
        })
    }
}
pub(super) fn fixture(app: &mut TestAppContext) -> (Entity<Studio>, &mut VisualTestContext) {
    app.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx)
    });
    let mut handle = None;
    let (_, cx) = app.add_window_view(|w, cx| {
        let view = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.page = Page::Packages;
            s.shell.working = true;
            s
        });
        handle = Some(view.clone());
        let pane = cx.new(|cx| {
            cx.observe(&view, |_, _, cx| cx.notify()).detach();
            Pane(view)
        });
        gpui_component::Root::new(pane, w, cx)
    });
    let view = handle.unwrap();
    cx.simulate_resize(gpui::size(px(358.), px(590.)));
    cx.run_until_parked();
    (view, cx)
}
fn select(
    view: &Entity<Studio>,
    cx: &mut VisualTestContext,
    ty: u32,
    bytes: usize,
    unsupported: bool,
) {
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let b = &mut s.shell.browser;
            b.clear(cx);
            let t = Tgi {
                type_id: ty,
                group: 0,
                instance: 0xff,
            };
            b.selected = Some(t.clone());
            b.current = Some(package::OpenPackageResponse {
                package: package::PackageSummary {
                    package_id: 1,
                    path: "sample.package".into(),
                    size: bytes as u64,
                    kind: "DBPF".into(),
                    major_version: 2,
                    minor_version: 0,
                    entry_count: 1,
                },
                resources: package::ResourcePage {
                    items: vec![package::ResourceSummary {
                        tgi: t.clone(),
                        offset: 0,
                        stored_size: bytes as u64,
                        decompressed_size: bytes as u64,
                        compressed: false,
                        semantic: None,
                    }],
                    total: 1,
                    offset: 0,
                    limit: 50,
                    type_counts: vec![],
                },
            });
            let hex = package::ResourceBytes {
                package_id: 1,
                tgi: t,
                offset: 0,
                total_length: bytes as u64,
                bytes: vec![0xaa; bytes],
            };
            b.workspace.preview_mode = false;
            if unsupported {
                b.unsupported_resource(hex)
            } else {
                b.hex = Some(hex)
            }
            cx.notify()
        })
    });
    cx.run_until_parked();
}
fn visible(cx: &mut VisualTestContext, key: &'static str, show: bool) {
    let bounds = cx.debug_bounds(key);
    assert_eq!(bounds.is_some(), show, "{key}: {bounds:?}");
    if let Some(rect) = bounds {
        assert!(
            rect.size.width > px(0.) && rect.size.height > px(0.),
            "{key} {rect:?}"
        )
    }
}
fn click(cx: &mut VisualTestContext, key: &'static str) {
    let rect = cx.debug_bounds(key).expect(key);
    cx.simulate_click(rect.center(), Default::default());
    cx.run_until_parked();
}
#[test]
fn package_preview_hides_unavailable_actions_and_copies_the_current_tgi() {
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(&mut app);
    for key in [
        "pkg-mode-hex",
        "pkg-mode-preview",
        "pkg-export",
        "pkg-mesh",
        "pkg-edit",
    ] {
        visible(cx, key, false)
    }
    select(&view, cx, rows::RW4, 0, false);
    visible(cx, "pkg-mode-hex", true);
    for key in [
        "pkg-mode-preview",
        "pkg-export",
        "pkg-mesh",
        "pkg-hex-bytes",
    ] {
        visible(cx, key, false)
    }
    select(&view, cx, 0xdeadbeef, 35, true);
    visible(cx, "pkg-mode-preview", false);
    visible(cx, "pkg-export", true);
    select(&view, cx, 0xdeadbeef, 35, false);
    visible(cx, "pkg-mode-preview", true);
    visible(cx, "pkg-export", true);
    visible(cx, "pkg-hex-bytes", true);
    click(cx, "pkg-copy");
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("deadbeef:00000000:000000ff")
        )
    });
    select(&view, cx, 0xdeadbeef, 35, true);
    // GPUI keeps earlier debug bounds. Assert the actual visibility predicate
    // after changing an already mounted resource.
    cx.update(|_, cx| {
        let b = &view.read(cx).shell.browser;
        assert!(!b.workspace.preview_mode);
        assert!(b.hex.is_some());
        assert!(!b.can_preview(b.selected.as_ref().unwrap()));
    });
    select(&view, cx, rows::PROP, 48, false);
    cx.update(|_, cx| {
        let b = &view.read(cx).shell.browser;
        assert!(b.can_preview(b.selected.as_ref().unwrap()));
    });
    visible(cx, "pkg-mode-preview", true);
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let b = &mut s.shell.browser;
            b.hex = None;
            b.workspace.preview_mode = true;
            s.present_property(
                package::PropertyPreviewData {
                    claimed_count: 1,
                    semantic: None,
                    entries: vec![package::PropertyPreviewEntry {
                        hash: 5,
                        name: None,
                        type_name: "Uint32".into(),
                        value: "9".into(),
                        array_len: None,
                    }],
                    card: Some(package::SemanticCardData::ResourceDef {
                        parent: None,
                        resource_name: vec![package::SemanticTextRef {
                            table_id: 3,
                            instance_id: 5,
                            text: Some("Water".into()),
                        }],
                    }),
                },
                cx,
            );
            cx.notify()
        })
    });
    cx.run_until_parked();
    visible(cx, "pkg-edit", true);
    visible(cx, "pkg-mesh", false);
    visible(cx, "prop-tools", false);
    visible(cx, "prop-switch", true);
    click(cx, "prop-switch");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert_eq!(s.shell.page, Page::Packages);
        assert!(!s.shell.browser.deck.prop.specialized);
    });
}

#[test]
fn package_source_search_virtual_lines_select_and_copy() {
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(&mut app);
    let body = format!("unitRule 地图\r\n{}UnitRule 城市\n", "end\n".repeat(4600));
    select(&view, cx, 0x08068aec, body.len(), false);
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let b = &mut s.shell.browser;
            b.workspace.preview_mode = true;
            b.preview =
                Some(super::resource_preview::text_bytes(0x08068aec, body.as_bytes()).unwrap());
            cx.notify();
        })
    });
    cx.run_until_parked();
    visible(cx, "pkg-src-selection", false);
    visible(cx, "src-next", false);
    visible(cx, "pkg-src-lines", true);
    click(cx, "pkg-src-copy");
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some(body.as_str())
        )
    });
    click(cx, "pkg-src-find");
    cx.simulate_input("unit");
    cx.run_until_parked();
    click(cx, "src-next");
    click(cx, "pkg-src-selection");
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("Unit")
        )
    });
}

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
pub(super) fn select(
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
    for width in [358., 570.] {
        cx.simulate_resize(gpui::size(px(width), px(590.)));
        cx.run_until_parked();
        let [export, copy, notes] =
            ["pkg-export", "pkg-copy", "pkg-notes"].map(|k| cx.debug_bounds(k).expect(k));
        assert!((export.center().y - copy.center().y).abs() <= px(1.));
        assert_eq!(copy.center().y, notes.center().y);
        assert!(export.right() <= copy.left() && copy.right() <= notes.left());
        assert!(export.left() >= px(0.) && notes.right() <= px(width));
    }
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
    visible(cx, "pkg-edit", false);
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

#[test]
fn package_source_reverse_find_and_escape_restore_code_selection() {
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(&mut app);
    let bytes = "第一 unit\r\n第二 UNIT".as_bytes();
    select(&view, cx, 0x08068aec, bytes.len(), false);
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let b = &mut s.shell.browser;
            b.workspace.preview_mode = true;
            b.preview = Some(super::resource_preview::text_bytes(0x08068aec, bytes).unwrap());
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, "pkg-src-find");
    cx.simulate_input("unit");
    cx.run_until_parked();
    visible(cx, "src-close-find", true);
    cx.simulate_keystrokes("shift-enter escape ctrl-c");
    cx.run_until_parked();
    // TestPlatform retains selectors from prior frames. Check the restored
    // code focus and copied selection after the find field unmounts.
    cx.update(|w, cx| {
        assert!(view.read(cx).shell.browser.code_focus.is_focused(w));
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("UNIT")
        );
    });
    cx.simulate_keystrokes("ctrl-home shift-right ctrl-c");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("第")
        );
    });
}

#[test]
fn package_raster_switch_keeps_zoom_and_reuses_channels_without_package_io() {
    use super::resource_preview::{Preview, preview_image};
    use rw4::raster::{RasterImage, RasterView};
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(&mut app);
    let bytes = RasterImage::build_raw_bgra(2, 1, &[64, 32, 20, 0, 255, 0, 0, 100], true)
        .unwrap()
        .to_bytes();
    select(&view, cx, 0x2f4e681c, bytes.len(), false);
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let b = &mut s.shell.browser;
            b.workspace.preview_mode = true;
            b.preview = Some(preview_image(&bytes, Some(RasterView::Quantized)).unwrap());
            cx.notify();
        })
    });
    cx.run_until_parked();
    visible(cx, "pkg-image-stage", true);
    visible(cx, "pkg-zoom-reset", false);
    click(cx, "pkg-zoom-in");
    click(cx, "pkg-rotate");
    click(cx, "raster-channel-5");
    cx.update(|_, cx| {
        let b = &view.read(cx).shell.browser;
        assert!(matches!(
            &b.preview,
            Some(Preview::Image {
                view: Some(RasterView::Alpha),
                ..
            })
        ));
        assert_eq!(b.deck.zoom, Some(1.1));
        assert_eq!(b.deck.channels.len(), 1);
    });
    click(cx, "raster-channel-0");
    cx.update(|_, cx| {
        let b = &view.read(cx).shell.browser;
        assert!(matches!(
            &b.preview,
            Some(Preview::Image {
                view: Some(RasterView::Quantized),
                ..
            })
        ));
        assert_eq!(b.deck.zoom, Some(1.1));
        assert_eq!(b.deck.channels.len(), 1);
    });
    click(cx, "pkg-zoom-reset");
    cx.update(|_, cx| {
        let b = &view.read(cx).shell.browser;
        assert_eq!(b.deck.zoom, None);
        assert_eq!(b.deck.channels.len(), 1);
    });
}

#[test]
#[ignore = "read-only SimCity_App.package via OPENSCP_SHADER_APP"]
fn retail_shaders_use_structured_previews_including_hlsl_search_and_copy() {
    use super::{Services, resource_preview::Preview, service, shader};
    use std::{path::PathBuf, sync::Arc};
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/shader-preview-20261230")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).unwrap();
    drop(sc_store::Store::open(root.join("openscp.db")).unwrap());
    let services = Arc::new(
        Services::open(service::Paths {
            local: root.clone(),
            roaming: root.clone(),
            resources: root.clone(),
        })
        .unwrap(),
    );
    let opened = services
        .block_on(package::open_package(
            &services.state,
            package::OpenPackageRequest {
                path: std::env::var("OPENSCP_SHADER_APP").unwrap(),
            },
        ))
        .unwrap();
    let ty = opened
        .resources
        .type_counts
        .iter()
        .find(|ty| ty.type_id == shader::TYPE)
        .unwrap();
    assert_eq!(ty.name, "Shader");
    assert_eq!(ty.count, 32);
    let pkg = services.package(opened.package.package_id).unwrap();
    let entries = pkg
        .entries()
        .iter()
        .filter(|e| e.id.type_id == shader::TYPE)
        .map(|e| Tgi::from(e.id))
        .collect::<Vec<_>>();
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(&mut app);
    cx.update(|_, cx| {
        view.update(cx, |s, _| {
            s.shell.services = Some(services);
            s.shell.working = false;
            s.shell.browser.workspace.remember(opened.clone());
            s.shell.browser.current = Some(opened);
        })
    });
    let mut counts = [0; 4];
    for t in entries {
        cx.update(|w, cx| view.update(cx, |s, cx| s.resource_preview(t.clone(), w, cx)));
        cx.run_until_parked();
        let text = cx.update(|_, cx| {
            let b = &view.read(cx).shell.browser;
            let Some(Preview::Text(src)) = &b.preview else {
                panic!("{:08X} {} {:?}", t.group, t.instance, b.deck.error)
            };
            src.body.clone()
        });
        assert!(!text.contains(['\0', '⟦', '�']));
        let family = shader::Family::of(t.group).unwrap();
        counts[family as usize] += 1;
        match family {
            shader::Family::Fragments => {
                for needle in [
                    "// VS 1 · NullVS",
                    "Current.position = mul(In.position, modelToClip);",
                    "SkinPos",
                    "// PS ",
                    "overlayBlend4Chan",
                ] {
                    assert!(text.contains(needle), "{needle}");
                }
                if t.group == 0x40212002 && t.instance == 3 {
                    visible(cx, "pkg-src-lines", true);
                    click(cx, "pkg-src-copy");
                    cx.update(|_, cx| {
                        assert_eq!(
                            cx.read_from_clipboard().unwrap().text().as_deref(),
                            Some(text.as_str())
                        )
                    });
                    click(cx, "pkg-src-find");
                    cx.simulate_input("modelToClip");
                    cx.run_until_parked();
                    click(cx, "src-next");
                    click(cx, "pkg-src-selection");
                    cx.update(|_, cx| {
                        assert_eq!(
                            cx.read_from_clipboard().unwrap().text().as_deref(),
                            Some("modelToClip")
                        )
                    });
                }
            }
            shader::Family::Library => assert!(text.contains("slot[") && text.contains("PS[")),
            shader::Family::Material => assert_eq!(text.matches("Material 0x").count(), 387),
            shader::Family::Script => assert!(text.contains("0x00000010  SCMain")),
        }
    }
    assert_eq!(counts, [8; 4]);
}

#[test]
fn package_source_embedded_readers_keep_search_and_clipboards_local() {
    use super::CodePreview;
    struct TwoReaders(bool);
    impl Render for TwoReaders {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let raw = if self.0 {
                "已替换"
            } else {
                "第一种\r\n第二种"
            };
            stack()
                .size_full()
                .child(CodePreview::text("one", "text", raw))
                .child(CodePreview::json(
                    "two",
                    serde_json::json!({"key":"第二种"}),
                ))
        }
    }
    let mut app = TestAppContext::single();
    app.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx)
    });
    let mut handle = None;
    let (_, cx) = app.add_window_view(|w, cx| {
        let view = cx.new(|_| TwoReaders(false));
        handle = Some(view.clone());
        gpui_component::Root::new(view, w, cx)
    });
    let view = handle.unwrap();
    cx.simulate_resize(gpui::size(px(340.), px(610.)));
    cx.run_until_parked();
    let clipboard = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap())
    };
    click(cx, "one-find");
    cx.simulate_input("第一");
    cx.run_until_parked();
    click(cx, "two-find");
    cx.simulate_input("第二");
    cx.run_until_parked();
    click(cx, "one-selection");
    assert_eq!(clipboard(cx), "第一");
    click(cx, "two-selection");
    assert_eq!(clipboard(cx), "第二");
    click(cx, "one-copy");
    assert_eq!(clipboard(cx), "第一种\r\n第二种");
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.0 = true;
            apply_controls(Palette::new(Locale(true), false), cx);
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, "one-copy");
    assert_eq!(clipboard(cx), "已替换");
    click(cx, "two-selection");
    assert_eq!(clipboard(cx), "第二");
}

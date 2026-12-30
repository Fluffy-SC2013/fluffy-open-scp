//! A real package and preview service with a GPUI in-memory window.
use super::{Locale, Page, Palette, Services, Studio, Tgi, apply_controls, package, service};
use gpui::{AppContext, TestAppContext, VisualTestContext, px, size};
use sc_properties::{Kind, PropType, Property, PropertyEncoding, PropertyFile, Value};
use std::{path::PathBuf, sync::Arc};
fn click(cx: &mut VisualTestContext, id: &'static str) {
    let rect = cx.debug_bounds(id).expect(id);
    cx.simulate_click(rect.center(), Default::default());
    cx.run_until_parked();
}

#[test]
fn property_and_notes_are_read_only_across_preview_and_hex() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp")
        .join("source-readonly-20261230")
        .join(uuid::Uuid::new_v4().to_string());
    let work = root.join("writing");
    std::fs::create_dir_all(&work).unwrap();
    sc_store::Store::open(root.join("openscp.db"))
        .unwrap()
        .set_workspace_config(&work.to_string_lossy())
        .unwrap();
    let app = Arc::new(
        Services::open(service::Paths {
            local: root.clone(),
            roaming: root.clone(),
            resources: root.clone(),
        })
        .unwrap(),
    );
    let tgi = Tgi {
        type_id: sc_properties::PROPERTY_RESOURCE_TYPE,
        group: 123,
        instance: 543,
    };
    let path = work.join("source.package");
    let output = work.join("export.package");
    let data = PropertyFile {
        claimed_count: 2,
        values: vec![
            Property {
                hash: 1,
                prop_type: PropType::UInt32,
                kind: Kind::Scalar(Value::UInt32(7)),
                encoding: PropertyEncoding::default(),
            },
            Property {
                hash: 2,
                prop_type: PropType::Bool,
                kind: Kind::Scalar(Value::Bool(true)),
                encoding: PropertyEncoding::default(),
            },
        ],
    }
    .encode_canonical()
    .unwrap();
    let broken = [
        (0x2f4e681c, tgi.group),
        (0x2f7d0006, tgi.group),
        (0x08068aeb, tgi.group),
        (super::shader::TYPE, 0x40212002), // truncated HLSL table
        (super::shader::TYPE, 0x40212003), // unknown container
    ]
    .map(|(type_id, group)| Tgi {
        type_id,
        group,
        ..tgi.clone()
    });
    let mut entries = vec![dbpf::OverlayEntry::new(tgi.clone().into(), data)];
    entries.extend(
        broken
            .iter()
            .map(|t| dbpf::OverlayEntry::new(t.clone().into(), vec![0xff, 0xfe, 0xfd])),
    );
    let bytes = dbpf::write_uncompressed_overlay(&entries).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let source = app
        .block_on(package::open_package(
            &app.state,
            package::OpenPackageRequest {
                path: path.display().to_string(),
            },
        ))
        .unwrap();
    let mut test = TestAppContext::single();
    test.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let mut handle = None;
    let (_, cx) = test.add_window_view(|w, cx| {
        let root = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.services = Some(app);
            s.shell.page = Page::Packages;
            s.shell.browser.workspace.remember(source.clone());
            s.shell.browser.current = Some(source);
            s
        });
        handle = Some(root.clone());
        gpui_component::Root::new(root, w, cx)
    });
    let owner = handle.unwrap();
    cx.simulate_resize(size(px(1550.), px(876.)));
    cx.update(|_, cx| owner.update(cx, |s, cx| s.inspect(tgi.clone(), 0, true, cx)));
    cx.run_until_parked();
    for id in ["pkg-edit", "property-sheet", "pkg-new-note"] {
        assert!(cx.debug_bounds(id).is_none(), "unexpected control {id}");
    }
    click(cx, "pkg-notes");
    cx.update(|_, cx| {
        let s = owner.read(cx);
        assert!(s.shell.browser.notes.is_some());
        assert!(s.shell.browser.props.is_some());
        assert_eq!(s.shell.page, Page::Packages);
    });
    assert!(cx.debug_bounds("pkg-note-add").is_none());
    click(cx, "pkg-sheet-close");
    click(cx, "pkg-mode-hex");
    cx.update(|_, cx| assert!(owner.read(cx).shell.browser.hex.is_some()));
    click(cx, "pkg-mode-preview");
    cx.update(|_, cx| {
        let b = &owner.read(cx).shell.browser;
        assert_eq!(b.selected.as_ref(), Some(&tgi));
        assert_eq!(b.props.as_ref().unwrap().entries.len(), 2);
        assert!(b.notes.is_none());
    });
    for t in broken {
        cx.update(|w, cx| owner.update(cx, |s, cx| s.resource_preview(t.clone(), w, cx)));
        cx.run_until_parked();
        cx.update(|_, cx| {
            let b = &owner.read(cx).shell.browser;
            let hex = b
                .hex
                .as_ref()
                .expect("undecodable resource should fall back to Hex");
            assert_eq!(hex.tgi, t);
            assert_eq!(hex.bytes, [0xff, 0xfe, 0xfd]);
            assert!(!b.workspace.preview_mode);
        });
    }
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(!output.exists());
}

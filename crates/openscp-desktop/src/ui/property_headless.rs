//! A real package and real editor service with a GPUI in-memory window.
use super::{Locale, Page, Palette, Services, Studio, Tgi, apply_controls, package, service};
use gpui::{AppContext, TestAppContext, VisualTestContext, point, px, size};
use sc_properties::{Kind, PropType, Property, PropertyEncoding, PropertyFile, Value};
use std::{path::PathBuf, sync::Arc};
fn click(cx: &mut VisualTestContext, id: &'static str) {
    let rect = cx.debug_bounds(id).expect(id);
    cx.simulate_click(rect.center(), Default::default());
    cx.run_until_parked();
}

#[test]
fn property_sheet_keeps_preview_and_exports_a_new_package() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp")
        .join(format!("property-sheet-{}", uuid::Uuid::new_v4()));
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
    let bytes =
        dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(tgi.clone().into(), data)])
            .unwrap();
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
            s.shell
                .browser
                .workspace
                .remember(source.clone(), Default::default());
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
    let edit = cx.debug_bounds("pkg-edit").unwrap();
    click(cx, "pkg-edit");
    let sheet = cx.debug_bounds("property-sheet").unwrap();
    assert_eq!(sheet.size.width, px(360.));
    assert!(sheet.right() >= px(1540.) && sheet.size.height >= px(860.));
    assert_eq!(cx.debug_bounds("pkg-edit").unwrap(), edit);
    cx.update(|_, cx| {
        assert!(owner.read(cx).shell.browser.props.is_some());
        assert!(
            owner
                .read(cx)
                .shell
                .browser
                .edit
                .as_ref()
                .unwrap()
                .file
                .is_some()
        );
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(owner.read(cx).shell.browser.edit.is_none()));
    click(cx, "pkg-edit");
    cx.simulate_click(point(px(200.), px(480.)), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert!(owner.read(cx).shell.browser.edit.is_none()));
    click(cx, "pkg-edit");
    let search = cx.update(|_, cx| {
        owner
            .read(cx)
            .shell
            .browser
            .edit
            .as_ref()
            .unwrap()
            .search
            .clone()
    });
    for (text, expect) in [
        ("BOOL", vec![1]),
        ("0x00000001", vec![0]),
        ("missing", vec![]),
        ("", vec![0, 1]),
    ] {
        cx.update(|w, cx| search.update(cx, |v, cx| v.set_value(text, w, cx)));
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(
                owner.read(cx).shell.browser.edit.as_ref().unwrap().filtered,
                expect
            )
        });
    }
    click(cx, "property-row-0");
    let value = cx.update(|_, cx| {
        owner.read(cx).shell.browser.edit.as_ref().unwrap().fields[&0]
            .input
            .clone()
    });
    cx.update(|w, cx| value.update(cx, |v, cx| v.set_value("abc", w, cx)));
    cx.update(|_, cx| owner.update(cx, |s, cx| s.write_properties(output.clone(), cx)));
    cx.run_until_parked();
    assert!(!output.exists());
    assert!(cx.debug_bounds("property-error").is_some());
    click(cx, "property-reset");
    cx.update(|_, cx| assert!(!owner.read(cx).shell.browser.property_changed(cx)));
    cx.update(|w, cx| value.update(cx, |v, cx| v.set_value("42", w, cx)));
    cx.run_until_parked();
    click(cx, "property-close");
    click(cx, "property-keep");
    click(cx, "property-row-1");
    cx.update(|_, cx| {
        owner.update(cx, |s, cx| {
            assert!(s.shell.browser.property_changed(cx));
            s.write_properties(path.clone(), cx);
            assert!(s.failed.is_some());
            s.write_properties(output.clone(), cx)
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = owner.read(cx);
        assert!(s.saved, "{:?}", s.failed);
        assert!(s.shell.browser.edit.is_none());
        assert_eq!(s.shell.browser.selected.as_ref(), Some(&tgi));
    });
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    let f = dbpf::Package::open(&output).unwrap();
    let readback = super::read(&f, tgi).unwrap();
    assert_eq!(readback.get(1).unwrap().scalar(), Some(&Value::UInt32(42)));
    assert_eq!(readback.get(2).unwrap().scalar(), Some(&Value::Bool(true)));
    click(cx, "pkg-edit");
    click(cx, "property-row-0");
    let value = cx.update(|_, cx| {
        owner.read(cx).shell.browser.edit.as_ref().unwrap().fields[&0]
            .input
            .clone()
    });
    cx.update(|w, cx| value.update(cx, |v, cx| v.set_value("13", w, cx)));
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    click(cx, "property-discard");
    cx.update(|_, cx| assert!(owner.read(cx).shell.browser.edit.is_none()));
}

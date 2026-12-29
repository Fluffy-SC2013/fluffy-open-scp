//! The real Notes route, driven exclusively through GPUI's in-memory TestPlatform.
use super::{
    Locale, Page, Palette, ResourceAnnotationInput, Services, Studio, annotation_create,
    apply_controls, service,
};
use gpui::{AppContext, Entity, TestAppContext, VisualTestContext, px};
use std::{path::PathBuf, sync::Arc};

fn notes(app: &mut TestAppContext, count: usize) -> (Entity<Studio>, &mut VisualTestContext) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/notes-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(dir.join("managed")).unwrap();
    let dir = dir.canonicalize().unwrap();
    let store = sc_store::Store::open(dir.join("openscp.db")).unwrap();
    store
        .set_workspace_config(&dir.join("managed").to_string_lossy())
        .unwrap();
    drop(store);
    let svc = Arc::new(
        Services::open(service::Paths {
            local: dir.clone(),
            roaming: dir.clone(),
            resources: dir,
        })
        .unwrap(),
    );
    svc.block_on(async {
        for i in 0..count {
            let other = i + 1 == count;
            annotation_create(
                &svc.state,
                ResourceAnnotationInput {
                    package_path: if i == 0 {
                        "D:/source/one.package"
                    } else {
                        "D:/source/two.package"
                    }
                    .into(),
                    type_id: 1,
                    group_id: 2,
                    instance: 0xabc + i as u32,
                    topic: if other { "Beta" } else { "Alpha" }.into(),
                    title: format!("Title {i}"),
                    content: if i == 0 {
                        "地形\n**terrain**"
                    } else {
                        "第二行"
                    }
                    .into(),
                },
            )
            .await
            .unwrap();
        }
        service::effect_annotations::effect_annotation_create(
            &svc.state,
            sc_store::EffectAnnotationInput {
                type_id: 0x11,
                group_id: 2,
                instance: 0x13,
                tag: "Water".into(),
                note: "Waterfalls".into(),
                source_type_id: Some(9),
                source_group_id: Some(11),
                source_instance: Some(13),
            },
        )
        .await
        .unwrap();
    });
    app.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let mut view = None;
    let (_, cx) = app.add_window_view(|w, cx| {
        let owner = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.services = Some(svc);
            s.shell.compact = true;
            s
        });
        view = Some(owner.clone());
        gpui_component::Root::new(owner, w, cx)
    });
    let view = view.unwrap();
    cx.simulate_resize(gpui::size(px(1290.), px(885.)));
    cx.update(|w, cx| view.update(cx, |s, cx| s.go(Page::Notes, w, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_none(), "{:?}", s.failed);
        assert_eq!(s.shell.desk.notes.len(), count);
    });
    (view, cx)
}
fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).expect(selector);
    assert!(
        bounds.size.width > px(0.) && bounds.size.height > px(0.),
        "{selector} {bounds:?}"
    );
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}
fn search(view: &Entity<Studio>, cx: &mut VisualTestContext, q: &str) {
    cx.update(|w, cx| {
        let input = view.read(cx).shell.desk.annotations.query.clone().unwrap();
        input.update(cx, |v, cx| v.set_value(q.to_owned(), w, cx));
    });
    cx.run_until_parked();
}
#[test]
fn full_group_copy_rail_keyboard_and_reflow() {
    let mut app = TestAppContext::single();
    let (view, cx) = notes(&mut app, 3);
    let side = cx.debug_bounds("notes-side").unwrap();
    let right = cx.debug_bounds("notes-pane").unwrap();
    assert_eq!(side.size.width, px(236.));
    assert_eq!(right.left() - side.right(), px(12.));
    assert_eq!(
        cx.debug_bounds("notes-topic-0").unwrap().size.height,
        px(29.)
    );
    let a = cx.debug_bounds("notes-count-bar-0").unwrap();
    let b = cx.debug_bounds("notes-count-bar-1").unwrap();
    assert!((a.size.width - b.size.width * 2.).abs() <= px(1.));
    click(cx, "notes-topic-0");
    cx.simulate_keystrokes("end");
    cx.update(|_, cx| assert_eq!(view.read(cx).shell.desk.annotations.selected(), Some(1)));
    cx.simulate_keystrokes("home");
    cx.update(|_, cx| assert_eq!(view.read(cx).shell.desk.annotations.selected(), Some(0)));
    search(&view, cx, "TERRAIN");
    click(cx, "copy-topic");
    cx.update(|_, cx| {
        let text = cx.read_from_clipboard().unwrap().text().unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains("Title 0 00000001:00000002:00000abc"));
        let state = &view.read(cx).shell.desk.annotations;
        assert_eq!(state.index[0].total, 3);
        assert!(state.groups()[0].package.is_none());
    });
    click(cx, "note-tgi-0");
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("00000001:00000002:00000abc")
        );
        assert!(view.read(cx).shell.desk.annotations.expanded.is_none());
    });
    click(cx, "note-open-0");
    assert!(cx.debug_bounds("note-body-0").is_some());
    cx.simulate_keystrokes("space");
    cx.update(|_, cx| assert!(view.read(cx).shell.desk.annotations.expanded.is_none()));
    cx.simulate_resize(gpui::size(px(900.), px(700.)));
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            s.language = Locale(true);
            apply_controls(Palette::new(s.language, false), cx);
            cx.notify()
        });
        w.refresh()
    });
    cx.run_until_parked();
    let side = cx.debug_bounds("notes-side").unwrap();
    assert!(side.size.height <= px(266.));
    assert!(cx.debug_bounds("notes-pane").unwrap().top() >= side.bottom());
    search(&view, cx, "not-here");
    assert!(cx.debug_bounds("notes-empty").is_some());
    click(cx, "notes-mode-1");
    search(&view, cx, "");
    assert!(cx.debug_bounds("note-origin-0").is_some());
    click(cx, "copy-topic");
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("Water 00000011:00000002:00000013")
        )
    });
}

#[test]
fn both_kinds_confirm_cancel_delete_and_reload() {
    let mut app = TestAppContext::single();
    let (view, cx) = notes(&mut app, 1);
    for mode in 0..2 {
        if mode == 1 {
            click(cx, "notes-mode-1")
        }
        for answer in ["取消", "删除"] {
            click(cx, "note-open-0");
            click(cx, "remove-note-0");
            assert!(cx.has_pending_prompt());
            cx.simulate_prompt_answer(answer);
            cx.run_until_parked();
            click(cx, "notes-refresh");
            cx.update(|_, cx| {
                let s = view.read(cx);
                assert!(s.failed.is_none(), "{:?}", s.failed);
                assert_eq!(
                    s.shell.desk.annotations.index[mode].total,
                    usize::from(answer == "取消")
                );
            });
        }
    }
    assert!(cx.debug_bounds("notes-empty").is_some());
}

#[test]
fn large_topic_only_mounts_rows_near_the_viewport() {
    let mut app = TestAppContext::single();
    let (view, cx) = notes(&mut app, 130);
    assert!(cx.debug_bounds("note-open-0").is_some());
    assert!(cx.debug_bounds("note-open-120").is_none());
    click(cx, "note-open-0");
    assert!(cx.debug_bounds("note-body-0").is_some());
    search(&view, cx, "00000abc");
    click(cx, "note-tgi-0");
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("00000001:00000002:00000abc")
        )
    });
}

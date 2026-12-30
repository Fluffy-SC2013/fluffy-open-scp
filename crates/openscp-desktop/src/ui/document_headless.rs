//! No platform windows. Exercise the same entities, events and service calls
//! as the Documents route against an isolated managed workspace.
use super::{
    Documents, Locale, Operation, Page, Palette, Services, Studio, apply_controls, service,
};
use gpui::{AppContext, Entity, TestAppContext, VisualTestContext, px};
use std::{path::PathBuf, sync::Arc};

fn workspace(app: &mut TestAppContext) -> (PathBuf, Entity<Studio>, &mut VisualTestContext) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/document-tests")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let root = dir.join("managed");
    std::fs::create_dir_all(root.join("notes")).unwrap();
    std::fs::create_dir_all(root.join("books")).unwrap();
    std::fs::write(
        root.join("notes/first.md"),
        "标题🌳\n\n```js\nconst val = 18\nconsole.log('hellow world', val)\n```\n",
    )
    .unwrap();
    std::fs::write(root.join("second.md"), "第二篇").unwrap();
    let store = sc_store::Store::open(dir.join("openscp.db")).unwrap();
    store.set_workspace_config(&root.to_string_lossy()).unwrap();
    drop(store);
    let service = Arc::new(
        Services::open(service::Paths {
            local: dir.clone(),
            roaming: dir.clone(),
            resources: dir,
        })
        .unwrap(),
    );
    app.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let mut handle = None;
    let (_, cx) = app.add_window_view(|w, cx| {
        let view = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.services = Some(service);
            s.shell.compact = true;
            s
        });
        handle = Some(view.clone());
        gpui_component::Root::new(view, w, cx)
    });
    let view = handle.unwrap();
    cx.simulate_resize(gpui::size(px(1350.), px(940.)));
    cx.update(|w, cx| view.update(cx, |s, cx| s.go(Page::Docs, w, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_none(), "{:?}", s.failed);
        assert_eq!(s.shell.desk.docs.len(), 4);
    });
    (root, view, cx)
}
fn click(cx: &mut VisualTestContext, key: &'static str) {
    let bounds = cx.debug_bounds(key).expect(key);
    assert!(
        bounds.size.width > px(0.) && bounds.size.height > px(0.),
        "{key}: {bounds:?}"
    );
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}

fn check_reader(cx: &mut VisualTestContext) {
    let area = cx.debug_bounds("doc-preview").unwrap();
    let column = cx.debug_bounds("markdown-column").unwrap();
    let body = cx.debug_bounds("markdown-body").unwrap();
    assert!(area.size.height > px(100.), "{area:?}");
    assert_eq!(column.size.width, area.size.width.min(px(880.)));
    assert!((column.center().x - area.center().x).abs() <= px(1.));
    assert_eq!(body.left(), column.left() + px(16.));
    assert_eq!(body.right(), column.right() - px(16.));
    assert!(body.size.height > px(22.), "{body:?}");
}

#[test]
fn knowledge_uses_document_reader_in_both_locales_and_keeps_id_copy() {
    let mut app = TestAppContext::single();
    let (_, view, cx) = workspace(&mut app);
    for (english, width) in [(false, 1500.), (true, 760.)] {
        cx.simulate_resize(gpui::size(px(width), px(940.)));
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                s.language = Locale(english);
                apply_controls(Palette::new(s.language, !english), cx);
                cx.notify();
            })
        });
        for page in [Page::Knowledge, Page::Rendering, Page::Engine] {
            cx.update(|w, cx| view.update(cx, |s, cx| s.go(page, w, cx)));
            cx.run_until_parked();
            check_reader(cx);
            if page == Page::Knowledge {
                let table = cx.debug_bounds("type-table").unwrap();
                assert_eq!(
                    table.size.width,
                    cx.debug_bounds("markdown-body").unwrap().size.width
                );
                cx.update(|_, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()))
                });
                click(cx, "type-id-2");
                cx.update(|_, cx| {
                    assert_eq!(
                        cx.read_from_clipboard().unwrap().text().as_deref(),
                        Some("0x00B1B104")
                    );
                });
            }
        }
    }
}

#[test]
fn preview_copy_collapse_and_language_change() {
    let mut app = TestAppContext::single();
    let (_, view, cx) = workspace(&mut app);
    let row = cx.debug_bounds("doc-entry-notes/first.md").unwrap();
    assert_eq!(row.size.height, px(28.));
    assert_eq!(row.size.width, px(259.));
    click(cx, "doc-entry-notes/first.md");
    click(cx, "preview-tab");
    check_reader(cx);
    let area = cx.debug_bounds("doc-preview").expect("document preview");
    let code = cx.debug_bounds("doc-code-1").unwrap();
    assert!(code.left() >= area.left() && code.right() <= area.right());
    assert!(
        code.size.width <= px(848.) && code.size.width > px(820.),
        "{code:?}"
    );
    click(cx, "doc-copy-1");
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("const val = 18\nconsole.log('hellow world', val)")
        );
    });
    let block = "doc-block-1";
    let expanded = cx.debug_bounds(block).unwrap().size.height;
    click(cx, "doc-light-1-0");
    let collapsed = cx.debug_bounds(block).unwrap().size.height;
    assert!(
        collapsed < expanded && collapsed <= px(50.),
        "{collapsed:?} vs {expanded:?}"
    );
    click(cx, "doc-light-1-2");
    assert_eq!(cx.debug_bounds(block).unwrap().size.height, expanded);
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.language = Locale(true);
            apply_controls(Palette::new(s.language, false), cx);
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, "edit-tab");
    assert!(cx.debug_bounds("doc-op-**").is_some());
    assert_eq!(cx.debug_bounds("doc-entry-notes/first.md").unwrap(), row);
}

fn action(
    cx: &mut VisualTestContext,
    view: &Entity<Studio>,
    op: Operation,
    path: &str,
    value: &str,
) {
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            s.shell.desk.tabs.selected = path.to_owned();
            s.begin_document(op, w, cx);
        })
    });
    cx.run_until_parked();
    let dialog = cx.debug_bounds("doc-dialog").expect("dialog");
    assert_eq!(dialog.size.width, px(400.));
    if op == Operation::Move {
        click(cx, "doc-target");
        assert_eq!(value, "books");
        click(cx, "target-books");
        cx.update(|_, cx| assert!(!view.read(cx).shell.desk.tabs.targets_open));
    } else {
        cx.update(|w, cx| {
            view.update(cx, |s, cx| {
                s.shell
                    .name
                    .update(cx, |v, cx| v.set_value(value.to_owned(), w, cx));
            })
        });
    }
    click(cx, "doc-confirm");
}

#[test]
fn tree_dialogs_save_restore_and_rebase_unsaved_buffers() {
    let mut app = TestAppContext::single();
    let (root, view, cx) = workspace(&mut app);
    click(cx, "doc-entry-notes/first.md");
    action(cx, &view, Operation::Folder, "notes", "子目录");
    assert!(root.join("notes/子目录").is_dir());
    action(cx, &view, Operation::File, "notes/子目录", "第三篇");
    assert!(root.join("notes/子目录/第三篇.md").is_file());
    click(cx, "doc-op-**");
    cx.update(|_, cx| {
        let d = &view.read(cx).shell.desk;
        assert_eq!(
            d.tabs.current().unwrap().input.read(cx).value().as_str(),
            "**加粗文字**"
        );
    });
    click(cx, "doc-tab-0");
    click(cx, "doc-tab-1");
    cx.update(|w, cx| {
        use gpui::{EntityInputHandler, Focusable};
        let input = view
            .read(cx)
            .shell
            .desk
            .tabs
            .current()
            .unwrap()
            .input
            .clone();
        input.update(cx, |s, cx| {
            assert!(s.focus_handle(cx).is_focused(w), "editor focus lost");
            assert_eq!(s.selected_text_range(false, w, cx).unwrap().range, 2..6);
        });
    });
    cx.simulate_input("文档🌲");
    cx.run_until_parked();
    action(cx, &view, Operation::Rename, "notes/子目录", "新目录");
    action(cx, &view, Operation::Move, "notes/新目录", "books");
    let dest = "books/新目录/第三篇.md";
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_none(), "{:?}", s.failed);
        let d = &s.shell.desk;
        assert_eq!(d.tabs.active, dest);
        assert!(d.documents_changed(cx));
        assert_eq!(
            d.tabs.current().unwrap().input.read(cx).value().as_str(),
            "**文档🌲**"
        );
    });
    assert_eq!(std::fs::read_to_string(root.join(dest)).unwrap(), "");
    click(cx, "doc-save");
    assert_eq!(
        std::fs::read_to_string(root.join(dest)).unwrap(),
        "**文档🌲**"
    );
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            assert!(!s.shell.desk.documents_changed(cx));
            s.shell.desk.tabs = Documents::default();
            s.shell.buffer = None;
            s.refresh(cx)
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let d = &view.read(cx).shell.desk;
        assert_eq!(d.tabs.tabs.len(), 2);
        assert_eq!(d.tabs.active, dest);
        assert_eq!(
            d.tabs.current().unwrap().input.read(cx).value().as_str(),
            "**文档🌲**"
        );
    });
    action(cx, &view, Operation::File, "", "second.md");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.document_dialog_open());
        assert!(s.failed.is_some());
    });
    assert_eq!(
        std::fs::read_to_string(root.join("second.md")).unwrap(),
        "第二篇"
    );
}

#[test]
fn right_click_blank_folder_file_and_cancel() {
    use gpui::MouseButton;
    let mut app = TestAppContext::single();
    let (_, view, cx) = workspace(&mut app);
    for (target, shortcut, action, path) in [
        ("doc-tree-empty", "down enter", Operation::Folder, ""),
        ("doc-entry-notes", "down enter", Operation::File, "notes"),
        (
            "doc-entry-second.md",
            "down down enter",
            Operation::Rename,
            "second.md",
        ),
    ] {
        let spot = cx.debug_bounds(target).unwrap().center();
        cx.simulate_mouse_down(spot, MouseButton::Right, Default::default());
        cx.simulate_mouse_up(spot, MouseButton::Right, Default::default());
        cx.run_until_parked();
        cx.simulate_keystrokes(shortcut);
        cx.run_until_parked();
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert_eq!(s.shell.desk.tabs.action, Some(action), "{target}");
            assert_eq!(s.shell.desk.tabs.selected, path);
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|_, cx| assert!(!view.read(cx).document_dialog_open()));
    }
}

#[test]
fn keyboard_undo_and_revision_conflict_keep_user_changes() {
    let mut app = TestAppContext::single();
    let (root, view, cx) = workspace(&mut app);
    click(cx, "doc-entry-second.md");
    click(cx, "doc-op-##");
    cx.simulate_keystrokes("ctrl-z");
    cx.run_until_parked();
    let input = cx.update(|_, cx| {
        view.read(cx)
            .shell
            .desk
            .tabs
            .current()
            .unwrap()
            .input
            .clone()
    });
    cx.update(|_, cx| assert_eq!(input.read(cx).value().as_str(), "第二篇"));
    cx.simulate_keystrokes("ctrl-a ctrl-b");
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(input.read(cx).value().as_str(), "**第二篇**"));
    let file = root.join("second.md");
    std::fs::write(&file, "外部版本").unwrap();
    cx.simulate_keystrokes("ctrl-s");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(
            s.shell.desk.tabs.tabs[0].error.is_some(),
            "save must catch external edits"
        );
        assert!(s.shell.desk.documents_changed(cx));
        assert_eq!(input.read(cx).value().as_str(), "**第二篇**");
    });
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "外部版本");
}

#[test]
fn read_errors_stay_on_their_tab_and_legacy_sync_keeps_the_source() {
    let mut app = TestAppContext::single();
    let (root, view, cx) = workspace(&mut app);
    let path = root.join("second.md");
    std::fs::rename(&path, root.join("renamed.md")).unwrap();
    click(cx, "doc-entry-second.md");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.shell.desk.tabs.tabs[0].error.is_some());
        assert!(s.failed.is_none());
    });
    click(cx, "doc-entry-notes/first.md");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.shell.desk.tabs.tabs[1].error.is_none());
        assert_eq!(s.shell.desk.tabs.active, "notes/first.md");
    });
    let tab = cx.debug_bounds("doc-tab-0").unwrap().center();
    cx.simulate_mouse_down(tab, gpui::MouseButton::Middle, Default::default());
    cx.simulate_mouse_up(tab, gpui::MouseButton::Middle, Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).shell.desk.tabs.tabs.len(), 1));
    assert!(!path.exists());
    click(cx, "docs-sync");
    let inner = cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_none(), "{:?}", s.failed);
        assert!(s.shell.desk.tabs.tabs.is_empty());
        PathBuf::from(s.shell.desk.workspace.as_ref().unwrap())
    });
    assert_ne!(inner, root);
    assert_eq!(
        std::fs::read_to_string(inner.join("renamed.md")).unwrap(),
        "第二篇"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("renamed.md")).unwrap(),
        "第二篇"
    );
}

#[test]
fn close_dirty_document_confirm_or_cancel_in_both_locales() {
    let mut app = TestAppContext::single();
    let (root, view, cx) = workspace(&mut app);
    for (en, keep, discard) in [
        (false, "继续编辑", "放弃修改"),
        (true, "Keep editing", "Discard"),
    ] {
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                s.language = Locale(en);
                apply_controls(Palette::new(s.language, !en), cx);
                cx.notify();
            })
        });
        cx.run_until_parked();
        click(cx, "doc-entry-second.md");
        click(cx, "doc-op-**");
        for (answer, stays) in [(keep, true), (discard, false)] {
            let tab = cx.debug_bounds("doc-tab-0").unwrap().center();
            cx.simulate_mouse_down(tab, gpui::MouseButton::Middle, Default::default());
            cx.simulate_mouse_up(tab, gpui::MouseButton::Middle, Default::default());
            cx.run_until_parked();
            assert!(cx.has_pending_prompt());
            cx.simulate_prompt_answer(answer);
            cx.run_until_parked();
            cx.update(|_, cx| {
                let d = &view.read(cx).shell.desk;
                assert_eq!(d.documents_changed(cx), stays);
                assert_eq!(d.tabs.current().is_some(), stays);
            });
        }
        assert_eq!(
            std::fs::read_to_string(root.join("second.md")).unwrap(),
            "第二篇"
        );
    }
}

#[test]
fn rendering_guide_reflows_without_overlapping_rows() {
    let mut app = TestAppContext::single();
    let (_, view, cx) = workspace(&mut app);
    cx.update(|w, cx| view.update(cx, |s, cx| s.go(Page::Rendering, w, cx)));
    let mut heights = Vec::new();
    for width in [1450., 650., 380., 1000.] {
        cx.simulate_resize(gpui::size(px(width), px(960.)));
        cx.run_until_parked();
        check_reader(cx);
        let body = cx.debug_bounds("markdown-body").unwrap();
        heights.push(body.size.height);
        let bounds = [
            "md-block-0",
            "md-block-1",
            "md-block-2",
            "md-block-3",
            "md-block-4",
            "md-block-5",
            "md-block-6",
            "md-block-7",
            "md-block-8",
            "md-block-9",
            "md-block-10",
            "md-block-11",
            "md-block-12",
            "md-block-13",
            "md-block-14",
            "md-block-15",
            "md-block-16",
            "md-block-17",
            "md-block-18",
            "md-block-19",
            "md-block-20",
            "md-block-21",
            "md-block-22",
            "md-block-23",
            "md-block-24",
        ]
        .map(|key| cx.debug_bounds(key).expect(key));
        let block = |i: usize| bounds[i];
        // The six material slots, both facade layers, the interior and the lot
        // section all have to fit before the reference at the bottom.
        let mut bottom = body.top() - px(12.);
        for index in [0, 1, 2, 3, 4, 11, 12, 16, 17, 18, 19, 23] {
            let b = block(index);
            assert!(
                b.top() >= bottom + px(11.9),
                "{index}: {b:?} after {bottom:?}"
            );
            assert!(b.size.height >= px(22.), "{index}: {b:?}");
            assert_eq!(b.size.width, body.size.width);
            bottom = b.bottom();
        }
        assert!(bottom <= body.bottom() + px(0.1));
        for (list, keys) in [
            (
                4,
                &[
                    "md-item-4-0",
                    "md-item-4-1",
                    "md-item-4-2",
                    "md-item-4-3",
                    "md-item-4-4",
                    "md-item-4-5",
                ][..],
            ),
            (12, &["md-item-12-0", "md-item-12-1", "md-item-12-2"][..]),
            (19, &["md-item-19-0", "md-item-19-1", "md-item-19-2"][..]),
        ] {
            let mut next = block(list).top();
            for (j, key) in keys.iter().enumerate() {
                let item = cx.debug_bounds(key).expect(key);
                let text = block(list + 1 + j);
                assert!(item.top() >= next && item.bottom() <= block(list).bottom());
                assert!(text.left() > item.left() && text.right() <= item.right());
                assert!(text.size.height >= px(23.) && text.bottom() <= item.bottom());
                next = text.bottom() + px(5.9);
            }
        }
        assert!(block(24).bottom() < block(23).bottom());
    }
    assert!(
        heights[2] > heights[1] && heights[1] >= heights[0],
        "{heights:?}"
    );
    assert_eq!(heights[3], heights[0]);
}

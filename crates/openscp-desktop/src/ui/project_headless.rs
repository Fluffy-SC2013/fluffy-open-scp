//! Real project services, GPUI hit testing and an isolated project directory.
use super::{
    Arc, GameDirectoryRequest, Locale, Page, Palette, PathBuf, Services, Studio, TASKS,
    apply_controls, service, settings_set_game_directory, task_text,
};
use gpui::{AppContext, TestAppContext, VisualTestContext, px, size};
use std::fs;
fn click(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("Missing control {id}"));
    assert!(
        bounds.size.width > px(0.) && bounds.size.height > px(0.),
        "{id}: {bounds:?}"
    );
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked()
}
const OPTIONS: [&str; 7] = [
    "task-picker-0",
    "task-picker-1",
    "task-picker-2",
    "task-picker-3",
    "task-picker-4",
    "task-picker-5",
    "task-picker-6",
];
fn exercise(index: usize) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/gpui-mod-studio-20261230")
        .join(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(dir.join("workspace")).unwrap();
    let dir = dir.canonicalize().unwrap();
    let store = sc_store::Store::open(dir.join("openscp.db")).unwrap();
    store
        .set_workspace_config(&dir.join("workspace").to_string_lossy())
        .unwrap();
    drop(store);
    let svc = Services::open(service::Paths {
        local: dir.clone(),
        resources: dir.clone(),
        roaming: dir.clone(),
    })
    .unwrap();
    // Exercise the empty map onboarding without automatically indexing the
    // whole installation. The real project + sources run in map_studio_tests.
    if TASKS[index] != "map"
        && let Some(path) = std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").map(PathBuf::from)
    {
        svc.block_on(settings_set_game_directory(
            &svc.state,
            GameDirectoryRequest {
                path: path.parent().unwrap().display().to_string(),
            },
        ))
        .unwrap();
    }
    let mut app = TestAppContext::single();
    app.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx)
    });
    let mut handle = None;
    let (_, cx) = app.add_window_view(|w, cx| {
        let studio = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.compact = true;
            s.shell.services = Some(Arc::new(svc));
            s
        });
        handle = Some(studio.clone());
        gpui_component::Root::new(studio, w, cx)
    });
    let view = handle.unwrap();
    let kind = TASKS[index];
    cx.simulate_resize(size(px(1360.), px(1000.)));
    cx.update(|w, cx| view.update(cx, |s, cx| s.go(Page::Projects, w, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("studio-library").is_some());
    if kind == "camera" {
        click(cx, "project-groups");
        let b = cx.debug_bounds("group-manager-sheet").unwrap();
        assert_eq!(b.size.width, px(360.));
        assert_eq!(b.right(), px(1360.));
        assert!(cx.debug_bounds("group-empty").is_some());
        click(cx, "group-create-input");
        cx.simulate_input("Transit");
        cx.run_until_parked();
        click(cx, "group-submit");
        cx.update(|_, cx| assert_eq!(view.read(cx).shell.desk.groups[0].name, "Transit"));
        click(cx, "group-rename-0");
        click(cx, "group-cancel");
        click(cx, "group-rename-0");
        click(cx, "group-rename-input");
        cx.simulate_keystrokes("ctrl-a");
        cx.simulate_input("Roads");
        cx.run_until_parked();
        click(cx, "group-apply");
        cx.update(|_, cx| assert_eq!(view.read(cx).shell.desk.groups[0].name, "Roads"));
        click(cx, "group-remove-0");
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("取消");
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).shell.desk.groups.len(), 1));
        click(cx, "group-remove-0");
        cx.simulate_prompt_answer("删除");
        cx.run_until_parked();
        cx.update(|_, cx| assert!(view.read(cx).shell.desk.groups.is_empty()));
        click(cx, "group-finish");
        cx.update(|_, cx| assert!(!view.read(cx).project_dialog_open()));
    }
    click(cx, "create-project");
    let sheet = cx.debug_bounds("project-form-sheet").unwrap();
    assert_eq!(sheet.size.width, px(360.));
    assert_eq!(sheet.right(), px(1360.));
    click(cx, "submit-project");
    click(cx, "task-picker");
    for i in 0..=6 {
        let item = cx.debug_bounds(OPTIONS[i]).unwrap();
        assert!(
            item.left() >= sheet.left() && item.right() <= sheet.right(),
            "{item:?}"
        );
    }
    assert!(cx.debug_bounds("task-picker-7").is_none());
    if index == 0 {
        cx.simulate_resize(size(px(960.), px(600.)));
        cx.run_until_parked();
        let last = cx.debug_bounds(OPTIONS[6]).unwrap();
        assert!(
            last.bottom() <= px(600.) && last.right() <= px(960.),
            "{last:?}"
        );
        cx.simulate_keystrokes("end enter");
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).shell.project.task, Some("road")));
        cx.simulate_resize(size(px(1360.), px(1000.)));
        cx.run_until_parked();
        click(cx, "task-picker");
    }
    click(cx, OPTIONS[index + 1]);
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            assert_eq!(s.shell.project.task, Some(kind));
            assert_ne!(
                task_text(kind, Locale(false)).0,
                task_text(kind, Locale(true)).0
            );
            s.change_language(cx);
            s.shell.target.update(cx, |state, cx| {
                state.set_value(format!("Studio {kind}"), w, cx)
            });
            s.shell
                .author
                .update(cx, |state, cx| state.set_value("Studio", w, cx));
            s.shell.description.update(cx, |state, cx| {
                state.set_value("保存项目\nNative desktop", w, cx)
            });
        })
    });
    cx.run_until_parked();
    click(cx, "submit-project");
    let manifest = cx.update(|_, cx| {
        let s = view.read(cx);
        assert_eq!(s.shell.page, Page::Files, "{kind} {:?}", s.failed);
        assert_eq!(s.shell.project.kind_name, kind);
        assert!(!s.shell.project.evidence.checks.is_empty());
        let root = PathBuf::from(
            s.shell
                .project
                .selected
                .as_ref()
                .unwrap()
                .folder_path
                .as_ref()
                .unwrap(),
        )
        .canonicalize()
        .unwrap();
        assert!(root.starts_with(&dir));
        root.join("package.json")
    });
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    assert_eq!(json["mod_type"], kind);
    assert_eq!(json["author"], "Studio");
    assert_eq!(
        cx.debug_bounds("repo-capture").is_some(),
        matches!(kind, "map" | "map_resources" | "assets")
    );
    if matches!(kind, "map" | "map_resources" | "assets") {
        click(cx, "repo-capture");
        click(cx, "capture-metric-picker");
        cx.simulate_keystrokes("escape");
        cx.update(|_, cx| assert!(view.read(cx).shell.analysis.picker.is_none()));
        click(cx, "capture-metric-picker");
        click(cx, "capture-filter-1");
        cx.update(|_, cx| {
            assert_eq!(
                view.read(cx).shell.analysis.metric,
                if kind == "assets" { "vehicles" } else { "coal" }
            )
        });
        click(cx, "capture-metric-picker");
        click(cx, "capture-filter-0");
    }
    click(cx, "repo-code");
    let bounds = cx
        .debug_bounds("project-file-list")
        .expect("Source files must be visible");
    assert!(bounds.size.height >= px(32.));
    let row = cx
        .debug_bounds("project-manifest-entry")
        .expect("package.json entry");
    assert!(row.size.width > px(120.) && row.size.height >= px(30.));
    click(cx, "project-manifest-entry");
    if kind == "assets" {
        // Exercise each previously special-cased source type, including the
        // asset scene that used to open a second top-level tab.
        let entries = cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                let entries = std::mem::take(&mut s.shell.project.entries);
                for path in [
                    "asset.lot.json",
                    "file.rw4",
                    "file.png",
                    "file.package",
                    "result.json",
                ] {
                    let mut entry = entries.iter().find(|e| e.kind == "file").unwrap().clone();
                    entry.name = path.into();
                    entry.relative_path = path.into();
                    s.shell.project.entries.push(entry);
                }
                cx.notify();
                entries
            })
        });
        cx.run_until_parked();
        for id in [
            "project-file-0",
            "project-file-1",
            "project-file-2",
            "project-file-3",
            "project-file-4",
        ] {
            click(cx, id);
            assert!(cx.debug_bounds("project-file-list").is_some());
            // GPUI 0.2.2 retains old debug bounds when reusing a frame.
            // Inspect the current state after clicking each source file.
            cx.update(|_, cx| {
                let s = view.read(cx);
                assert!(s.shell.project.sheet.is_none(), "{:?}", s.failed);
                assert_eq!(s.shell.page, Page::Files);
                assert!(!s.busy);
            });
        }
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                s.shell.project.entries = entries;
                cx.notify();
            })
        });
        cx.run_until_parked();
    }
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert_eq!(s.shell.page, Page::Files);
        assert!(s.shell.buffer.is_none());
        assert!(!s.shell.tabs.contains(&Page::Editor));
        assert!(s.editor.is_none() && !s.busy);
        assert_eq!(
            s.shell
                .tabs
                .iter()
                .filter(|&&page| s.is_project_detail(page))
                .count(),
            1
        );
    });
    if kind == "camera" {
        let readme = manifest.with_file_name("README.md");
        if !readme.exists() {
            check_readme_layout(cx);
            click(cx, "add-readme");
            assert!(cx.debug_bounds("studio-source-sheet").is_some());
            cx.simulate_resize(size(px(1360.), px(1000.)));
            cx.run_until_parked();
            let save = cx.debug_bounds("studio-source-save").unwrap();
            assert!(
                save.bottom() <= px(1000.) && save.right() <= px(1360.),
                "{save:?}"
            );
            click(cx, "studio-source-save");
            cx.update(|_, cx| {
                let s = view.read(cx);
                assert!(
                    s.failed.is_none() && !s.source_sheet_open(),
                    "{save:?}, busy={}, error={:?}",
                    s.shell.working,
                    s.failed
                );
            });
            assert!(cx.debug_bounds("project-file-list").is_some());
            // GPUI 0.2.2 retains old debug bounds after a drawer closes.
            cx.update(|_, cx| assert!(view.read(cx).shell.project.sheet.is_none()));
            assert!(
                fs::read_to_string(readme)
                    .unwrap()
                    .contains("Studio camera")
            );
        }
    }
    click(cx, "repo-develop");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_none(), "{kind}: {:?}", s.failed);
        assert_eq!(
            s.shell.page,
            if kind == "camera" {
                Page::Camera
            } else {
                Page::Develop
            }
        );
    });
    if kind == "assets" {
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                let count = s.shell.tabs.len();
                s.navigate(Page::Editor, cx);
                assert!(s.repo_active());
                assert_eq!(s.shell.tabs.len(), count);
                assert_eq!(
                    s.route_title(Page::Editor, s.language),
                    s.route_title(Page::Files, s.language)
                );
                s.navigate(Page::Develop, cx);
                assert!(!s.shell.tabs.contains(&Page::Editor));
            })
        });
        cx.run_until_parked();
    }
    click(cx, "repo-actions");
    assert!(cx.debug_bounds("build-saved-project").is_some());
    click(cx, "repo-settings");
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_none(), "{kind} settings: {:?}", s.failed);
    });
    click(cx, "repo-overview");
    click(cx, "repo-back");
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            assert_eq!(s.shell.page, Page::Projects);
            assert_eq!(s.shell.desk.projects.len(), 1);
            s.change_language(cx);
            s.choose_project(s.shell.desk.projects[0].clone(), cx);
            s.focus.focus(w);
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).shell.project.kind_name, kind));
    if kind == "camera" {
        fs::write(&manifest, "{").unwrap();
        click(cx, "repo-actions");
        click(cx, "build-saved-project");
        cx.update(|_, cx| {
            let s = view.read(cx);
            let job = &s.shell.project.jobs[0];
            assert!(matches!(job.status, super::BuildJobStatus::Failed));
            assert!(job.error.is_some());
            assert!(
                job.events
                    .iter()
                    .any(|ev| matches!(ev.kind, super::StageEventKind::Failed))
            );
        });
        // Preflight failures select their recorded phase. A run and its
        // optional raw step log may be collapsed independently.
        assert!(cx.debug_bounds("studio-job-detail-0").is_some());
        click(cx, "studio-job-0");
        cx.update(|_, cx| assert!(view.read(cx).shell.project.actions.selected.is_none()));
        click(cx, "studio-job-0");
        cx.update(|_, cx| {
            let project = &view.read(cx).shell.project;
            assert_eq!(project.actions.selected.as_ref(), Some(&project.jobs[0].id));
        });
        click(cx, "studio-step-0");
        cx.update(|_, cx| assert!(view.read(cx).shell.project.actions.stage.is_some()));
        click(cx, "studio-step-0");
        cx.update(|_, cx| assert!(view.read(cx).shell.project.actions.stage.is_none()));
        // Keep the simulated job in memory and export only to the isolated test workspace.
        let failed = cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                let job = &mut s.shell.project.jobs[0];
                let failed = job.clone();
                job.status = super::BuildJobStatus::Finished;
                job.error = None;
                job.result =
                    Some(serde_json::json!({"requiresPanelRuntime":true,"resourceCount":1}));
                cx.notify();
                failed
            })
        });
        cx.simulate_resize(size(px(1500.), px(1800.)));
        cx.run_until_parked();
        click(cx, "job-panel-runtime");
        assert!(cx.debug_bounds("path-panel").is_some());
        let choose = |cx: &mut VisualTestContext, path: &std::path::Path| {
            cx.update(|w, cx| {
                view.update(cx, |_, cx| {
                    crate::ui::path_dialog::test_address(path, w, cx)
                })
            });
            cx.run_until_parked();
            click(cx, "path-go");
            click(cx, "path-confirm");
        };
        choose(cx, &dir);
        cx.update(|_, cx| assert!(crate::ui::path_dialog::active(cx)));
        click(cx, "path-cancel");
        cx.update(|_, cx| assert!(!crate::ui::path_dialog::active(cx)));

        let output = dir.join(service::asset_build_m1::panel::SHARED_RUNTIME_NAME);
        click(cx, "job-panel-runtime");
        choose(cx, &dir);
        choose(cx, &dir);
        assert!(!output.exists());
        assert!(cx.debug_bounds("panel-runtime-failure").is_some());
        if let Some(source) = std::env::var_os("OPENSCP_STUDIO_PANEL_FIXTURE").map(PathBuf::from) {
            click(cx, "job-panel-runtime");
            choose(cx, &source);
            choose(cx, &dir);
            assert!(output.metadata().unwrap().len() > 0);
            assert!(cx.debug_bounds("panel-runtime-path").is_some());
        }
        // A superseded result can still name a path reused by the new build.
        // Check hidden selectors first, as TestPlatform retains old bounds.
        let history = |cx: &mut VisualTestContext, status, path: &str| {
            cx.update(|_, cx| {
                view.update(cx, |s, cx| {
                    let mut previous = s.shell.project.jobs[0].clone();
                    previous.result = Some(serde_json::json!({"path":".build/out.package"}));
                    let mut latest = previous.clone();
                    latest.id = "next".into();
                    latest.submitted_at_ms += 1;
                    latest.status = status;
                    latest.result = Some(serde_json::json!({"distribution":{"path":path}}));
                    s.shell.project.jobs = vec![previous, latest];
                    cx.notify()
                })
            });
            cx.run_until_parked();
            assert!(cx.debug_bounds("studio-artifact-0").is_none());
        };
        use super::BuildJobStatus as Status;
        for status in [Status::Queued, Status::Running, Status::Failed] {
            history(cx, status, ".build/out.package");
            assert!(cx.debug_bounds("studio-artifact-1").is_none());
        }
        history(cx, Status::Finished, "");
        assert!(cx.debug_bounds("studio-artifact-1").is_none());
        history(cx, Status::Finished, ".build/out.package");
        assert!(cx.debug_bounds("studio-artifact-1").is_some());
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                s.shell.project.jobs = vec![failed];
                cx.notify()
            })
        });
        cx.run_until_parked();
        click(cx, "studio-job-0");
        cx.update(|_, cx| assert!(view.read(cx).shell.project.actions.selected.is_none()));
        click(cx, "repo-back");
        assert!(cx.debug_bounds("studio-build").is_some());
        cx.update(|_, cx| {
            assert!(matches!(
                view.read(cx).shell.project.catalog.jobs[0].status,
                super::BuildJobStatus::Failed
            ))
        });
    }
}
#[test]
fn studio_entry_assets() {
    exercise(0)
}
#[test]
fn studio_entry_filters() {
    exercise(1)
}
#[test]
fn studio_entry_camera() {
    exercise(2)
}
#[test]
fn studio_entry_map() {
    exercise(3)
}
#[test]
fn studio_entry_map_resources() {
    exercise(4)
}
#[test]
fn studio_entry_road() {
    exercise(5)
}

fn check_readme_layout(cx: &mut VisualTestContext) {
    for (width, height) in [(1360., 1000.), (960., 600.)] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        let card = cx.debug_bounds("readme-empty-card").unwrap();
        let header = cx.debug_bounds("readme-header").unwrap();
        let hint = cx.debug_bounds("readme-hint").unwrap();
        let button = cx.debug_bounds("add-readme").unwrap();
        assert_eq!(header.size.height, px(38.));
        for item in [hint, button] {
            assert!((item.center().x - card.center().x).abs() <= px(1.));
        }
        let center = (hint.top() + button.bottom()) / 2.;
        let body_center = (header.bottom() + card.bottom()) / 2.;
        assert!(
            (center - body_center).abs() <= px(1.),
            "{card:?} {hint:?} {button:?}"
        );
        assert!(hint.top() >= header.bottom() && hint.bottom() < button.top());
        assert!(
            button.bottom() <= card.bottom().min(px(height)),
            "{button:?}"
        );
    }
}

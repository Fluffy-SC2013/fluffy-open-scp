//! Real projects on TestPlatform, using an isolated Store. No system UI,
//! deployment or game process is involved.
use super::{
    Arc, BuildJobStatus, GameDirectoryRequest, Gpu, Lens, Locale, ModProjectCreateRequest,
    ModProjectView, Palette, PathBuf, Renderer, Services, Source, Studio, View, apply_controls,
    mod_project_create, service, settings_set_game_directory,
};
use gpui::{AppContext, TestAppContext, VisualTestContext, px, size};
use serde_json::json;
use std::{
    fs,
    time::{Duration, Instant},
};

fn open(kind: &str) -> (Arc<Services>, ModProjectView, PathBuf) {
    let data = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let data = data.parent().unwrap().to_owned();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/gpui-studio-effects-20261230")
        .join(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(root.join("workspace")).unwrap();
    let root = root.canonicalize().unwrap();
    let store = sc_store::Store::open(root.join("openscp.db")).unwrap();
    store
        .set_workspace_config(&root.join("workspace").to_string_lossy())
        .unwrap();
    drop(store);
    let app = Services::open(service::Paths {
        local: root.clone(),
        roaming: root.clone(),
        resources: root.clone(),
    })
    .unwrap();
    app.block_on(settings_set_game_directory(
        &app.state,
        GameDirectoryRequest {
            path: data.display().to_string(),
        },
    ))
    .unwrap();
    let project = app
        .block_on(mod_project_create(
            &app.state,
            ModProjectCreateRequest {
                name: format!("Studio {kind}"),
                mod_type: Some(kind.into()),
                author: Some("Test".into()),
                description: Some("Studio".into()),
                group_id: None,
            },
        ))
        .unwrap();
    assert!(
        PathBuf::from(project.folder_path.as_ref().unwrap())
            .canonicalize()
            .unwrap()
            .starts_with(root)
    );
    (Arc::new(app), project, data)
}
// The project heading and action bar consume space above the editor. Keep the
// real 3D preview at its minimum height and reach the strip tools by scrolling.
fn scroll_road(cx: &mut VisualTestContext, down: bool) {
    let rect = cx.debug_bounds("road-editor").unwrap();
    let delta = if down { -1200. } else { 1200. };
    cx.simulate_event(gpui::ScrollWheelEvent {
        position: gpui::point(rect.right() - px(6.), rect.top() + px(20.)),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(delta))),
        ..Default::default()
    });
    cx.run_until_parked();
    let id = if down { "road-library-5" } else { "road-undo" };
    let bounds = cx.debug_bounds(id).unwrap();
    assert!(
        rect.contains(&bounds.center()),
        "{id} {bounds:?} outside editor {rect:?}"
    );
}
fn click(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx.debug_bounds(id).expect(id);
    assert!(
        bounds.size.width > px(0.) && bounds.size.height > px(0.),
        "{id} {bounds:?}"
    );
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked()
}
fn saved_build(app: &Services, root: &str) {
    let result = app.enqueue(root.into(), Some("Studio".into())).unwrap();
    let id = result["jobId"]
        .as_str()
        .or_else(|| result["id"].as_str())
        .unwrap();
    let start = Instant::now();
    loop {
        let job = app
            .queue()
            .list(root)
            .into_iter()
            .find(|j| j.id == id)
            .unwrap();
        match job.status {
            BuildJobStatus::Finished => {
                let result = job.result.unwrap();
                let path = PathBuf::from(result["path"].as_str().unwrap());
                let package = dbpf::Package::open(&path).unwrap();
                assert!(!package.entries().is_empty());
                eprintln!(
                    "{} · {} · {}",
                    path.display(),
                    package.entries().len(),
                    result["sha256"]
                );
                return;
            }
            BuildJobStatus::Failed => panic!("{:?}", job.error),
            _ => {
                assert!(start.elapsed() < Duration::from_secs(180));
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}
fn exercise(kind: &str) {
    let (app, project, _) = open(kind);
    let root = project.folder_path.clone().unwrap();
    let mut platform = TestAppContext::single();
    platform.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let mut handle = None;
    let (_, cx) = platform.add_window_view(|w, cx| {
        let studio = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.compact = true;
            s.shell.services = Some(app.clone());
            s.shell.project.selected = Some(project);
            s.shell.project.kind_name = kind.into();
            s.shell.project.camera = kind == "camera";
            s
        });
        handle = Some(studio.clone());
        gpui_component::Root::new(studio, w, cx)
    });
    let view = handle.unwrap();
    cx.simulate_resize(size(px(1420.), px(1010.)));
    cx.update(|w, cx| view.update(cx, |s, cx| s.develop_project(w, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).failed.is_none(), "{:?}", view.read(cx).failed));
    match kind {
        "camera" => {
            assert!(cx.debug_bounds("camera-stage").is_some());
            click(cx, "camera-chart");
            cx.simulate_keystrokes("up");
            cx.run_until_parked();
            cx.update(|w, cx| {
                view.update(cx, |s, cx| {
                    s.shell.camera.smoke_edit(w, cx);
                    assert!(s.shell.camera.changed(cx));
                    s.save_camera(cx)
                })
            });
        }
        "road" => {
            click(cx, "road-create-0");
            cx.update(|_, cx| {
                assert!(view.read(cx).failed.is_none(), "{:?}", view.read(cx).failed)
            });
            click(cx, "road-edit-0");
            assert!(cx.debug_bounds("road-stage").is_some());
            scroll_road(cx, true);
            click(cx, "road-strip-0");
            click(cx, "road-op-3");
            cx.update(|_, cx| {
                assert_eq!(
                    view.read(cx)
                        .shell
                        .flow
                        .special
                        .as_ref()
                        .unwrap()
                        .form
                        .value["width"],
                    3.1
                )
            });
            scroll_road(cx, false);
            click(cx, "road-undo");
            cx.update(|_, cx| {
                assert_eq!(
                    view.read(cx)
                        .shell
                        .flow
                        .special
                        .as_ref()
                        .unwrap()
                        .form
                        .value["width"],
                    3.
                )
            });
            scroll_road(cx, true);
            let origin = cx.debug_bounds("road-library-5").unwrap().center();
            let drop = cx.debug_bounds("road-drop-0-0").unwrap().center();
            assert!(cx.debug_bounds("road-stage").unwrap().size.height >= px(250.));
            let left = gpui::MouseButton::Left;
            cx.simulate_mouse_down(origin, left, Default::default());
            cx.simulate_mouse_move(
                origin + gpui::point(px(8.), px(0.)),
                left,
                Default::default(),
            );
            cx.simulate_mouse_move(drop, left, Default::default());
            cx.simulate_mouse_up(drop, left, Default::default());
            cx.run_until_parked();
            cx.update(|_, cx| {
                assert_eq!(
                    view.read(cx)
                        .shell
                        .flow
                        .special
                        .as_ref()
                        .unwrap()
                        .form
                        .value["width"],
                    2.
                );
            });
            scroll_road(cx, false);
            click(cx, "road-undo");
            click(cx, "road-menu");
            click(cx, "road-field/unitCost");
            cx.simulate_keystrokes("ctrl-a");
            cx.simulate_input("12.5");
            cx.run_until_parked();
            cx.update(|_, cx| {
                view.update(cx, |s, cx| {
                    assert_eq!(
                        s.shell.flow.special.as_ref().unwrap().form.value["unitCost"],
                        12.5
                    );
                    s.save_flow(cx)
                })
            });
        }
        _ => {
            click(cx, "studio-filter-save");
            cx.update(|_, cx| {
                assert!(view.read(cx).failed.is_none(), "{:?}", view.read(cx).failed)
            });
            click(cx, "studio-filter-add");
            click(cx, "filter-compare");
            cx.simulate_keystrokes("end");
            cx.update(|_, cx| {
                view.update(cx, |s, cx| {
                    s.filter_adjust(0, 0.5, cx);
                    s.save_flow(cx)
                })
            });
        }
    }
    cx.run_until_parked();
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            assert!(s.failed.is_none(), "{:?}", s.failed);
            assert!(!s.shell.flow.changed(cx) && !s.shell.camera.changed(cx));
            s.change_language(cx);
            s.develop_project(w, cx);
        })
    });
    cx.run_until_parked();
    cx.update(|_,cx|{
        let s=view.read(cx);
        assert!(s.failed.is_none(),"{:?}",s.failed);
        if kind=="road" {assert_eq!(s.shell.flow.special.as_ref().unwrap().form.value["unitCost"],12.5);}
        if kind=="picture_filter" {
            let editor=s.shell.flow.filters.as_ref().unwrap();
            assert_eq!(editor.collection.as_ref().unwrap().document["entries"][0]["parameters"]["exposure"],0.5);
            assert!(editor.graded.is_some());
        }
    });
    if kind == "camera" {
        assert!(cx.debug_bounds("camera-stage").is_some());
    }
    saved_build(&app, &root);
}
#[test]
#[ignore = "requires OPENSCP_DESKTOP_GRAPHICS and sibling game packages"]
fn studio_camera_editor_to_dbpf() {
    exercise("camera");
}
#[test]
#[ignore = "requires OPENSCP_DESKTOP_GRAPHICS and sibling game packages"]
fn studio_filter_editor_to_dbpf() {
    exercise("picture_filter");
}
#[test]
#[ignore = "requires OPENSCP_DESKTOP_GRAPHICS and sibling game packages"]
fn studio_road_editor_to_dbpf() {
    exercise("road");
}

#[test]
#[ignore = "requires a GPU, OPENSCP_DESKTOP_GRAPHICS and sibling game packages"]
fn studio_camera_and_road_gpu_readback() {
    let (app, project, data) = open("road");
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let path = data
        .join("SimCity_App.package")
        .to_string_lossy()
        .into_owned();
    let mut station = Renderer::load(
        app.clone(),
        gpu.clone(),
        Source::Station(None, path),
        &mut None,
    )
    .unwrap();
    let mut view = View {
        pitch: 30.,
        yaw: 0.5,
        lens: Some(Lens {
            distance: 80.,
            near: 0.2,
            far: 500.,
            fov: 55.,
            motion: 0.,
            previous_yaw: None,
            focus: [2., 40., 5., 1., 5.],
            auto: None,
        }),
        ..Default::default()
    };
    let paint = |scene: &mut Renderer, v: View| {
        let image = scene.paint(v, [700, 480]).unwrap();
        let pixels = image.as_bytes(0).unwrap();
        assert!(
            pixels
                .chunks_exact(4)
                .filter(|p| *p != &pixels[..4])
                .count()
                > 2500
        );
        image
    };
    let focused = paint(&mut station, view);
    view.lens.as_mut().unwrap().motion = 1.;
    view.lens.as_mut().unwrap().previous_yaw = Some(0.35);
    let motion = paint(&mut station, view);
    assert_ne!(
        focused.as_bytes(0).unwrap() == motion.as_bytes(0).unwrap(),
        true
    );
    let source = Source::Road(
        project.rel_path,
        json!({"recipe":"mediumStreet","future":false,"gamePackage":data.join("SimCity_Game.package"),"streetlights":"original",
        "draft":[{"kind":"walk","width":3.},{"kind":"backward","width":3.2},{"kind":"forward","width":3.2},{"kind":"walk","width":3.}]}),
    );
    let mut road = Renderer::load(app, gpu, source, &mut None).unwrap();
    paint(&mut road, View::default());
}

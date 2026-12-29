//! Render the real desktop routes against a fresh database under project tmp.
//! Only compiled into debug builds with the opt-in shell-smoke feature.
use super::*;
fn isolated() -> Arc<Services> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../tmp/shell-smoke-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let docs = path.join("writing");
    std::fs::create_dir_all(&docs).unwrap();
    let store = sc_store::Store::open(path.join("openscp.db")).unwrap();
    store.set_workspace_config(&docs.to_string_lossy()).unwrap();
    drop(store);
    let app = Services::open(service::Paths {
        local: path.clone(),
        roaming: path.clone(),
        resources: path,
    })
    .unwrap();
    Arc::new(app)
}
impl Studio {
    pub(crate) fn smoke_shell(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.smoke = true;
        self.shell.services = Some(isolated());
        self.go(Page::Overview, w, cx);
        cx.spawn_in(w, async move |this, cx| {
            let mut step = 0;
            for _ in 0..600 {
                if std::env::var_os("OPENSCP_SMOKE_REVIEW").is_some() && matches!(step, 15 | 30) {
                    cx.background_executor()
                        .timer(Duration::from_secs(12))
                        .await;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let done = this
                    .update_in(cx, |s, w, cx| {
                        if s.shell.working || s.shell.desk.pending.is_some() {
                            return false;
                        }
                        if step != 11 {
                            assert!(s.failed.is_none(), "step {step}: {:?}", s.failed)
                        }
                        eprintln!("GPUI {step} {}", s.shell.page.title(s.language));
                        match step {
                            0 => s.go(Page::Docs, w, cx),
                            1 => {
                                s.shell.name = field(w, cx, "原生测试.md");
                                s.create_entry(false, cx)
                            }
                            2 => {
                                s.shell
                                    .buffer
                                    .as_ref()
                                    .unwrap()
                                    .input
                                    .update(cx, |v, cx| v.set_value("中文 · English", w, cx));
                                assert!(s.shell.text_changed(cx));
                                s.save_text(cx)
                            }
                            3 => {
                                assert!(!s.shell.text_changed(cx));
                                s.shell.name = field(w, cx, "已保存.md");
                                s.organize_doc(true, cx)
                            }
                            4 => s.go(Page::Settings, w, cx),
                            5 => {
                                s.change_language(cx);
                                assert!(s.language.0);
                                s.theme(true, w, cx)
                            }
                            6 => s.go(Page::Projects, w, cx),
                            7 => {
                                s.shell.target = field(w, cx, "回归地图");
                                s.shell.project.kind = 1;
                                s.create_project(cx)
                            }
                            8 => {
                                assert_eq!(s.shell.page, Page::Files);
                                assert!(s.shell.project.map);
                                s.go(Page::Actions, w, cx)
                            }
                            9 => {
                                s.change_language(cx);
                                s.theme(false, w, cx);
                                assert!(!s.language.0)
                            }
                            10 => {
                                let folder = s
                                    .shell
                                    .project
                                    .selected
                                    .as_ref()
                                    .unwrap()
                                    .folder_path
                                    .as_ref()
                                    .unwrap();
                                let path = PathBuf::from(folder);
                                assert!(
                                    std::fs::canonicalize(&path).unwrap().starts_with(
                                        std::fs::canonicalize(
                                            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                                                .join("../../tmp")
                                        )
                                        .unwrap()
                                    )
                                );
                                std::fs::write(path.join("package.json"), "{").unwrap();
                                s.build_project(cx)
                            }
                            11 => {
                                assert!(s.failed.is_some());
                                assert!(matches!(
                                    s.shell.project.jobs[0].status,
                                    BuildJobStatus::Failed
                                ));
                                s.go(Page::Packages, w, cx)
                            }
                            12 => s.browse(std::env::var("OPENSCP_DESKTOP_GRAPHICS").unwrap(), cx),
                            13 => s.page_resources(0, Some(0x2f4e681c), cx),
                            14 => {
                                let t = s.shell.browser.current.as_ref().unwrap().resources.items
                                    [0]
                                .tgi
                                .clone();
                                s.inspect(t, 0, false, cx)
                            }
                            15 => {
                                assert!(!s.shell.browser.hex.as_ref().unwrap().bytes.is_empty());
                                s.note(cx)
                            }
                            16 => s.save_text(cx),
                            17 => {
                                assert!(!s.shell.text_changed(cx));
                                s.go(Page::Packages, w, cx)
                            }
                            18 => s.close_browser(cx),
                            19 => s.go(Page::Activity, w, cx),
                            20 => s.go(Page::Editor, w, cx),
                            21 => s.go(Page::Knowledge, w, cx),
                            22 => {
                                s.change_language(cx);
                                s.go(Page::Knowledge, w, cx)
                            }
                            23 => s.go(Page::Distribution, w, cx),
                            24 => s.go(Page::Feedback, w, cx),
                            25 => s.go(Page::Camera, w, cx),
                            26 => {
                                s.shell.target = field(w, cx, "相机测试");
                                s.shell.project.kind = 5;
                                s.create_project(cx)
                            }
                            27 => {
                                assert!(s.shell.project.camera);
                                s.open_camera_project(w, cx)
                            }
                            28 => s.read_camera(
                                PathBuf::from(std::env::var("OPENSCP_DESKTOP_GRAPHICS").unwrap())
                                    .with_file_name("SimCity_App.package")
                                    .display()
                                    .to_string(),
                                cx,
                            ),
                            29 => {
                                s.shell.camera.smoke_edit(w, cx);
                                assert!(s.shell.camera.changed(cx));
                                s.save_camera(cx)
                            }
                            30 => {
                                assert!(!s.shell.camera.changed(cx));
                                s.go(Page::Actions, w, cx)
                            }
                            31 => s.build_project(cx),
                            32 => {
                                if s.shell.project.jobs.iter().any(|j| {
                                    matches!(
                                        j.status,
                                        BuildJobStatus::Queued | BuildJobStatus::Running
                                    )
                                }) {
                                    return false;
                                }
                                assert!(
                                    matches!(
                                        s.shell.project.jobs[0].status,
                                        BuildJobStatus::Finished
                                    ),
                                    "{:?}",
                                    s.shell.project.jobs[0].error
                                );
                                s.go(Page::Overview, w, cx)
                            }

                            _ => {
                                eprintln!("GPUI shell smoke passed");
                                w.remove_window();
                                return true;
                            }
                        }
                        step += 1;
                        cx.notify();
                        false
                    })
                    .unwrap();
                if done {
                    return;
                }
            }
            panic!("GPUI shell smoke timed out at {step}");
        })
        .detach()
    }
}

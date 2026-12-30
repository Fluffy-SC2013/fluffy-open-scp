//! Opt-in visual smoke for the six supported Mod Studio editors.
//! Use --isolated-smoke with OPENSCP_STUDIO_PARITY set to a task name.
//! Append "-empty" for the initial editor before loading an example.
use super::*;
use serde_json::{Value, json};

// Feed the old Vue component the same native responses in a local test
// harness. Keep these fixtures beside the isolated project, never in it.
fn reference(
    app: &Services,
    project: String,
    task: &str,
    graphics: PathBuf,
) -> Result<Value, CommandError> {
    let action = match task {
        "camera" => {
            let path = graphics
                .with_file_name("SimCity_App.package")
                .display()
                .to_string();
            let source = app.block_on(service::city_camera::read_city_camera(
                &app.state,
                Some(path.clone()),
                None,
            ))?;
            return Ok(
                json!({"sourcePath": path, "source": source, "documentRevision": null, "edits":[]}),
            );
        }
        "picture_filter" => "filter-project-read",
        "road" => "road-project-read",
        "map" => "map-editor-open",
        _ => return Ok(Value::Null),
    };
    app.block_on(code_flow(
        &app.state,
        FlowRequest {
            project,
            action: action.into(),
            payload: json!({}),
        },
    ))
}

impl Studio {
    fn studio_catalog_parity(&mut self, page: String, w: &mut Window, cx: &mut Context<Self>) {
        self.service(
            cx,
            |app| {
                for task in [
                    "assets",
                    "map",
                    "picture_filter",
                    "camera",
                    "road",
                    "map_resources",
                ] {
                    app.block_on(mod_project_create(
                        &app.state,
                        ModProjectCreateRequest {
                            name: format!("Studio {task}"),
                            author: Some("OpenSCP".into()),
                            mod_type: Some(task.into()),
                            description: None,
                            group_id: None,
                        },
                    ))?;
                }
                Ok(())
            },
            |_, _, _| {},
        );
        cx.spawn_in(w, async move |this, cx| {
            let mut listed = false;
            for _ in 0..600 {
                cx.background_executor()
                    .timer(Duration::from_millis(160))
                    .await;
                // Closing a smoke window can release the Studio while the timer
                // is pending. A live window must still satisfy every assertion.
                if this.upgrade().is_none() {
                    return;
                }
                let done = this
                    .update_in(cx, |s, w, cx| {
                        if s.busy || s.shell.working {
                            return false;
                        }
                        assert!(s.failed.is_none(), "{page}: {:?}", s.failed);
                        if !listed {
                            listed = true;
                            s.go(Page::Projects, w, cx);
                            return false;
                        }
                        match page.as_str() {
                            "create" => s.start_project_form(None, w, cx),
                            "confirm" => s.confirm(crate::ui::Action::Close, w, cx),
                            "file" => {
                                drop(crate::ui::path_dialog::pick(
                                    cx,
                                    PathPromptOptions {
                                        files: true,
                                        directories: false,
                                        multiple: false,
                                        prompt: None,
                                    },
                                ));
                            }
                            "save-as" => {
                                drop(crate::ui::path_dialog::save(
                                    cx,
                                    &std::env::current_dir().unwrap(),
                                    Some("package.json"),
                                ));
                            }
                            "toast" => s.toast(toast::Notice::Saved, cx),
                            _ => {}
                        }
                        cx.notify();
                        true
                    })
                    .unwrap();
                if done {
                    eprintln!("Studio frame {page} ready");
                    return;
                }
            }
            panic!("Studio catalog timed out");
        })
        .detach();
    }

    pub(super) fn studio_parity(&mut self, page: String, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(
            page.as_str(),
            "home" | "create" | "confirm" | "file" | "save-as" | "toast"
        ) {
            return self.studio_catalog_parity(page, w, cx);
        }
        let empty = page.ends_with("-empty");
        let mut fixture = std::env::var_os("OPENSCP_STUDIO_MAP_FIXTURE").map(PathBuf::from);
        let task = match page.trim_end_matches("-empty") {
            "assets" => "assets",
            "picture_filter" => "picture_filter",
            "camera" => "camera",
            "map" => "map",
            "map_resources" => "map_resources",
            "road" => "road",
            _ => panic!("Unknown Studio smoke task {page}"),
        };
        let graphics = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
        let path = graphics.parent().unwrap().display().to_string();
        self.service(
            cx,
            move |a| {
                a.block_on(settings_set_game_directory(
                    &a.state,
                    GameDirectoryRequest { path },
                ))
            },
            |_, _, _| {},
        );
        cx.spawn_in(w, async move |this, cx| {
            use workbench::repo::Tab;
            let mut step = 0;
            let mut visits = Vec::new();
            if std::env::var_os("OPENSCP_STUDIO_TABS").is_some() {
                visits.extend([("overview",Tab::Overview),("code",Tab::Code),("actions",Tab::Actions),("settings",Tab::Settings)]);
                if matches!(task,"assets"|"map"|"map_resources") {
                    visits.push(("capture",Tab::Capture));
                }
            }
            let mut visit = 0;
            let mut ready = false;
            let mut hold = 0;
            let history=task=="picture_filter" && std::env::var_os("OPENSCP_STUDIO_HISTORY").is_some();
            let mut fail_first=history;
            let mut running=false;

            for _ in 0..3000 {
                cx.background_executor().timer(Duration::from_millis(160)).await;
                // Closing a smoke window can release the Studio while the timer
                // is pending. A live window must still satisfy every assertion.
                if this.upgrade().is_none() {
                    return;
                }
                let done = this.update_in(cx, |s, w, cx| {
                    if s.busy || s.shell.working || s.shell.camera.awaiting_form() {
                        return false;
                    }
                    assert!(s.failed.is_none(), "{page} step {step}: {:?}", s.failed);
                    if step == 1 && visit < visits.len() {
                        if hold > 0 {
                            hold -= 1;
                            return false;
                        }
                        let (id, tab) = visits[visit];
                        if ready {
                            assert_eq!(s.repo_tab(),tab, "{page} did not open {id}");
                            eprintln!("Studio tab {page} {id} ready");
                            visit += 1;
                            hold = 10;
                        } else {
                            s.show_tab(tab, w, cx);
                            cx.notify();
                        }
                        ready = !ready;
                        return false;
                    }
                    if hold > 0 {
                        hold -= 1;
                        return false;
                    }
                    match step {
                        0 => {
                            s.shell.target = field(w, cx, format!("Studio {task}"));
                            s.shell.author = field(w, cx, "OpenSCP");
                            s.create_project(task, cx);
                        }
                        1 if task == "map" && fixture.is_some() => {
                            // Load through the normal project service, after copying only authored
                            // inputs into the fresh isolated workspace. Never open the original for editing.
                            let source = fixture.take().unwrap();
                            let project = s.shell.project.selected.clone().unwrap();
                            let root = PathBuf::from(project.folder_path.as_ref().unwrap());
                            assert!(root.ancestors().any(|a| a.file_name().is_some_and(|v| v.to_string_lossy().starts_with("shell-smoke-"))));
                            s.service(cx, move |_| {
                                fn inputs(src:&std::path::Path, dst:&std::path::Path, data:bool) {
                                    std::fs::create_dir_all(dst).unwrap();
                                    for item in std::fs::read_dir(src).unwrap() {
                                        let item=item.unwrap();
                                        let ty=item.file_type().unwrap();
                                        if ty.is_symlink(){continue;}
                                        let name=item.file_name();
                                        let dest=dst.join(&name);
                                        if ty.is_dir(){
                                            inputs(&item.path(),&dest,data && name!="build" && name!=".build");
                                        }else if data && ty.is_file(){
                                            std::fs::copy(item.path(),dest).unwrap();
                                        }
                                    }
                                }
                                inputs(&source,&root,true);
                                Ok(project)
                            },|s,pr,cx|s.choose_project(pr,cx));
                            return false;
                        }
                        1 if fail_first=>{
                            // Record a real preflight failure on the empty smoke project.
                            fail_first=false;
                            let root=s.shell.project.selected.as_ref().unwrap().folder_path.clone().unwrap();
                            assert!(PathBuf::from(&root).ancestors().any(|a|a.file_name().is_some_and(|v|v.to_string_lossy().starts_with("shell-smoke-"))));
                            s.service(cx,move|app|{
                                let path=PathBuf::from(&root).join("package.json");
                                let bytes=std::fs::read(&path).unwrap();
                                std::fs::write(&path,b"{").unwrap();
                                let failed=app.enqueue(root.clone(),None);
                                std::fs::write(&path,bytes).unwrap();
                                assert!(failed.is_err());
                                assert!(app.queue().list(&root).iter().any(|j|matches!(j.status,BuildJobStatus::Failed)));
                                Ok(())
                            },|_,_,_|{});
                            return false;
                        }
                        1 => s.develop_project(w, cx),
                        2 if !empty => match task {
                            "assets" => s.studio_asset_visual(w,cx),
                            // The project entry already loads SimCity_App from the selected
                            // package directory. Do not replace it with a second manual read.
                            "camera" => {},
                            "picture_filter" => s.save_flow(cx),
                            "road" => s.road(RoadAction::Create(0, false), cx),
                            "map" if std::env::var_os("OPENSCP_STUDIO_MAP_FIXTURE").is_some() => {
                                assert_eq!(s.shell.page,Page::Editor);
                                assert!(s.editor.as_ref().is_some_and(|e| e.map().is_some()));
                                if std::env::var_os("OPENSCP_STUDIO_EXCLUSIVE").is_some(){
                                    s.focus_view = true;
                                }
                            }
                            "map" => s.studio_map_landscape(cx),
                            "map_resources" => {
                                let package = graphics.with_file_name("SimCity_RegionTerrain0.package");
                                s.source_fields(serde_json::json!({"packagePath":package,"group":"A0B60DDE"}),cx)
                            }
                            _ => unreachable!(),
                        },
                        3..=7 if task=="assets" && std::env::var_os("OPENSCP_STUDIO_DECALS").is_some() => {
                            match step{
                                3=>s.smoke_decals(w,cx),
                                4|5=>{s.smoke_decal_step(step,w,cx);hold=8;}
                                6=>{eprintln!("Studio gallery ready");hold=18;}
                                _=>{if !s.smoke_decal_step(step,w,cx){return false}}
                            }
                        }
                        3 if !empty && task == "picture_filter" => {
                            s.filter_command(filters::Operation::Add, cx)
                        }
                        4 if history=>s.save_flow(cx),
                        5 if history=>s.show_tab(Tab::Actions,w,cx),
                        6 | 8 if history=>s.build_project(cx),
                        7 | 9 if history=>{
                            let jobs=&s.shell.project.jobs;
                            if jobs.iter().any(|job|matches!(job.status,BuildJobStatus::Queued|BuildJobStatus::Running)){
                                if !running && jobs.iter().any(|job|matches!(job.status,BuildJobStatus::Running)){
                                    eprintln!("Studio history running ready");
                                    running=true;
                                }
                                return false;
                            }
                            assert!(jobs.iter().any(|j|matches!(j.status,BuildJobStatus::Finished)));
                        }
                        10 if history=>{
                            s.studio_expand_run(0);
                            hold=17;
                            eprintln!("Studio history failed ready");
                        }
                        11 if history=>{
                            s.studio_expand_run(0);
                            hold=14;
                            eprintln!("Studio history collapsed ready");
                        }
                        12 if history=>{
                            s.studio_expand_run(1);
                            eprintln!("Studio history finished ready");
                        }
                        3 | 4 if !empty && matches!(task,"road"|"camera"|"picture_filter") && std::env::var_os("OPENSCP_STUDIO_STATE").is_some() => {
                            s.studio_effect_state(&std::env::var("OPENSCP_STUDIO_STATE").unwrap(),w,cx);
                            step = 4;
                        }
                        _ if step <= 4 && std::env::var_os("OPENSCP_STUDIO_REFERENCE").is_some() => {
                            let item = s.shell.project.selected.as_ref().unwrap();
                            let project = item.rel_path.clone();
                            let root = PathBuf::from(item.folder_path.as_ref().unwrap());
                            let output = root.parent().unwrap().join("reference.json");
                            let graphics = graphics.clone();
                            s.service(cx, move |a| reference(a, project, task, graphics), move |_, data, _| {
                                std::fs::write(&output, serde_json::to_vec(&data).unwrap()).unwrap();
                                eprintln!("Studio reference {}", output.display());
                            });
                            step = 4;
                        }
                        _ => return true,
                    }
                    step += 1;
                    cx.notify();
                    false
                }).unwrap();
                if done {
                    eprintln!("Studio frame {page} ready");
                    return;
                }
            }
            panic!("Studio frame {page} timed out at {step}");
        }).detach();
    }
}

use openscp_app::{
    Application, Paths, annotations::*, build_queue::BuildJobStatus, mod_project::*,
    package_browser::*, settings::*, workspace::*,
};
use std::{fs, path::PathBuf};
fn fixture() -> (Application, PathBuf, Paths) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../tmp/native-services-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(root.join("writing")).unwrap();
    let root = fs::canonicalize(root).unwrap();
    let paths = Paths {
        local: root.clone(),
        roaming: root.clone(),
        resources: root.clone(),
    };
    // Seed the local marker so the production resolver can never pick the legacy drive.
    let store = sc_store::Store::open(root.join("openscp.db")).unwrap();
    store
        .set_workspace_config(&root.join("writing").to_string_lossy())
        .unwrap();
    drop(store);
    (Application::open(paths.clone()).unwrap(), root, paths)
}
#[test]
fn workspace_versions_notes_events_and_configuration_survive_restart() {
    let (app, root, paths) = fixture();
    let mut events = app.events();
    app.handle().emit("fixture", &42).unwrap();
    assert_eq!(*events.try_recv().unwrap().payload, 42);
    let data = root.join("SimCityData");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("SimCity_Game.package"), b"test").unwrap();
    let path = data.display().to_string();
    app.block_on(async {
        let s = &app.state;
        settings_set_game_directory(s, GameDirectoryRequest { path: path.clone() })
            .await
            .unwrap();
        list_game_tree(DirectoryRequest { root: path.clone() })
            .await
            .unwrap();
        let doc = workspace_create_markdown(
            s,
            CreateMarkdownRequest {
                relative_path: "说明.md".into(),
                content: "hello".into(),
            },
        )
        .await
        .unwrap();
        let write = WriteMarkdownRequest {
            relative_path: doc.relative_path,
            content: "你好".into(),
            expected_revision: Some(doc.revision),
        };
        workspace_write_markdown(s, write.clone()).await.unwrap();
        assert!(workspace_write_markdown(s, write).await.is_err());
        let note = annotation_create(
            s,
            sc_store::ResourceAnnotationInput {
                package_path: path.clone(),
                type_id: 1,
                group_id: 2,
                instance: 3,
                title: "风景".into(),
                topic: "地区".into(),
                content: "".into(),
            },
        )
        .await
        .unwrap();
        annotation_update(
            s,
            AnnotationUpdateRequest {
                id: note.id,
                title: note.title,
                topic: note.topic,
                content: "地图".into(),
            },
        )
        .await
        .unwrap();
    });
    drop(app);
    let app = Application::open(paths).unwrap();
    app.block_on(async {
        let s = &app.state;
        assert_eq!(
            workspace_read_markdown(
                s,
                RelativePathRequest {
                    relative_path: "说明.md".into()
                }
            )
            .await
            .unwrap()
            .content,
            "你好"
        );
        assert_eq!(settings_get(s).await.unwrap().game_data_path, Some(path));
        let notes = annotations_list(s, None).await.unwrap();
        assert_eq!(notes[0].content, "地图");
        annotation_delete(s, notes[0].id).await.unwrap();
        assert!(annotations_list(s, None).await.unwrap().is_empty());
    });
}
#[test]
fn saved_project_tree_optimistic_writes_and_failed_actions() {
    let (app, root, _) = fixture();
    let s = &app.state;
    app.block_on(async {
        let p = mod_project_create(
            s,
            ModProjectCreateRequest {
                name: "地图".into(),
                group_id: None,
                description: None,
                author: None,
                mod_type: Some("map".into()),
            },
        )
        .await
        .unwrap();
        assert_eq!(mod_project_list(s).await.unwrap()[0].id, p.id);
        let project = p.rel_path;
        let tree = code_tree(
            app.handle(),
            s,
            CodeProjectRequest {
                project: project.clone(),
            },
        )
        .await
        .unwrap();
        assert!(
            tree.entries
                .iter()
                .any(|n| n.relative_path == "package.json")
        );
        let doc = code_read_text(
            s,
            CodePathRequest {
                project: project.clone(),
                relative_path: "package.json".into(),
            },
        )
        .await
        .unwrap();
        let write = CodeWriteTextRequest {
            project,
            relative_path: doc.relative_path,
            content: doc.content + "\n",
            expected_revision: Some(doc.revision),
        };
        code_write_text(s, write.clone()).await.unwrap();
        assert!(code_write_text(s, write).await.is_err());
    });
    let bad = root.join("invalid");
    fs::create_dir_all(&bad).unwrap();
    fs::write(bad.join("package.json"), "{").unwrap();
    let dir = bad.display().to_string();
    let error = app.enqueue(dir.clone(), None).unwrap_err();
    let jobs = app.queue().list(&dir);
    assert!(matches!(jobs[0].status, BuildJobStatus::Failed));
    assert!(jobs[0].error.as_ref().unwrap().contains(&error.message));
    assert!(!jobs[0].events.last().unwrap().stage.is_empty());
}

#[test]
#[ignore = "set OPENSCP_DESKTOP_GRAPHICS to a read-only graphics package"]
fn real_native_package_and_viewport_share_an_open_file() {
    use openscp_app::package_service::*;
    let (app, _, _) = fixture();
    let path = std::env::var("OPENSCP_DESKTOP_GRAPHICS").unwrap();
    app.block_on(async {
        let s = &app.state;
        let opened = open_package(s, OpenPackageRequest { path }).await.unwrap();
        let id = opened.package.package_id;
        let file = app.package(id).unwrap();
        assert!(std::sync::Arc::ptr_eq(&file, &app.package(id).unwrap()));
        let page = list_resources(
            s,
            ListResourcesRequest {
                package_id: id,
                offset: Some(0),
                limit: Some(25),
                filter: None,
                type_id: Some(0x2f4e681c),
            },
        )
        .await
        .unwrap();
        let tgi = page.items[0].tgi.clone();
        let data = read_resource_bytes(
            s,
            ReadResourceBytesRequest {
                package_id: id,
                tgi: tgi.clone(),
                offset: 0,
                length: 64,
            },
        )
        .await
        .unwrap();
        let entry = file.entry(tgi.into()).unwrap();
        let bytes = file.read(entry).unwrap();
        assert_eq!(data.bytes, bytes[..64.min(bytes.len())]);
        close_package(s, id).await.unwrap();
        assert!(app.package(id).is_err());
        assert!(
            !openscp_app::activity::activity_list_packages(s, Some(5))
                .await
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn native_raster_bytes_mips_and_copy_only_contract() {
    use openscp_app::{package_service::TgiDto, raster_edit::*};
    let (_, root, _) = fixture();
    let file = root.join("overlay.package");
    let rgba = (0..256).map(|n| (n * 11) as u8).collect::<Vec<_>>();
    let tgi = TgiDto {
        type_id: 0x2f4e681c,
        group: 0x11223344,
        instance: 0x47,
    };
    let request = || RasterOverlay {
        width: 8,
        height: 8,
        rgba: &rgba,
        tgi: tgi.clone(),
        output_path: file.display().to_string(),
        generate_mips: true,
        companion_property: None,
    };
    let result = save_raster_pixels(None, request()).unwrap();
    assert!(result.mip_count > 1);
    let bytes = fs::read(&file).unwrap();
    assert!(save_raster_pixels(None, request()).is_err());
    assert_eq!(bytes, fs::read(&file).unwrap());
    let p = dbpf::Package::open(&file).unwrap();
    let data = p.read(p.entry(tgi.clone().into()).unwrap()).unwrap();
    let image = rw4::RasterImage::parse(&data).unwrap();
    assert_eq!(image.decode_top_mip_rgba().unwrap(), rgba);
    assert_eq!(image.mip_count, result.mip_count);
    let mut wrong = request();
    wrong.tgi.type_id = 0;
    wrong.output_path = root.join("bad.package").display().to_string();
    assert!(save_raster_pixels(None, wrong).is_err());
    assert!(!root.join("bad.package").exists());
}

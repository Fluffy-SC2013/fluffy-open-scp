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
#[test]
fn native_graph_persists_nodes_slots_and_dependencies_in_one_revision() {
    use openscp_app::workflow;
    let (app, _, _) = fixture();
    let created = app
        .block_on(mod_project_create(
            &app.state,
            ModProjectCreateRequest {
                name: "Studio".into(),
                author: Some("Author".into()),
                description: Some("Native test".into()),
                mod_type: Some("assets".into()),
                group_id: None,
            },
        ))
        .unwrap();
    let mut graph = workflow::load(&app, &created.rel_path).unwrap().graph;
    let original = graph.clone();
    let building = graph
        .nodes
        .iter()
        .find(|n| n.kind == "building-asset")
        .unwrap()
        .id
        .clone();
    let output = graph
        .nodes
        .iter()
        .find(|n| n.kind == "output")
        .unwrap()
        .id
        .clone();
    assert!(graph.connect(&building, &building, None, true).is_err());
    assert!(graph.connect(&output, &building, Some(1), true).is_err());
    assert!(
        graph
            .connect("texture-input-1", &building, Some(6), true)
            .is_err()
    );
    graph.nodes[0].position = [45., 123.];
    graph
        .connect("texture-input-1", &building, Some(4), true)
        .unwrap();
    assert_eq!(graph.dependencies[&building].len(), 5);
    graph
        .connect("texture-input-1", &building, Some(0), false)
        .unwrap();
    assert!(graph.dependencies[&building].contains(&"texture-input-1".into()));
    graph
        .update_config(&output, serde_json::json!({"file":"output.package"}))
        .unwrap();
    let next = workflow::save(&app, graph).unwrap();
    assert_ne!(next.graph.revision, original.revision);
    assert!(workflow::save(&app, original).is_err());
    let reloaded = workflow::load(&app, &created.rel_path).unwrap().graph;
    assert_eq!(reloaded.nodes[0].position, [45., 123.]);
    assert_eq!(reloaded.schema(&building).unwrap().config["slot0"], "");
    assert_eq!(
        reloaded.schema(&building).unwrap().config["slot4"],
        "texture-input-1"
    );
    assert_eq!(
        reloaded.schema(&output).unwrap().config["file"],
        "output.package"
    );
    assert_eq!(
        reloaded.dependencies[&building],
        next.graph.dependencies[&building]
    );
    let mut incomplete = reloaded.clone();
    incomplete.schemas.pop();
    assert!(workflow::save(&app, incomplete).is_err());
    let mut bad = reloaded.clone();
    bad.nodes[0].kind = "output".into();
    assert!(workflow::save(&app, bad).is_err());
    assert_eq!(
        workflow::load(&app, &created.rel_path)
            .unwrap()
            .graph
            .revision,
        reloaded.revision
    );
}

#[test]
fn native_graph_map_artwork_is_staged_by_role_and_survives_project_reopen() {
    use openscp_app::workflow;
    let (app, _, _) = fixture();
    let p = app
        .block_on(mod_project_create(
            &app.state,
            ModProjectCreateRequest {
                name: "Coast".into(),
                author: Some("Author".into()),
                description: Some("Map".into()),
                mod_type: Some("map".into()),
                group_id: None,
            },
        ))
        .unwrap();
    app.block_on(code_flow(&app.state,FlowRequest{project:p.rel_path.clone(),action:"initialize".into(),payload:serde_json::json!({"mod_type":"map","workflow":"half-coast","author":"Author","description":"Map"})})).unwrap();
    let mut graph = workflow::load(&app, &p.rel_path).unwrap().graph;
    let recipe = graph
        .schemas
        .iter()
        .find(|n| n.kind == "map-recipe")
        .unwrap();
    let mut config = recipe.config.clone();
    let id = recipe.id.clone();
    for (kind, w, h, color) in [
        ("thumb", 640, 400, 31),
        ("loadingBackdrop", 1280, 720, 71),
        ("browseSellSheet", 1280, 720, 143),
    ] {
        let picture = image::RgbaImage::from_pixel(w, h, image::Rgba([color, 127, 255, 255]));
        let mut png = std::io::Cursor::new(vec![]);
        picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
        if kind != "thumb" {
            assert!(workflow::import_artwork(&app, &p.rel_path, "thumb", png.get_ref()).is_err());
        }
        let relative = workflow::import_artwork(&app, &p.rel_path, kind, png.get_ref()).unwrap();
        let bytes = workflow::artwork(&app, &p.rel_path, &relative).unwrap();
        assert_eq!(
            image::load_from_memory(&bytes).unwrap().into_rgba8(),
            picture
        );
        config["images"][kind] = relative.into();
    }
    assert!(workflow::artwork(&app, &p.rel_path, "../package.json").is_err());
    assert_eq!(
        workflow::load(&app, &p.rel_path).unwrap().graph.revision,
        graph.revision
    );
    graph.update_config(&id, config.clone()).unwrap();
    workflow::save(&app, graph).unwrap();
    let reopened = workflow::load(&app, &p.rel_path).unwrap().graph;
    assert_eq!(reopened.schema(&id).unwrap().config, config);
    assert_eq!(config["artwork"], "generated-isometric-v1");
}

mod filters {
    use image::RgbaImage;
    use openscp_app::filters::sample;
    #[test]
    fn strip_sampling_respects_slice_offset_alpha_and_vertical_orientation() {
        let mut table = vec![0; 32 * 1024 * 4];
        for i in 0..32 * 1024 {
            let y = 1023 - i / 32;
            table[i * 4] = (i % 32) as u8 * 8;
            table[i * 4 + 1] = (y % 32) as u8 * 8;
            table[i * 4 + 2] = (y / 32) as u8 * 8;
        }
        let image =
            RgbaImage::from_raw(3, 1, vec![0, 0, 0, 33, 255, 255, 255, 255, 85, 170, 51, 77])
                .unwrap();
        assert_eq!(
            sample(&table, &image).unwrap().into_raw(),
            [0, 0, 4, 33, 240, 240, 244, 255, 80, 160, 52, 77]
        );
    }
}

#[test]
#[ignore = "requires RegionTerrain0"]
fn native_resources_gesture_replay_and_external_conflict() {
    use openscp_app::resources::*;
    let (app, _, _) = fixture();
    let path = std::env::var("OPENSCP_TERRAIN_PACKAGE").unwrap();
    let project = app
        .block_on(mod_project_create(
            &app.state,
            ModProjectCreateRequest {
                name: "Resource grid".into(),
                author: Some("Test".into()),
                description: Some("Map".into()),
                mod_type: Some("map_resources".into()),
                group_id: None,
            },
        ))
        .unwrap()
        .rel_path;
    assert!(open(&app, &project).unwrap().is_none());
    let mut doc = Document::new(
        serde_json::json!({"packagePath":path,"group":"A0B60DDE"}),
        None,
    )
    .unwrap();
    let i = doc.sites.iter().position(|s| s.uid == "1031").unwrap();
    let grid = doc.sites[i]
        .grids
        .iter()
        .position(|v| v.id == 0xd779c976)
        .unwrap();
    let original = doc.sites[i].grids[grid].values.clone();
    let [x, y, ..] = doc.sites[i].bounds;
    for value in [32768, 2000] {
        doc.stamp(
            Brush {
                site: i,
                layer: 0xd779c976,
                center: [x + 8., y + 8.],
                radius: 64.,
                value,
            },
            0,
        )
        .unwrap();
    }
    let painted = doc.sites[i].grids[grid].values.clone();
    assert_ne!(original, painted);
    doc.undo();
    assert_eq!(doc.count(), 0);
    assert_eq!(doc.sites[i].grids[grid].values, original);
    doc.redo().unwrap();
    assert_eq!(doc.sites[i].grids[grid].values, painted);
    doc.stamp(
        Brush {
            site: i,
            layer: WIND,
            center: [x + 8., y + 8.],
            radius: 0.,
            value: 217,
        },
        2,
    )
    .unwrap();
    let r = commit(&app, &project, doc.snapshot(), None).unwrap();
    assert!(commit(&app, &project, doc.snapshot(), None).is_err());
    let mut loaded = open(&app, &project).unwrap().unwrap();
    assert_eq!(loaded.revision.as_ref(), Some(&r));
    assert_eq!(loaded.sites[i].wind, Some(217));
    assert_eq!(loaded.sites[i].grids[grid].values, painted);
    loaded.undo();
    loaded.undo();
    assert_eq!(loaded.sites[i].grids[grid].values, original);
}

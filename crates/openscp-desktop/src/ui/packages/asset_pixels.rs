//! Exercise Property -> session -> scene -> native viewer -> DX12 readback.
//! This test never opens a window or changes an installed package.
use super::super::asset_scene;
use super::{Gpu, Panel, Scene, Services, Tgi, package};
use std::{path::PathBuf, sync::Arc};

fn render(scene: &mut Scene, id: u32, pass: &str) -> Vec<u8> {
    let size = [1024, 640];
    let image = scene.paint(size).unwrap();
    let pixels = image.as_bytes(0).unwrap();
    if let Some(folder) = std::env::var_os("OPENSCP_VIEWER_TEST") {
        let path = PathBuf::from(folder);
        std::fs::create_dir_all(&path).unwrap();
        let mut rgba = pixels.to_vec();
        for px in rgba.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        image::save_buffer(
            path.join(format!("{id:08X}-{pass}.png")),
            &rgba,
            size[0],
            size[1],
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    pixels.to_vec()
}

#[test]
#[ignore = "requires DX12, OPENSCP_DESKTOP_GRAPHICS and the original Game and EP1 packages"]
fn asset_layers_reach_preview_pixels() {
    let path = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp")
        .join(format!("asset-pixels-{}", uuid::Uuid::new_v4()));
    let work = root.join("workspace");
    std::fs::create_dir_all(&work).unwrap();
    sc_store::Store::open(root.join("openscp.db"))
        .unwrap()
        .set_workspace_config(&work.to_string_lossy())
        .unwrap();
    let app = Arc::new(
        Services::open(openscp_app::Paths {
            local: root.clone(),
            roaming: root.clone(),
            resources: root,
        })
        .unwrap(),
    );
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    for (file, group, instance) in [
        ("SimCityDataEP1.package", 0x42E1C000, 0x2F0F5C2A),
        ("SimCity_Game.package", 0x40E1C000, 0x94C243EB),
        ("SimCity_Game.package", 0x40E1C000, 0x457EA9DB),
    ] {
        let id = app
            .block_on(package::open_package(
                &app.state,
                package::OpenPackageRequest {
                    path: path.with_file_name(file).display().to_string(),
                },
            ))
            .unwrap()
            .package
            .package_id;
        let prepared = asset_scene::read(
            app.clone(),
            id,
            Tgi {
                type_id: sc_properties::PROPERTY_RESOURCE_TYPE,
                group,
                instance,
            },
            &[],
        )
        .unwrap();
        let s = &prepared.session;
        let doc = asset_scene::load(&app, id, s, asset_scene::first_lod(s)).unwrap();
        let mut panel = Panel::from_doc(Some(gpu.clone()), doc, format!("{instance:08X}")).unwrap();
        let scene = panel.engine.as_mut().unwrap();
        scene.editor.camera = panel.camera;
        scene.editor.asset_preview = true;
        let uploaded = scene.painter.uploaded;
        let full = render(scene, instance, "all");
        let compare = |frame: Vec<u8>, layer: &str| {
            let count = frame
                .chunks_exact(4)
                .zip(full.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            eprintln!("Asset {instance:08X} {layer}: {count} pixels changed");
            count
        };
        macro_rules! without {
            ($field:ident) => {{
                scene.editor.$field = false;
                let count = compare(
                    render(scene, instance, stringify!($field)),
                    stringify!($field),
                );
                scene.editor.$field = true;
                count
            }};
        }
        let building = without!(show_building);
        let ground = without!(show_ground);
        let props = without!(show_props);
        let paths = without!(show_paths);
        let effects = without!(show_effects);
        let decals = without!(show_decals);
        let lamps = without!(show_lights);
        let spawners = without!(show_spawners);
        scene.editor.show_decals = false;
        scene.editor.white_model = true;
        let white = compare(render(scene, instance, "default"), "white");
        scene.editor.show_decals = true;
        scene.editor.white_model = false;
        scene.editor.time_of_day = 0.;
        let night = compare(render(scene, instance, "night"), "night");
        scene.editor.time_of_day = 12.;
        assert_eq!(compare(render(scene, instance, "restored"), "restored"), 0);
        assert_eq!(uploaded, scene.painter.uploaded);
        assert!(building > 100 && white > 100 && night > 100);
        match instance {
            0x2F0F5C2A => assert!(ground > 100 && props > 0 && effects > 0),
            0x94C243EB => assert!(ground > 100 && props > 0),
            0x457EA9DB => assert!(decals > 0),
            _ => unreachable!(),
        }
        if instance == 0x2F0F5C2A {
            assert_eq!((paths, lamps, spawners), (0, 0, 0));
        }
        if instance == 0x94C243EB {
            assert!(lamps > 0 && spawners > 0);
        }
        if instance != 0x2F0F5C2A {
            // A building or paving can completely occlude a short path.
            // Check the isolated layer as well as the default camera.
            let e = &mut scene.editor;
            e.show_building = false;
            e.show_ground = false;
            e.show_lights = false;
            e.show_props = false;
            e.show_spawners = false;
            e.show_effects = false;
            e.show_decals = false;
            let route = render(scene, instance, "path");
            scene.editor.show_paths = false;
            let empty = render(scene, instance, "grid");
            assert!(route != empty);
        }
        if instance == 0x457EA9DB {
            let e = &mut scene.editor;
            e.show_building = true;
            e.camera.pitch = 1.3;
            e.camera.yaw = 0.6;
            e.camera.zoom = 3.;
            let facade = render(scene, instance, "glass");
            assert!(compare(facade, "glass") > 100);
        }
    }
}

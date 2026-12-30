//! Exercise package -> visual hash -> Swarm -> instanced quads on the
//! actual preview target. No GPUI desktop, installed database or game.
use super::{Gpu, Panel, Scene, Services, Tgi, asset_scene, package};
use std::{path::PathBuf, sync::Arc};

fn pixels(scene: &mut Scene) -> Vec<u8> {
    scene
        .paint([960, 640])
        .unwrap()
        .as_bytes(0)
        .unwrap()
        .to_vec()
}
fn save(id: u32, name: &str, bgra: &[u8]) {
    let Some(path) = std::env::var_os("OPENSCP_VIEWER_EFFECT_TEST") else {
        return;
    };
    let path = PathBuf::from(path);
    std::fs::create_dir_all(&path).unwrap();
    let mut rgba = bgra.to_vec();
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    image::save_buffer(
        path.join(format!("{id:08X}-{name}.png")),
        &rgba,
        960,
        640,
        image::ColorType::Rgba8,
    )
    .unwrap();
}
fn changed(first: &[u8], second: &[u8]) -> usize {
    first
        .chunks_exact(4)
        .zip(second.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count()
}
#[test]
#[ignore = "requires DX12, OPENSCP_DESKTOP_GRAPHICS and neighboring EP1 and Game packages"]
fn package_asset_particle_playback_and_white_marker_restore() {
    let path = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp")
        .join(format!("asset-effects-{}", uuid::Uuid::new_v4()));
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
    for (file, group, instance, expected, min_maps) in [
        ("SimCityDataEP1.package", 0x42E1C000, 0x2F0F5C2A, 13, 6),
        ("SimCity_Game.package", 0x40E1C000, 0x94C243EB, 6, 5),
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
        let e = &mut scene.editor;
        e.camera = panel.camera;
        e.asset_preview = true;
        e.show_lights = false;
        e.show_effects = true;
        e.show_decals = false;
        e.white_model = true;
        e.effect_playback = false;
        let white = pixels(scene);
        scene.editor.white_model = false;
        let markers = pixels(scene);
        assert!(scene.painter.particles.is_none());
        let mut effects = asset_scene::Effects::load(&app, id, s).expect("missing Swarm emitters");
        let (resolved, maps, live, _) = effects.sample(8);
        assert_eq!(resolved, expected);
        assert!(maps >= min_maps && live > 0);
        eprintln!(
            "Asset {instance:08X} resolved={resolved} maps={maps} live={live} limited={}",
            effects.limited
        );
        scene.effects = Some(effects);
        scene.editor.effect_playback = true;
        let active = pixels(scene);
        assert!(scene.painter.particles.is_some());
        scene.effects.as_mut().unwrap().sample(5);
        let later = pixels(scene);
        save(instance, "markers", &markers);
        save(instance, "active", &active);
        save(instance, "later", &later);
        assert!(changed(&markers, &active) > 0);
        assert!(changed(&active, &later) > 0);

        // Isolate smoke and water hidden by receivers in the default pose.
        scene.editor.show_building = false;
        scene.editor.show_ground = false;
        scene.editor.show_props = false;
        scene.editor.show_spawners = false;
        scene.editor.show_paths = false;
        let first = pixels(scene);
        scene.effects.as_mut().unwrap().sample(5);
        let second = pixels(scene);
        let motion = changed(&first, &second);
        eprintln!(
            "Asset {instance:08X} marker->real={} animated={motion}",
            changed(&markers, &active)
        );
        assert!(motion > 0, "no real Swarm emitter produced moving pixels");
        let snapshot = scene.effects.as_mut().unwrap().sample(0);
        scene.editor.show_effects = false;
        let off = pixels(scene);
        assert_eq!(changed(&off, &pixels(scene)), 0);
        scene.editor.show_effects = true;
        scene.editor.show_building = true;
        scene.editor.show_ground = true;
        scene.editor.show_props = true;
        scene.editor.show_spawners = true;
        scene.editor.show_paths = true;
        scene.editor.white_model = true;
        assert_eq!(changed(&white, &pixels(scene)), 0);
        scene.editor.white_model = false;
        scene.editor.effect_playback = false;
        assert_eq!(changed(&markers, &pixels(scene)), 0);
        assert_eq!(snapshot, scene.effects.as_mut().unwrap().sample(0));
    }
}

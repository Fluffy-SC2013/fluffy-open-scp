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

fn services() -> Arc<Services> {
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
    app
}

#[test]
#[ignore = "requires DX12, OPENSCP_DESKTOP_GRAPHICS and the original Game and EP1 packages"]
fn asset_layers_reach_preview_pixels() {
    let path = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let app = services();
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

// GPUI TestPlatform provides an in-memory surface, events and clipboard.
// Deliberately start at the same Property resource as the reported viewer.
#[cfg(all(feature = "overview-tests", feature = "shell-smoke", debug_assertions))]
#[test]
#[ignore = "requires OPENSCP_DESKTOP_GRAPHICS, EP1 and DX12"]
fn package_real_property_card_opens_asset_and_returns() {
    use super::{Locale, Page, Palette, Studio, apply_controls, asset::Layer};
    use gpui::{AppContext, TestAppContext, px, size};
    let app = services();
    let file = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap())
        .with_file_name("SimCityDataEP1.package");
    let source = app
        .block_on(package::open_package(
            &app.state,
            package::OpenPackageRequest {
                path: file.display().to_string(),
            },
        ))
        .unwrap();
    let tgi = Tgi {
        type_id: sc_properties::PROPERTY_RESOURCE_TYPE,
        group: 0x42E1C000,
        instance: 0x2F0F5C2A,
    };
    let mut test = TestAppContext::single();
    test.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx)
    });
    let mut handle = None;
    let (_, cx) = test.add_window_view(|w, cx| {
        let root = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.services = Some(app);
            s.shell.page = Page::Packages;
            s.shell
                .browser
                .workspace
                .remember(source.clone(), Default::default());
            s.shell.browser.current = Some(source);
            s
        });
        handle = Some(root.clone());
        gpui_component::Root::new(root, w, cx)
    });
    let view = handle.unwrap();
    cx.simulate_resize(size(px(1580.), px(860.)));
    cx.update(|_, cx| view.update(cx, |s, cx| s.inspect(tgi.clone(), 0, true, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.failed.is_none(), "{:?}", s.failed);
        let b = &s.shell.browser;
        assert_eq!(b.selected.as_ref(), Some(&tgi));
        assert_eq!(
            b.props
                .as_ref()
                .and_then(|v| v.semantic.as_ref())
                .map(|v| v.id.as_str()),
            Some("unit")
        );
    });
    let open = cx
        .debug_bounds("property-viewer")
        .expect("Property preview action");
    cx.simulate_click(open.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.asset_viewer_open(), "viewer did not open: {:?}", s.failed);
        let m = s.shell.browser.deck.model.as_ref().unwrap();
        assert!(m.frame.is_some() && m.white);
        assert_eq!(m.viewer.counts, [1, 1, 1, 0, 16, 7, 13, 0, 0]);
        assert!(m.viewer.on(Layer::Dimensions) && !m.viewer.on(Layer::Decals));
    });
    let menu = cx.debug_bounds("asset-lod-menu").unwrap();
    cx.simulate_click(menu.center(), Default::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(!s.asset_viewer_open());
        assert!(s.shell.browser.deck.model.is_none());
        assert_eq!(s.shell.browser.selected().unwrap().1, tgi);
        assert!(s.shell.browser.props.is_some());
    });
}

/// Compare a volume, an explicitly flat guide and a line emitter to the
/// *same* unlit surface, away from the bulb. No package, display or file I/O.
#[test]
#[ignore = "requires DX12"]
fn asset_spot_and_line_emitters_follow_authored_dimensions() {
    use crate::document::{Content, Document, Unit};
    use glam::{Mat3, Vec3};
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let coverage = |kind: &str, volume: bool, white: bool, strength: f32| {
        let doc = Document {
            name: "emitter".into(),
            size: [1, 1],
            extent: 20.,
            scale: 1.,
            sea: 0.,
            limit: 0,
            lot: None,
            lot_atlas: None,
            raster_id: None,
            content: Content::Scene {
                source: None,
                floor: None,
                building: None,
                props: None,
                paths: vec![],
                decals: vec![],
                json: serde_json::json!({"packagePreview":true, "units":[{
                    "kind":"light","lightType":kind,"outerRadius":2.,"length":6.,
                    "isVolumetric":volume,"volumetricStrength":strength,
                    "color":[1.,0.25,0.1]
                }]}),
                units: vec![Unit {
                    family: "lights".into(),
                    index: 0,
                    position: Vec3::new(0., -3., 1.),
                    basis: Mat3::IDENTITY.to_cols_array(),
                }],
            },
        };
        let mut scene = Scene::new(gpu.clone(), doc, None).unwrap();
        let e = &mut scene.editor;
        e.asset_preview = true;
        e.white_model = white;
        e.camera.pitch = 0.;
        e.camera.yaw = 0.;
        e.camera.zoom = 1.;
        e.camera.perspective = false;
        e.camera.pivot = Vec3::ZERO;
        e.show_lights = false;
        let off = scene.paint([256, 256]).unwrap();
        scene.editor.show_lights = true;
        let on = scene.paint([256, 256]).unwrap();
        let red = |frame: &gpui::RenderImage, x: usize, y: usize| {
            frame.as_bytes(0).unwrap()[(y * 256 + x) * 4 + 2]
        };
        let delta = |x, y| red(&on, x, y).saturating_sub(red(&off, x, y));
        let width = |y| (0..256).filter(|&x| delta(x, y) > 1).count();
        (width(104), width(150), delta(128, 128))
    };
    let beam = coverage("Spot", true, false, 1.);
    let weak = coverage("Spot", true, false, 0.2);
    let shell = coverage("Spot", false, true, 1.);
    let hidden = coverage("Spot", false, false, 1.);
    let line = coverage("Line", false, true, 1.);
    eprintln!(
        "Volume {beam:?}, dimmed {weak:?}, guide {shell:?}, hidden {hidden:?}, line {line:?}"
    );
    assert!(beam.0 > beam.1 && beam.1 > 0 && beam.2 > weak.2 && weak.2 > 0);
    assert!(shell.0 > shell.1 && shell.1 > 0);
    assert_eq!(hidden, (0, 0, 0));
    assert!(line.0 >= 12 && line.0 == line.1);
}

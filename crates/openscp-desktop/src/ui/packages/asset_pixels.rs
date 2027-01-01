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

pub(in crate::ui::shell::packages) fn services() -> Arc<Services> {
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
        ("SimCityDataEP1.package", 0x42E1C000, 0x2F0F5C25),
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
        if instance == 0x2F0F5C25 {
            // The Asset property and its LOD1 RW4 share this instance.
            // The other EP1 property above refers to the same RW4 but
            // has a different Lot, with no lights or paths.
            let crate::document::Content::Scene {
                units, building, ..
            } = &doc.content
            else {
                panic!()
            };
            let count = |group: &str| {
                units
                    .iter()
                    .filter(|unit| unit.family.split(':').next() == Some(group))
                    .count()
            };
            let counts = ["lights", "props", "decals", "effects", "spawners", "paths"].map(count);
            for facade in building
                .as_ref()
                .unwrap()
                .parts
                .iter()
                .filter_map(|p| p.facade.as_ref())
            {
                if let Some(control) = &facade.maps.shader {
                    let height = control.pixels().filter(|p| p[0] > 23).count();
                    eprintln!(
                        "EP1 {instance:08X} elevated texels {height}/{}",
                        control.len() / 4
                    );
                }
            }
            eprintln!(
                "EP1 {instance:08X} lights, props, decals, effects, spawners, paths {counts:?}"
            );
            assert_eq!(counts, [23, 85, 6, 13, 13, 8]);
        }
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
            0x2F0F5C25 => {
                assert!(ground > 100 && props > 0 && lamps > 0);
                let saved = scene.editor.camera;
                scene.editor.show_decals = false;
                scene.editor.camera.zoom = 3.5;
                scene.editor.camera.pitch = 1.1;
                assert!(scene.editor.relief);
                let raised = render(scene, instance, "close-relief");
                scene.editor.relief = false;
                let plain = render(scene, instance, "close");
                scene.editor.relief = true;
                let change = |a: &[u8], b: &[u8]| {
                    a.chunks_exact(4)
                        .zip(b.chunks_exact(4))
                        .filter(|(p, q)| p != q)
                        .count()
                };
                let relief = change(&plain, &raised);
                scene.editor.time_of_day = 0.;
                let lit = render(scene, instance, "close-night");
                scene.editor.show_lights = false;
                let dark = render(scene, instance, "close-night-unlit");
                let lighting = change(&lit, &dark);
                eprintln!(
                    "EP1 {instance:08X} close-up relief {relief} pixels, local lights {lighting} pixels"
                );
                assert!(lighting > 0);
                assert!(relief > 0);
                scene.editor.camera = saved;
                scene.editor.show_lights = true;
                scene.editor.time_of_day = 12.;
                scene.editor.show_decals = true;
                assert_eq!(uploaded, scene.painter.uploaded);
            }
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
                .remember(source.clone());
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
    let export = cx
        .debug_bounds("model-export-menu")
        .expect("one model export menu");
    assert!(export.size.width > px(0.) && export.right() <= px(1580.));
    cx.update(|_, cx| {
        let b = &view.read(cx).shell.browser;
        let target = b.model_export().expect("resolved property model");
        assert!(b.slots_ready(&target));
        assert_eq!(target.tgi, b.deck.prop.models[0].1.tgi);
    });
    // Simulate an outstanding metadata read without a timer or a GPU job.
    // Both targets must paint the brand and accept a close before resolution.
    for (lod, button) in [(None, "loading-close"), (Some(2), "loading-back")] {
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                s.shell.browser.deck.loading =
                    Some(super::super::model_loading::Loading::resolving(lod));
                cx.notify();
            })
        });
        cx.run_until_parked();
        let logo = cx.debug_bounds("asset-loading-logo-logo").unwrap();
        let body = cx.debug_bounds("asset-loading").unwrap();
        assert_eq!(logo.size, size(px(64.), px(64.)));
        assert!((body.center().x - logo.center().x).abs() <= px(1.));
        let close = cx.debug_bounds(button).unwrap();
        cx.simulate_click(close.center(), Default::default());
        cx.run_until_parked();
        // GPUI 0.2 retains debug_bounds across reused frames. Read the
        // live request after the hit test instead of querying stale bounds.
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert!(
                s.shell.browser.deck.loading.is_none(),
                "{button} at {close:?}"
            );
            assert!(!s.asset_viewer_open());
            assert_eq!(s.shell.browser.selected.as_ref(), Some(&tgi));
        });
        assert!(cx.debug_bounds("property-viewer").is_some());
    }
    // The mutation queue may be occupied by unrelated work. An error
    // must replace the loader, keep the property selected and allow Back.
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.shell.working = true;
            s.load_preview(
                false,
                Some(0),
                cx,
                |_| Err(super::support::invalid("missing model")),
                |_, _, _| panic!(),
            );
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("loading-back").is_some());
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(s.shell.working);
        assert_eq!(s.shell.browser.selected.as_ref(), Some(&tgi));
        assert!(s.shell.browser.deck.loading.as_ref().unwrap().failed());
    });
    let back = cx.debug_bounds("loading-back").unwrap();
    cx.simulate_click(back.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |s, _| {
            assert!(s.shell.browser.deck.loading.is_none());
            assert!(s.shell.working);
            s.shell.working = false;
        })
    });
    cx.run_until_parked();
    // Inspect synchronous state before the executor has any chance to
    // decode or compile. Esc/Back must invalidate both kinds of request.
    for lod in [None, Some(0), Some(1), Some(2), Some(3)] {
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                assert!(!s.shell.working);
                s.property_viewer(lod, cx);
                assert_eq!(s.asset_viewer_open(), lod.is_none());
                assert!(
                    s.shell.browser.deck.loading.is_some() && s.shell.browser.deck.model.is_none()
                );
                assert!(!s.shell.working);
                assert!(s.shell.browser.model_export().is_none());
                if lod.is_none() {
                    s.close_asset_viewer(cx);
                } else {
                    s.cancel_preview(cx);
                }
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert!(!s.asset_viewer_open() && s.shell.browser.deck.loading.is_none());
            assert!(s.shell.browser.deck.model.is_none());
        });
    }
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
    let refined = cx.debug_bounds("asset-refined").unwrap();
    cx.simulate_click(refined.center(), Default::default());
    cx.run_until_parked();
    for id in [
        "asset-time-slider",
        "asset-power",
        "asset-particles",
        "asset-neon",
        "asset-close",
    ] {
        let bounds = cx.debug_bounds(id).expect(id);
        assert!(
            bounds.size.width > px(0.) && bounds.right() <= px(1580.),
            "{id}: {bounds:?}"
        );
    }
    assert!(cx.debug_bounds("asset-relief").is_none());
    let particles = cx.debug_bounds("asset-particles").unwrap();
    cx.simulate_click(particles.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let m = view.read(cx).shell.browser.deck.model.as_ref().unwrap();
        assert!(m.viewer.animate(false));
        let scene = m.engine.as_ref().unwrap();
        assert!(scene.editor.relief && scene.editor.effect_playback && scene.effects.is_some());
    });
    cx.simulate_click(particles.center(), Default::default());
    cx.run_until_parked();
    let menu = cx.debug_bounds("asset-lod-menu").unwrap();
    cx.simulate_click(menu.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let m = s.shell.browser.deck.model.as_ref().unwrap();
            assert!(m.engine.as_ref().unwrap().editor.relief && !m.viewer.animate(false));
            let session = m.viewer.session.clone().unwrap();
            assert!(session.model_lods[1].is_some());
            s.show_package_scene(session, 1, "LOD2".into(), cx);
            assert!(s.asset_viewer_open() && s.shell.browser.deck.loading.is_some());
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let m = view.read(cx).shell.browser.deck.model.as_ref().unwrap();
        assert_eq!(m.viewer.lod, 1);
        let b = &view.read(cx).shell.browser;
        let current = b.model_export().expect("updated target for LOD2");
        let expected = m.viewer.session.as_ref().unwrap().model_lods[1]
            .as_ref()
            .unwrap();
        assert_eq!(current.package_id, expected.package_id);
        assert_eq!(current.tgi, expected.tgi);
        assert_ne!(current.tgi, b.deck.prop.models[0].1.tgi);
        assert!(!m.white && m.engine.as_ref().unwrap().editor.relief);
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        assert!(!s.asset_viewer_open());
        assert!(s.shell.browser.deck.model.is_none());
        assert_eq!(s.shell.browser.selected().unwrap().1, tgi);
        assert!(s.shell.browser.props.is_some());
    });
    let lod = cx.debug_bounds("property-3d-0").unwrap();
    cx.simulate_click(lod.center(), Default::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = view.read(cx);
        let m = s.shell.browser.deck.model.as_ref().unwrap();
        assert!(!s.asset_viewer_open() && !m.white && m.frame.is_some());
        let target = s.shell.browser.model_export().expect("inline LOD1");
        assert_eq!(target.tgi, s.shell.browser.deck.prop.models[0].1.tgi);
        assert!(s.shell.browser.slots_ready(&target));
        assert!(m.engine.as_ref().unwrap().editor.relief);
    });
}

/// Every rasterized cone pixel must select the marker, even away from its tip.
/// Use a fractional display scale, a nonzero panel origin and a stale live camera.
#[test]
#[ignore = "requires DX12"]
fn asset_cone_pick_matches_displayed_pixels_across_zoom() {
    use glam::{Vec2, Vec3};
    use gpui::{point, px};
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let mut doc = crate::document::Document::scene(
        "cone".into(),
        serde_json::json!({"packagePreview":true, "units":[
            {"kind":"effect","transform":{"matrix":[1,0,0,0,1,0,0,0,1,0,0,0]}}
        ]}),
    )
    .unwrap();
    doc.extent = 48.;
    let mut panel = Panel::from_doc(Some(gpu), doc, "cone".into()).unwrap();
    let scene = panel.engine.as_mut().unwrap();
    let v = &mut panel.viewer;
    let size = Vec2::new(1024., 640.);
    let origin = point(px(29.), px(37.));
    v.logical = size / 1.25;
    v.measurement = Some((origin, v.logical.to_array()));
    scene.editor.asset_preview = true;
    scene.editor.white_model = false;
    for (zoom, pitch, label) in [
        (0.25, 1.18, "far"),
        (1., 1.18, "regular"),
        (4., 1.18, "near"),
        (5., 0.1, "above"),
    ] {
        let camera = &mut scene.editor.camera;
        camera.pitch = pitch;
        camera.yaw = 0.1;
        camera.pivot = Vec3::Z * 1.25 / 48.;
        camera.perspective = true;
        camera.zoom = zoom;
        scene.editor.show_effects = false;
        let off = render(scene, 0, "off");
        scene.editor.show_effects = true;
        let on = render(scene, 0, label);
        v.record_frame(scene, size);
        let mut total = 0;
        let mut missed = 0;
        for (i, (a, b)) in off.chunks_exact(4).zip(on.chunks_exact(4)).enumerate() {
            if a == b {
                continue;
            }
            total += 1;
            let xy = (Vec2::new((i % 1024) as f32, (i / 1024) as f32) + 0.5) / 1.25;
            v.selected = None;
            v.pick(origin + point(px(xy.x), px(xy.y)), Default::default());
            missed += usize::from(v.selected != Some(0));
        }
        eprintln!("{label}: {missed} missed of {total} cone pixels");
        assert!(total > 5);
        assert_eq!(missed, 0);
    }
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
    for kind in ["Point", "Line", "Spot"] {
        assert_eq!(
            coverage(kind, false, false, 1.),
            (0, 0, 0),
            "{kind} body in detailed view"
        );
    }
    eprintln!(
        "Volume {beam:?}, dimmed {weak:?}, guide {shell:?}, hidden {hidden:?}, line {line:?}"
    );
    assert!(beam.0 > beam.1 && beam.1 > 0 && beam.2 > weak.2 && weak.2 > 0);
    assert!(shell.0 > shell.1 && shell.1 > 0);
    assert_eq!(hidden, (0, 0, 0));
    assert!(line.0 >= 12 && line.0 == line.1);
}

#[test]
#[ignore = "requires DX12 and OPENSCP_DESKTOP_GRAPHICS next to the original Game package"]
fn building_motion_from_game_changes_only_the_requested_pose() {
    let path = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap())
        .with_file_name("SimCity_Game.package");
    let app = services();
    let id = app
        .block_on(package::open_package(
            &app.state,
            package::OpenPackageRequest {
                path: path.display().to_string(),
            },
        ))
        .unwrap()
        .package
        .package_id;
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    for instance in [0x34E0_E232, 0x5607_DF24] {
        let prepared = asset_scene::read(
            app.clone(),
            id,
            Tgi {
                type_id: sc_properties::PROPERTY_RESOURCE_TYPE,
                group: 0x40E1_C000,
                instance,
            },
            &[],
        )
        .unwrap();
        let session = &prepared.session;
        let lod = asset_scene::first_lod(session);
        let (doc, motion) = asset_scene::load_with_motion(&app, id, session, lod).unwrap();
        let mut panel = Panel::from_doc(Some(gpu.clone()), doc, format!("{instance:08X}")).unwrap();
        super::motion::prepare(&mut panel, motion);
        assert!(
            panel.viewer.motion.available(),
            "{instance:08X}: no valid animation"
        );
        assert!(!panel.viewer.motion.enabled());
        assert!(!panel.viewer.motion.playing());
        assert_eq!(panel.viewer.motion.sample(), None);
        let scene = panel.engine.as_mut().unwrap();
        scene.editor.camera = panel.camera;
        scene.editor.asset_preview = true;
        // The default orbit sees the back wall of this delivery garage.
        // Face its door, then hold this exact camera through every pose.
        if instance == 0x5607_DF24 {
            scene.editor.camera.yaw += std::f32::consts::PI;
        }
        scene.editor.neon_anim = false;
        scene.editor.effect_playback = false;
        scene.editor.time_of_day = 12.;
        for (white, mode) in [(true, "default"), (false, "refined")] {
            scene.editor.white_model = white;
            scene.pose = None;
            let base = render(scene, instance, &format!("{mode}-still"));
            scene.pose = Some((0, 0.));
            let first = render(scene, instance, &format!("{mode}-begin"));
            let mut changed = 0;
            for (name, ratio) in [("quarter", 0.25), ("half", 0.5), ("end", 1.)] {
                scene.pose = Some((0, ratio));
                let next = render(scene, instance, &format!("{mode}-{name}"));
                changed = changed.max(
                    first
                        .chunks_exact(4)
                        .zip(next.chunks_exact(4))
                        .filter(|(a, b)| a != b)
                        .count(),
                );
            }
            scene.pose = None;
            let reset = render(scene, instance, &format!("{mode}-reset"));
            eprintln!(
                "building_motion {instance:08X} {mode} changed_pixels={changed} reset={}",
                reset == base
            );
            assert!(
                changed > 0,
                "{instance:08X}: clip had no visible deformation"
            );
            assert!(
                reset == base,
                "{instance:08X}: did not restore the static mesh"
            );
        }
    }
}

pub(in crate::ui::shell::packages) fn actor_frames(panel: &mut Panel, variant: u32) -> Vec<u8> {
    assert!(!panel.white && panel.viewer.motion.playing());
    let scene = panel.engine.as_mut().unwrap();
    scene.editor.camera = panel.camera;
    panel.viewer.apply(&mut scene.editor, false);
    scene.editor.white_model = false;
    if let crate::document::Content::Scene {
        building: Some(model),
        ..
    } = &scene.editor.doc.content
    {
        for (index, part) in model.parts.iter().enumerate() {
            let texture = part.texture.as_ref().unwrap();
            let (lo, hi) = texture.uv.iter().fold(
                ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]),
                |(l, h), uv| {
                    (
                        [l[0].min(uv[0]), l[1].min(uv[1])],
                        [h[0].max(uv[0]), h[1].max(uv[1])],
                    )
                },
            );
            eprintln!(
                "Actor {variant} part {index}: {} triangles UV {lo:?}..{hi:?}",
                part.range.len() / 3
            );
            if let Some(path) = std::env::var_os("OPENSCP_VIEWER_TEST") {
                let path = PathBuf::from(path);
                std::fs::create_dir_all(&path).unwrap();
                texture
                    .image
                    .save(path.join(format!("{variant:08X}-actor-map-{index}.png")))
                    .unwrap();
            }
        }
    }
    render(scene, variant, "actor-bind");
    scene.pose = Some((0, 0.));
    let before = render(scene, variant, "actor-start");
    scene.pose = Some((0, 0.37));
    let after = render(scene, variant, "actor-moving");
    let changed = before
        .chunks_exact(4)
        .zip(after.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    scene.editor.camera.yaw += std::f32::consts::PI;
    render(scene, variant, "actor-reverse");
    eprintln!("Actor {variant}: {changed} changed pixels");
    assert!(changed > 0);
    before
}

#[test]
#[ignore = "requires DX12, OPENSCP_DESKTOP_GRAPHICS and adjacent original packages"]
fn source_lot_first_load_and_reopen_use_graphics_parents_and_state_placement() {
    let path = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let app = services();
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let id = app
        .block_on(package::open_package(
            &app.state,
            package::OpenPackageRequest {
                path: path
                    .with_file_name("SimCityDataEP1.package")
                    .display()
                    .to_string(),
            },
        ))
        .unwrap()
        .package
        .package_id;
    for (instance, center) in [
        (0xB35E_9D68, [10., 15.]),
        (0x6579_34AC, [7.5, 22.]),
        (0x9004_7206, [0., -24.5]),
        (0x2F0F_5C25, [0., -12.]), // explicit placement
    ] {
        let mut first = None;
        for pass in 0..2 {
            let tgi = Tgi {
                type_id: sc_properties::PROPERTY_RESOURCE_TYPE,
                group: 0x42E1_C000,
                instance,
            };
            let prepared = asset_scene::read(app.clone(), id, tgi, &[]).unwrap();
            let s = &prepared.session;
            assert_eq!(s.lot_colors_authored, [true; 4], "{instance:08X}");
            if instance == 0xB35E_9D68 {
                // 40E1C000:664C4FF3 contains these colors. The same instance
                // in the 48E0C000 script group has no ground material.
                assert_eq!(s.lot_colors.map(|c| c[3]), [7, 1, 1, 7]);
                assert_eq!(s.units.len(), 120);
            }
            assert_eq!(s.document.placement.is_some(), instance == 0x2F0F_5C25);
            let doc = asset_scene::load(&app, id, s, asset_scene::first_lod(s)).unwrap();
            let crate::document::Content::Scene {
                floor: Some(floor), ..
            } = &doc.content
            else {
                panic!("missing floor {instance:08X}");
            };
            assert!(doc.lot_atlas.is_some());
            assert_eq!(&floor.axes[2][..2], &center, "{instance:08X}");
            let mut panel =
                Panel::from_doc(Some(gpu.clone()), doc, format!("{instance:08X}")).unwrap();
            let scene = panel.engine.as_mut().unwrap();
            scene.editor.camera = crate::edit::Camera::default();
            scene.editor.camera.zoom = 1.0;
            scene.editor.asset_preview = true;
            scene.editor.show_decals = false;
            for white in [true, false] {
                scene.editor.white_model = white;
                let pixels = render(scene, instance, &format!("lot-{white}-{pass}"));
                if !white {
                    if let Some(expected) = &first {
                        assert!(&pixels == expected, "changed after reopen {instance:08X}");
                    } else {
                        first = Some(pixels);
                    }
                }
            }
        }
    }
}

#[test]
#[ignore = "requires DX12 and the original Graphics, Game and EP1 packages"]
fn source_lot_render_audit() {
    let path = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let app = services();
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    for (name, group, instance) in [
        ("SimCityDataEP1", 0x42E1_C000, 0xB2A1_A9D7),
        ("SimCity_Game", 0x40E1_C000, 0x1EEB_1BAF),
        ("SimCity_Game", 0x40E1_C000, 0xBCDE_1903),
        ("SimCity_Game", 0x40E1_C000, 0xBCE4_D544),
        ("SimCity_Graphics", 0x43E1_C000, 0x3810_3017),
        ("SimCity_Graphics", 0x43E1_C000, 0xA491_D541),
    ] {
        let id = app
            .block_on(package::open_package(
                &app.state,
                package::OpenPackageRequest {
                    path: path
                        .with_file_name(format!("{name}.package"))
                        .display()
                        .to_string(),
                },
            ))
            .unwrap()
            .package
            .package_id;
        let tgi = Tgi {
            type_id: sc_properties::PROPERTY_RESOURCE_TYPE,
            group,
            instance,
        };
        let prepared = asset_scene::read(app.clone(), id, tgi, &[]).unwrap();
        let s = &prepared.session;
        let doc = asset_scene::load(&app, id, s, asset_scene::first_lod(s)).unwrap();
        let crate::document::Content::Scene {
            floor: Some(floor), ..
        } = &doc.content
        else {
            panic!("Missing floor for {instance:08X}")
        };
        let [x, y, center] = floor.axes;
        let margin = floor.preview_margin;
        match instance {
            0xB2A1_A9D7 => {
                // A generic inherited matrix exists. Preserve the parsed source.
                assert_eq!(
                    &s.document.placement.as_ref().unwrap().matrix[9..11],
                    &[0., 4.]
                );
                assert_eq!(&center[..2], &[-1., -26.]);
                assert_eq!(margin, [0.; 4]);
            }
            0x1EEB_1BAF => assert_eq!(&center[..2], &[-8., 0.]),
            0xBCDE_1903 | 0xBCE4_D544 => {
                assert_eq!([x[0], y[1]], [96., 96.]);
                assert!((center[1] - 8.829).abs() < 0.01, "{instance:08X} {center:?}");
                assert!((margin[1] * 96. - 21.5).abs() < 0.01);
            }
            0x3810_3017 => {
                assert_eq!([x[0], s.viewer_lot_check.unwrap().parcel[0]], [24., 48.]);
                assert_eq!(center[0], -10.);
                assert!(margin[2] > 0.8);
            }
            _ => {
                assert_eq!(s.document.lot_size, Some([8., 48.]));
                assert_eq!(x[0], 48.);
            }
        }
        let mut panel = Panel::from_doc(Some(gpu.clone()), doc, format!("{instance:08X}")).unwrap();
        let scene = panel.engine.as_mut().unwrap();
        scene.editor.camera = crate::edit::Camera::default();
        scene.editor.camera.zoom = 1.;
        scene.editor.asset_preview = true;
        scene.editor.show_decals = false;
        for white in [true, false] {
            scene.editor.white_model = white;
            render(scene, instance, if white { "white" } else { "full" });
        }
    }
}

#[test]
#[ignore = "requires DX12 and the original Graphics and EP1 packages"]
fn package_selected_effect_atlas_and_annotations() {
    use super::{Locale, Page, Palette, Studio, apply_controls};
    use gpui::{AppContext, TestAppContext, VisualTestContext, px, size};
    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let b = cx.debug_bounds(selector).expect(selector);
        cx.simulate_click(b.center(), Default::default());
        cx.run_until_parked();
    }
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
        group: 0x61F0_C000,
        instance: 0xDB69_F21C,
    };
    let mut test = TestAppContext::single();
    test.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let mut handle = None;
    let (_, cx) = test.add_window_view(|w, cx| {
        let root = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.startup.dismiss();
            s.shell.services = Some(app.clone());
            s.shell.page = Page::Packages;
            s.shell.browser.workspace.remember(source.clone());
            s.shell.browser.current = Some(source);
            s
        });
        handle = Some(root.clone());
        gpui_component::Root::new(root, w, cx)
    });
    let view = handle.unwrap();
    cx.simulate_resize(size(px(1480.), px(900.)));
    cx.update(|_, cx| view.update(cx, |s, cx| s.inspect(tgi.clone(), 0, true, cx)));
    cx.run_until_parked();
    click(cx, "property-viewer");
    let select = |cx: &mut VisualTestContext, index: Option<usize>| {
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                let m = s.shell.browser.deck.model.as_mut().unwrap();
                m.viewer.tab = 2;
                m.viewer.select(index);
                if index.is_some() {
                    assert_eq!(m.viewer.tab, 0);
                }
                cx.notify();
            })
        });
        cx.run_until_parked();
    };
    select(cx, Some(63));
    assert!(cx.debug_bounds("particle-atlas").is_some());
    click(cx, "asset-tag-trigger");
    click(cx, "asset-tag-input");
    cx.simulate_keystrokes("g l o w enter");
    cx.run_until_parked();
    click(cx, "asset-tag-note");
    cx.simulate_keystrokes("p u l s e");
    cx.run_until_parked();
    click(cx, "asset-tag-create");
    let annotations = || {
        use openscp_app::effect_annotations::{
            EffectAnnotationTgiRequest, effect_annotations_for_effect,
        };
        app.block_on(effect_annotations_for_effect(
            &app.state,
            EffectAnnotationTgiRequest {
                type_id: 0,
                group_id: 0,
                instance: 0xC123_81AC,
            },
        ))
        .unwrap()
    };
    cx.update(|_, cx| assert!(view.read(cx).failed.is_none()));
    let items = annotations();
    assert_eq!(items.len(), 1);
    let note = &items[0];
    assert_eq!(note.tag, "glow");
    assert_eq!(note.note, "pulse");
    assert_eq!(note.source_type_id, Some(tgi.type_id));
    assert_eq!(note.source_group_id, Some(tgi.group));
    assert_eq!(note.source_instance, Some(tgi.instance));
    select(cx, None);
    cx.update(|_, cx| {
        let viewer = &view.read(cx).shell.browser.deck.model.as_ref().unwrap().viewer;
        assert!(viewer.selected.is_none());
        assert_eq!(viewer.tab, 2);
    });
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.language = Locale(true);
            cx.notify();
        })
    });
    select(cx, Some(63));
    assert!(cx.debug_bounds("particle-atlas").is_some());
    click(cx, format!("asset-tag-delete-{}", note.id).leak());
    assert!(annotations().is_empty());
}

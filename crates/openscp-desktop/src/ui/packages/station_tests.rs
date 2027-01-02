//! Station records from SimCityDataEP1. Exercise the property service,
//! inline actor preview, full appearance and a real skeletal animation frame.
use super::{Card, Tgi, actor_links, actor_visual, model, package, px, resolve, rows};
use gpui::{TestAppContext, VisualTestContext};

#[test]
#[ignore = "requires DX12 and OPENSCP_DESKTOP_GRAPHICS next to EP1, App, Game and Graphics"]
fn station_actor_entry_and_animation() {
    let app = model::asset_pixels::services();
    let graphics = std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let gpu = pollster::block_on(crate::gpu::Gpu::new()).unwrap();
    for (instance, count, actor_id, template) in [
        (0xB3F5_38AA, 47, 0x8017_FCE5, 0xACCC_D1D5),
        (0xBCB2_03F3, 1, 0xE9A8_A25C, 0xACCC_D1D5),
        (0x779E_0D74, 46, 0x5286_9177, 0xACCC_D1D7),
    ] {
        let source = app
            .block_on(package::open_package(
                &app.state,
                package::OpenPackageRequest {
                    path: graphics
                        .with_file_name("SimCityDataEP1.package")
                        .display()
                        .to_string(),
                },
            ))
            .unwrap();
        let id = source.package.package_id;
        let tgi = Tgi {
            type_id: rows::PROP,
            group: 0x61F0_E800,
            instance,
        };
        let props = app
            .block_on(package::read_property_preview(
                &app.state,
                package::ReadPropertyPreviewRequest {
                    package_id: id,
                    tgi: tgi.clone(),
                    lang: Some("zh-CN".into()),
                },
            ))
            .unwrap();
        let Some(Card::ResourceEntry { scene, .. }) = &props.card else {
            panic!("station {instance:08X} did not enter the scene card");
        };
        assert!(scene.recognized);
        assert_eq!(scene.actors.len(), count);
        let actor = &scene.actors[0];
        assert_eq!(actor.id, actor_id);
        assert_eq!(actor.templates[0].instance_id, template);
        let links = actor_links(actor);
        assert!(!links.iter().any(|key| key.instance == 0x2CA3_3BDB));
        let chain = resolve(&app, id, links).unwrap();
        assert!(chain.steps.iter().any(|step| step.parts.is_some()));
        if count > 1 {
            assert_eq!(chain.models[0].tgi.instance, 0x66BE_4E6E);
        }
        let (doc, look) = actor_visual::load(&app, id, actor, &chain, 0, 0).unwrap();
        let mut panel = model::Panel::from_doc(Some(gpu.clone()), doc, "Station".into()).unwrap();
        look.attach(&mut panel);
        model::asset_pixels::actor_frames(&mut panel, instance);
        let mut test = TestAppContext::single();
        let (view, cx) = crate::ui::shell::packages::headless::fixture(&mut test);
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                s.shell.working = false;
                s.shell.services = Some(app.clone());
                s.gpu = Some(gpu.clone());
                let b = &mut s.shell.browser;
                b.current = Some(source);
                b.selected = Some(tgi);
                b.workspace.preview_mode = true;
                s.present_property(props, cx);
                cx.notify();
            })
        });
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, name: &'static str| {
            let bounds = cx.debug_bounds(name).expect(name);
            assert!(bounds.size.width > px(0.) && bounds.size.height > px(0.));
            cx.simulate_click(bounds.center(), Default::default());
            cx.run_until_parked();
        };
        let entry = cx
            .debug_bounds("station-preview-0")
            .expect("station preview entry");
        assert!(
            entry.origin.y < px(550.),
            "first actor below fold: {entry:?}"
        );
        click(cx, "station-preview-0");
        assert!(cx.debug_bounds("actor-appearance").is_some());
        cx.update(|_, cx| {
            let d = &view.read(cx).shell.browser.deck;
            assert_eq!(d.prop.actors.open, Some(0));
            assert!(!d.prop.actors.enhanced);
            if count > 1 {
                // The standalone RW4 is painted before the assembled actor.
                // A mounted panel alone does not prove that the first frame succeeded.
                assert!(d.loading.is_none());
                let model = d.model.as_ref().unwrap();
                assert!(model.white);
                assert_eq!(model.name, "0x66BE4E6E");
                let frame = model.test_frame_png();
                if let Some(dir) = std::env::var_os("OPENSCP_VIEWER_TEST") {
                    let path = std::path::PathBuf::from(dir);
                    std::fs::create_dir_all(&path).unwrap();
                    std::fs::write(path.join(format!("{instance:08X}-station.png")), frame)
                        .unwrap();
                }
            }
        });
        click(cx, "actor-appearance");
        cx.update(|_, cx| {
            let d = &view.read(cx).shell.browser.deck;
            assert!(d.prop.actors.enhanced);
            assert!(d.prop.actors.look.is_some());
            assert!(!d.model.as_ref().unwrap().white);
        });
        assert!(cx.debug_bounds("actor-native-canvas").is_some());
        click(cx, "actor-appearance");
        cx.update(|_, cx| {
            let d = &view.read(cx).shell.browser.deck;
            assert!(!d.prop.actors.enhanced);
            assert!(d.prop.actors.look.is_none());
            assert!(d.model.as_ref().is_none_or(|m| m.white));
        });
        click(cx, "prop-switch");
        // GPUI TestPlatform retains selectors of detached elements.
        // Verify ownership and the live card state, as vehicle_card does.
        cx.update(|_, cx| {
            let d = &view.read(cx).shell.browser.deck;
            assert!(!d.prop.specialized && !d.prop.actor_open());
            assert!(d.prop.actors.open.is_none() && d.prop.actors.ticket.is_none());
            assert!(d.loading.is_none() && d.model.is_none());
        });
    }
}

//! Test the same selection, inherited appearance, authored geometry and
//! renderer as the property card, without a window or a live game.
use super::document;
use crate::{document::Content, edit::Editor, gpu::Gpu, tests::read_frame};
use base64::Engine;
use std::{path::PathBuf, sync::Arc};
use wgpu as w;

#[test]
#[ignore = "requires DX12, OPENSCP_DESKTOP_GRAPHICS, Game and EP1 packages"]
fn real_road_supports_resolve_six_slots_and_reach_pixels() {
    let path = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let game = dbpf::Package::open(path.with_file_name("SimCity_Game.package")).unwrap();
    let ep = dbpf::Package::open(path.with_file_name("SimCityDataEP1.package")).unwrap();
    let graphics = dbpf::Package::open(path).unwrap();
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    #[cfg(windows)]
    assert_eq!(gpu.adapter.get_info().backend, w::Backend::Dx12);
    let size = [1024, 640];
    let target = gpu.device.create_texture(&w::TextureDescriptor {
        label: Some("road-support-readback"),
        size: w::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: w::TextureFormat::Bgra8UnormSrgb,
        usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    for (source, id, support, albedo, dimensions) in [
        (&ep, 0x942625F9, 0xA1010791, 0x662B89D4, (128, 128)),
        (&game, 0xDC6C325F, 0x62E0555F, 0xB7AADF48, (256, 512)),
    ] {
        let assets =
            sc_properties::map_assets::road_appearance(source, 0x09558B7E, id, &[&game, &graphics])
                .unwrap();
        let maps = assets.prop_materials.get(&support).unwrap();
        assert_eq!(maps.diffuse.dimensions(), dimensions);
        assert!(
            maps.normal.is_some()
                && maps.specular.is_some()
                && maps.cabin.is_some()
                && maps.control.is_some()
                && maps.palette.is_some()
        );
        let expected = sc_properties::map_assets::texture_png(&[source], albedo).unwrap();
        assert_eq!(assets.models[&support].diffuse_png_base64, expected);
        let material = maps.clone();
        let mut ed = Editor::new(document(assets, id).unwrap());
        ed.camera.pitch = 1.28;
        ed.camera.yaw = 0.33;
        let paint = |ed: &mut Editor, label: &str| {
            let mut painter = gpu.prepare_preview(&ed.doc, None).unwrap();
            painter
                .draw(&gpu, ed, size, &target.create_view(&Default::default()))
                .unwrap();
            let mut frame = read_frame(&gpu, &target, target.size());
            for p in frame.chunks_exact_mut(4) {
                p.swap(0, 2)
            }
            if let Some(folder) = std::env::var_os("OPENSCP_VIEWER_TEST") {
                let folder = PathBuf::from(folder);
                std::fs::create_dir_all(&folder).unwrap();
                image::save_buffer(
                    folder.join(format!("{id:08X}-support-{label}.png")),
                    &frame,
                    size[0],
                    size[1],
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
            frame
        };
        let detailed = paint(&mut ed, "detailed");
        let Content::Mesh(m) = &mut ed.doc.content else {
            panic!()
        };
        let support_texture = m
            .parts
            .iter_mut()
            .filter_map(|p| p.texture.as_mut())
            .find(|t| {
                t.vehicle
                    .as_ref()
                    .is_some_and(|maps| Arc::ptr_eq(maps, &material))
            })
            .unwrap();
        assert!(support_texture.vehicle.is_some());
        assert!(
            support_texture
                .uv
                .iter()
                .any(|p| *p != support_texture.uv[0])
        );
        // Restore the embedded image from the same RW4 for only the support.
        // A difference elsewhere in the deck cannot satisfy this comparison.
        let embedded = sc_properties::map_assets::model(source, support).unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(embedded.diffuse_png_base64)
            .unwrap();
        let image = image::load_from_memory(&bytes).unwrap().into_rgba8();
        assert_eq!(image.dimensions(), (2, 2));
        assert!(image.as_raw().iter().all(|b| *b == 255));
        support_texture.vehicle = None;
        support_texture.image = Arc::new(image);
        let old = paint(&mut ed, "placeholder");
        let changed = detailed
            .chunks_exact(4)
            .zip(old.chunks_exact(4))
            .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 20))
            .count();
        eprintln!(
            "Road {id:08X} support {support:08X}, six slots, {dimensions:?} diffuse, {changed} corrected pixels"
        );
        assert!(changed > 48, "no visible support change");
    }
}

#[cfg(all(feature = "overview-tests", feature = "shell-smoke", debug_assertions))]
#[test]
#[ignore = "requires DX12 and the original App, Game, Graphics and EP1 packages"]
fn package_road_appearance_first_frame_back_and_reopen() {
    use super::{Tgi, model, package, rows};
    use gpui::{TestAppContext, VisualTestContext, px, size};
    let app = model::asset_pixels::services();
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
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let mut test = TestAppContext::single();
    let (view, cx) = crate::ui::shell::packages::headless::fixture(&mut test);
    cx.simulate_resize(size(px(720.), px(570.)));
    cx.update(|_, cx| {
        view.update(cx, |s, _| {
            s.shell.working = false;
            s.shell.services = Some(app);
            s.shell.browser.current = Some(source);
            s.gpu = Some(gpu);
        })
    });
    let click = |cx: &mut VisualTestContext, id: &'static str| {
        let bounds = cx.debug_bounds(id).expect(id);
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    };
    for instance in [0xD666_A61D, 0x9426_25F9, 0xD666_A61D] {
        let tgi = Tgi {
            type_id: rows::PROP,
            group: 0x0955_8B7E,
            instance,
        };
        cx.update(|_, cx| view.update(cx, |s, cx| s.inspect(tgi.clone(), 0, true, cx)));
        cx.run_until_parked();
        click(cx, "road-3d");
        cx.update(|_, cx| {
            let s = view.read(cx);
            let deck = &s.shell.browser.deck;
            assert!(!s.shell.working && s.failed.is_none(), "{:?}", s.failed);
            assert!(
                deck.loading.is_none(),
                "road {instance:08X}: {:?}",
                deck.loading.as_ref().and_then(|v| v.error())
            );
            let frame = deck.model.as_ref().expect("road preview").test_frame_png();
            let rgba = image::load_from_memory(&frame).unwrap().to_rgba8();
            let background = rgba.get_pixel(0, 0);
            assert!(rgba.pixels().filter(|p| *p != background).count() > 100);
            if let Some(folder) = std::env::var_os("OPENSCP_VIEWER_TEST") {
                let folder = PathBuf::from(folder);
                std::fs::create_dir_all(&folder).unwrap();
                std::fs::write(folder.join(format!("{instance:08X}-road.png")), frame).unwrap();
            }
        });
        click(cx, "pkg-model-back");
        cx.update(|_, cx| {
            let b = &view.read(cx).shell.browser;
            assert!(b.deck.model.is_none() && b.deck.loading.is_none());
            assert_eq!(b.selected.as_ref(), Some(&tgi));
        });
    }
}

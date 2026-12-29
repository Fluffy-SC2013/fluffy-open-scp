use super::*;
use crate::edit::LotAction;
use wgpu as w;

#[test]
#[ignore = "requires a Windows DirectX 12 adapter"]
fn atlas_tint_base_tile_and_live_outlines() {
    let root = project_dir("lot-atlas");
    std::fs::write(root.join("package.json"), r#"{"mod_type":"assets"}"#).unwrap();
    let mut ed = Editor::new(Document::painted_lot(&root, [16., 16.]).unwrap());
    assert_eq!(ed.doc.size, [256, 256]);
    ed.camera.zoom = 1.;
    let sheet = image::RgbaImage::from_fn(16, 16, |x, y| {
        image::Rgba([32 + x as u8 / 4 * 40, 24 + y as u8 / 4 * 36, 200, 255])
    });
    ed.doc.lot_atlas = Some(crate::lot_preview::Atlas::new(sheet).into());
    ed.lot_action(LotAction::Use(0));
    ed.lot_action(LotAction::Color([64, 128, 200]));
    let Content::Texture(mask) = &mut ed.doc.content else {
        unreachable!()
    };
    for (i, rgba) in mask.chunks_exact_mut(4).enumerate() {
        if (64..192).contains(&(i % 256)) || i % 256 == 32 {
            rgba[0] = 255;
        }
    }
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let mut painter = gpu.prepare(&ed.doc).unwrap();
    ed.geometry_dirty = false;
    ed.dirty = None;
    let size = w::Extent3d {
        width: 256,
        height: 256,
        depth_or_array_layers: 1,
    };
    let target = gpu.device.create_texture(&w::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: painter.format(),
        usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let upload = painter.uploaded;
    let mut frame = |ed: &mut Editor| {
        painter.draw(&gpu, ed, [256, 256], &view).unwrap();
        assert_eq!(upload, painter.uploaded);
        let rgba = read_frame(&gpu, &target, size);
        move |x: usize| {
            let i = (128 * 256 + x) * 4;
            [rgba[i + 2], rgba[i + 1], rgba[i]]
        }
    };
    let first = frame(&mut ed);
    assert_eq!(first(16), [32, 96, 200]);
    assert_eq!(first(64), [16, 24, 255]);
    ed.lot_action(LotAction::Pattern(5, false));
    ed.lot_action(LotAction::Pattern(3, true));
    let second = frame(&mut ed);
    assert_eq!(second(16), [152, 96, 200]);
    assert_eq!(second(64), [36, 60, 255]);
    ed.lot_action(LotAction::Raised(true));
    let raised = frame(&mut ed);
    // The very narrow stripe must survive while each inner edge becomes
    // a distinct curb. Unaffected material must stay byte-identical.
    assert_eq!(raised(32), second(32));
    assert_ne!(raised(64), second(64));
    assert_ne!(raised(63), second(63));
    assert_eq!(raised(90), second(90));
    ed.history(false);
    assert_eq!(frame(&mut ed)(64), second(64));
}

#[test]
#[ignore = "requires a Windows DirectX 12 adapter"]
fn authored_scene_ground_uses_inverse_placement_and_remains_resident() {
    use wgpu as w;
    let root = project_dir("scene-painted");
    std::fs::write(root.join("package.json"), r#"{"mod_type":"assets"}"#).unwrap();
    let scene = json!({"$schema":"openscp.lot-asset/1","lot":{"placement":[1,0,0,0,1,0,0,0,1,0,5,0],"size":[16,6]},"units":[{"kind":"light","transform":{"matrix":[1,0,0,0,1,0,0,0,1,0,0,0]}}]});
    let path = root.join("asset.lot.json");
    std::fs::write(&path, scene.to_string()).unwrap();
    let (mut paint, _, mut mask) = openscp_project::lot::Ground::open(&root, [32., 32.]).unwrap();
    paint.meta["slots"][0] = json!(true);
    paint.meta["colors"][0] = json!([92, 160, 78, 0]);
    paint.applied = true;
    for texel in mask.chunks_exact_mut(4) {
        texel[0] = 255;
    }
    paint.save(&mask).unwrap();
    let super::super::document::Loaded::Doc(mut doc) =
        super::super::document::open(&path, Open::Auto).unwrap()
    else {
        unreachable!()
    };
    crate::scene_floor::attach(&mut doc, &root, None, "", &Default::default()).unwrap();
    let mut ed = Editor::new(doc);
    ed.camera.zoom = 1.;
    ed.show_units = false;
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let mut painter = gpu.prepare(&ed.doc).unwrap();
    ed.geometry_dirty = false;
    ed.dirty = None;
    let size = w::Extent3d {
        width: 256,
        height: 256,
        depth_or_array_layers: 1,
    };
    let target = gpu.device.create_texture(&w::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: painter.format(),
        usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let bytes = painter.uploaded;
    let mut frame = |ed: &mut Editor| {
        assert!(painter.changed(ed, [256, 256]));
        painter.draw(&gpu, ed, [256, 256], &view).unwrap();
        assert_eq!(painter.uploaded, bytes);
        read_frame(&gpu, &target, size)
    };
    let image = frame(&mut ed);
    let color = |x: usize, y: usize| {
        let i = (y * 256 + x) * 4;
        [image[i + 2], image[i + 1], image[i]]
    };
    assert_eq!(color(128, 168), [92, 160, 78]);
    assert_ne!(color(128, 88), [92, 160, 78]);
    assert_ne!(color(16, 168), [92, 160, 78]);
    ed.show_ground = false;
    assert_ne!(frame(&mut ed), image);
    ed.show_ground = true;
    assert_eq!(frame(&mut ed), image);
}

use super::{Gpu, Shot, Vec2, border, grid, stitch};
use crate::{
    document::Document,
    edit::{Editor, Tool},
    gpu::Painter,
};
use image::RgbaImage;
use wgpu as w;

#[test]
fn studio_map_edge_only_external_tiles_and_exact_lod_vertices() {
    for step in [1, 4, 16] {
        let (indices, count) = grid(step);
        let (surface, edge) = indices.split_at(count as usize);
        assert_eq!(surface.len() as u32, 6 * (256 / step).pow(2));
        assert!(surface.iter().all(|&i| i < 257 * 257));
        assert_eq!(edge.len() as u32, 6 * 256 / step);
        for (i, tri) in edge.chunks_exact(6).enumerate() {
            let a = 2 * i as u32 * step;
            let b = a + 2 * step;
            assert_eq!(tri, [a, b, a + 1, b, b + 1, a + 1]);
        }
    }
    for n in [1, 2, 4, 16] {
        let mut counts = vec![0; (n * n) as usize];
        for side in 0..4 {
            for i in 0..n {
                counts[border(side, i, n) as usize] += 1;
            }
        }
        for y in 0..n {
            for x in 0..n {
                let borders = [x == 0, x + 1 == n, y == 0, y + 1 == n]
                    .into_iter()
                    .filter(|v| *v)
                    .count();
                assert_eq!(counts[(y * n + x) as usize], borders);
            }
        }
    }
    assert_eq!(stitch(4, 3, &[0, 1, 0, 2, 0, 1, 0, 2, 0]) >> 17, 0b10100101);
    assert_eq!(stitch(4, 3, &[0, 1, 0, 2, 2, 1, 0, 2, 0]), 0);
}

fn save(frame: &RgbaImage, name: &str) {
    if let Some(dir) = std::env::var_os("OPENSCP_EDGE_SHOTS") {
        let mut image = frame.clone();
        for p in image.pixels_mut() {
            p.0.swap(0, 2);
        }
        image
            .save(std::path::PathBuf::from(dir).join(format!("{name}.png")))
            .unwrap();
    }
}

#[test]
#[ignore = "requires a graphics adapter"]
fn studio_map_edge_height_brush_and_undo() {
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let mut doc = Document::height(
        "cut".into(),
        128,
        (0..128 * 128)
            .map(|i| (17408. + 3800. * (i as f32 % 128. * 0.18).sin()) as u16)
            .collect(),
    );
    doc.extent = 4096.;
    doc.scale = 32.;
    let mut ed = Editor::new(doc);
    ed.camera.pitch = 1.2;
    ed.camera.zoom = 0.69;
    let format = w::TextureFormat::Bgra8UnormSrgb;
    let mut painter = Painter::new(&gpu, format, &ed).unwrap();
    let texture = gpu.device.create_texture(&w::TextureDescriptor {
        label: None,
        size: w::Extent3d {
            width: 768,
            height: 768,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format,
        usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target = texture.create_view(&Default::default());
    let mut draw = |ed: &mut Editor| {
        painter.draw(&gpu, ed, [768; 2], &target).unwrap();
        RgbaImage::from_raw(
            768,
            768,
            crate::tests::read_frame(&gpu, &texture, texture.size()),
        )
        .unwrap()
    };
    let base = draw(&mut ed);
    save(&base, "height-base");
    let floor = glam::Vec3::new(0., -0.5, (-1024. - ed.doc.sea) / ed.doc.extent);
    let y = ((1.
        - ed.camera
            .matrix(Vec2::splat(768.))
            .transform_point3(floor)
            .y)
        * 384.)
        .round() as u32;
    let bg = base.get_pixel(0, 0);
    for x in 140..628 {
        assert_eq!(base.get_pixel(x, y + 1), bg);
        let px = base.get_pixel(x, y - 3);
        assert_ne!(px, bg);
        assert!(
            px.0[..3].iter().all(|&v| (20..60).contains(&v)),
            "{x} {y} {px:?}"
        );
    }
    ed.tool = Tool::Raise;
    ed.power = 180;
    ed.radius = 22;
    let center = Vec2::new(64., 0.5);
    ed.line(center, center);
    ed.finish();
    ed.tool = Tool::Pan;
    let raised = draw(&mut ed);
    save(&raised, "height-brush");
    let changed = (y - 23..y - 4)
        .flat_map(|j| (356..412).map(move |i| (i, j)))
        .filter(|&(i, j)| base.get_pixel(i, j) != raised.get_pixel(i, j))
        .count();
    eprintln!("edge brush changed {changed} cut pixels");
    assert!(changed > 100);
    for x in 140..628 {
        assert_eq!(raised.get_pixel(x, y + 1), bg);
    }
    ed.history(false);
    assert!(base.as_raw() == draw(&mut ed).as_raw());
    for i in 1..4 {
        ed.camera.yaw = i as f32 * std::f32::consts::FRAC_PI_2 + 0.4;
        save(&draw(&mut ed), &format!("height-view-{i}"));
    }
}

#[test]
#[ignore = "requires OPENSCP_TERRAIN_PACKAGE and a graphics adapter"]
fn studio_map_edge_real_region_views() {
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let dto = openscp_app::map_panel::map_panel_region_3d(
        std::env::var("OPENSCP_TERRAIN_PACKAGE").unwrap(),
        "A0B60DDE".into(),
    )
    .unwrap();
    let bottom = dto.height_bias.min(dto.water_z - 60.);
    let mut plan =
        super::super::prepare(&gpu, dto, &std::sync::atomic::AtomicBool::new(false)).unwrap();
    let home = plan.home();
    let engine = plan.engine.as_mut().unwrap();
    let mut shot = Shot {
        size: [1280, 768],
        camera: home,
        layers: [true; 4],
        resource: None,
        opacity: 0.75,
    };
    let home_frame = engine.draw_settled(shot).unwrap();
    save(&home_frame, "region-full");
    let native = engine.forest.iter().filter(|v| v.tree.is_some()).count();
    if native > 0 {
        assert_eq!(
            engine.forest.iter().filter(|v| v.far.is_some()).count(),
            native
        );
        let mut bare = shot;
        bare.layers[1] = false;
        let alternate = engine.draw_settled(bare).unwrap();
        let pixels = home_frame
            .pixels()
            .zip(alternate.pixels())
            .filter(|(a, b)| a != b)
            .count();
        eprintln!("{native} native atlases, {pixels} forest pixels at initial distance");
        assert!(pixels > 0);
    }

    for i in 0..4 {
        shot.camera = home;
        shot.camera
            .drag(Vec2::new(i as f32 * 192., -44.), 768., false);
        let facing = (shot.camera.eye() - home.target).truncate().normalize();
        let middle = home.target.truncate() + facing.round() * plan.extent * 0.5;
        shot.camera.target = middle.extend(bottom + 150.);
        shot.camera.radius = [3800., 7800., 15200., 4900.][i];
        shot.resource = (i == 3).then_some(0);
        let frame = engine.draw_settled(shot).unwrap();
        save(&frame, &format!("region-view-{i}"));
        let anchor = shot
            .camera
            .project(middle.extend(bottom), shot.aspect())
            .unwrap();
        let y = (anchor.y * 768.).round() as u32;
        let bg = frame.get_pixel(0, 767);
        assert_eq!(frame.get_pixel(640, y + 2), bg, "view {i}");
        assert_ne!(frame.get_pixel(640, y - 2), bg, "view {i}");
    }
}

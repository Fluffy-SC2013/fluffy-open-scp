//! Compare the shader's actual coverage with pixel-frequency MSAA and
//! a 16-subpixel offline reference on the same mesh, camera and adapter.
use super::*;
use crate::{document::entry, tests::read_frame};

fn render(gpu: &Gpu, painter: &mut Painter, ed: &mut Editor, side: u32) -> Vec<u8> {
    let target = texture(
        &gpu.device,
        [side, side],
        painter.format(),
        w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
    );
    painter
        .draw(
            gpu,
            ed,
            [side, side],
            &target.create_view(&Default::default()),
        )
        .unwrap();
    read_frame(gpu, &target, target.size())
}

fn reference(high: &[u8], side: usize) -> Vec<u8> {
    // Average linear radiance, not the gamma-encoded readback.
    let table = std::array::from_fn::<f32, 256, _>(|x| {
        let v = x as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    let mut result = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            for c in 0..3 {
                let mut sum = 0.;
                for dy in 0..4 {
                    for dx in 0..4 {
                        sum += table[high[4 * ((y * 4 + dy) * side * 4 + x * 4 + dx) + c] as usize];
                    }
                }
                let v = sum / 16.;
                let encoded = if v <= 0.0031308 {
                    v * 12.92
                } else {
                    1.055 * v.powf(1. / 2.4) - 0.055
                };
                result.push((encoded * 255.).round() as u8);
            }
            result.push(255);
        }
    }
    result
}

#[test]
#[ignore = "requires OPENSCP_DESKTOP_GRAPHICS, SimCity_Game.package and an adapter with 4x sample shading"]
fn facade_quality_against_high_resolution_reference() {
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let mut pixel_gpu = gpu.clone();
    pixel_gpu.pipelines = Default::default();
    let shared = pixel_gpu.for_format(w::TextureFormat::Bgra8UnormSrgb, true);
    assert_eq!(shared.samples, 4);
    assert!(
        gpu.adapter
            .get_downlevel_capabilities()
            .flags
            .contains(w::DownlevelFlags::MULTISAMPLED_SHADING)
    );
    shared
        .facade
        .get_or_init(|| Pipeline::build(&gpu.device, &shared, true, false));
    let path = std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let package = dbpf::Package::open(path.with_file_name("SimCity_Game.package")).unwrap();
    let index = package
        .entries()
        .iter()
        .position(|e| e.id.type_id == 0x2f4e681b && e.id.instance == 0x4de9912b)
        .unwrap();
    let doc = entry(&package, index).unwrap();
    let Content::Mesh(model) = &doc.content else {
        panic!()
    };
    let facade = model.parts[0].facade.as_ref().unwrap();
    let maps = &facade.maps;
    eprintln!(
        "4DE9912B: {} triangles, {} columns, tint {:?}, normal {:?}, control {:?}, palette {:?}, interior {:?}",
        model.vertices.len() / 3,
        maps.columns,
        maps.tint.dimensions(),
        maps.normal.as_ref().unwrap().dimensions(),
        maps.shader.as_ref().unwrap().dimensions(),
        maps.palette.dimensions(),
        maps.interior.as_ref().unwrap().dimensions()
    );
    assert!(
        facade
            .vertices
            .iter()
            .all(|v| (Vec3::from_slice(&v[6..9]).length() - 1.).abs() < 1e-5)
    );
    let mut ed = Editor::new(doc);
    let mut normal = pixel_gpu.prepare(&ed.doc).unwrap();
    let mut fine = gpu.prepare(&ed.doc).unwrap();
    ed.dirty = None;
    ed.geometry_dirty = false;
    let bytes = fine.uploaded;
    let mut first_frame = Vec::new();
    for perspective in [false, true] {
        ed.camera.perspective = perspective;
        let baseline = render(&pixel_gpu, &mut normal, &mut ed, 512);
        let actual = render(&gpu, &mut fine, &mut ed, 512);
        let expected = reference(&render(&pixel_gpu, &mut normal, &mut ed, 2048), 512);
        let error = |data: &[u8]| {
            data.iter()
                .zip(&expected)
                .map(|(a, b)| u64::from(a.abs_diff(*b)))
                .sum::<u64>()
        };
        let (single, four) = (error(&baseline), error(&actual));
        eprintln!(
            "4DE9912B perspective={perspective}: RGB absolute error vs 2048 reference {single} -> {four}, reduction {:.1}%",
            100. * (1. - four as f64 / single as f64)
        );
        assert!(four < single);
        assert_eq!(fine.uploaded, bytes);
        if perspective {
            first_frame = actual;
        }
    }
    let Content::Mesh(model) = &mut ed.doc.content else {
        panic!()
    };
    for part in &mut model.parts {
        if let Some(f) = part.facade.as_mut() {
            for vertex in &mut f.vertices {
                vertex[6..].fill(0.);
            }
        }
    }
    let mut fallback = gpu.prepare(&ed.doc).unwrap();
    let derivative = render(&gpu, &mut fallback, &mut ed, 512);
    let changed = derivative
        .chunks_exact(4)
        .zip(first_frame.chunks_exact(4))
        .filter(|(p, q)| p != q)
        .count();
    eprintln!("TANGENT0 vs fallback normal map changed {changed} pixels");
    assert!(changed > 32);
    // Re-use the resident painter at a normal workbench viewport size.
    let size = [1920, 1080];
    let target = texture(
        &gpu.device,
        size,
        fine.format(),
        w::TextureUsages::RENDER_ATTACHMENT,
    )
    .create_view(&Default::default());
    let mut times = Vec::new();
    for i in 0..31 {
        ed.camera.yaw += 0.012;
        let start = std::time::Instant::now();
        fine.draw(&gpu, &mut ed, size, &target).unwrap();
        gpu.device.poll(w::PollType::wait_indefinitely()).unwrap();
        if i > 0 {
            times.push(start.elapsed());
        }
    }
    times.sort();
    eprintln!(
        "1080p detail only, 30 GPU-complete orbit frames p50 {:?}, p95 {:?}",
        times[14], times[28]
    );
    assert_eq!(fine.uploaded, bytes);
}

// A single pane covers many half-metre cells. Give every room in slot 5 a
// distinct solid color: neither zooming nor crossing a triangle or world cell
// may select a different room. The camera still drives the box projection.
#[test]
#[ignore = "requires a graphics adapter"]
fn window_uses_one_room_per_uv_cell() {
    use crate::document::{Document, Model, Part, Vertex};
    use image::{Rgba, RgbaImage};
    use openscp_app::package_service::native_render::{Facade, Maps};
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let mut doc = Document::height("pane".into(), 2, vec![0; 4]);
    doc.extent = 96.;
    doc.size = [1, 1];
    let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 0.], [1., 1.], [0., 1.]];
    let maps = Maps {
        columns: 1,
        params: vec![
            [0., 0., 1. / 16., 0.],
            [1., 1., 0., 0.],
            [0.; 4],
            [0., 0., 1., 1.],
        ],
        tint: RgbaImage::from_pixel(4, 4, Rgba([0, 0, 128, 255])).into(),
        normal: None,
        shader: Some(RgbaImage::from_pixel(4, 4, Rgba([0; 4])).into()),
        palette: RgbaImage::from_pixel(2, 2, Rgba([0; 4])).into(),
        interior: Some(
            RgbaImage::from_fn(512, 32, |x, _| Rgba([32 + (x / 32) as u8 * 12, 120, 80, 0])).into(),
        ),
    };
    let facade = Facade {
        vertices: uv
            .map(|[x, y]| [x, y, 0., 0., 0.5, 37. / 255., 1., 0., 0.])
            .into(),
        maps: maps.into(),
    };
    doc.content = Content::Mesh(Model {
        vertices: uv
            .map(|[x, y]| Vertex {
                pos: [x - 0.5, y - 0.5, 0.],
                normal: [0., 0., 1.],
                color: [1.; 3],
            })
            .into(),
        radius: 0.71,
        colored: 1,
        parts: vec![Part {
            range: 0..6,
            texture: None,
            facade: Some(facade),
        }],
    });
    let mut ed = Editor::new(doc);
    ed.dirty = None;
    ed.geometry_dirty = false;
    let mut painter = gpu.prepare(&ed.doc).unwrap();
    let mut reds = std::collections::BTreeSet::new();
    for (pitch, zoom) in [(0., 1.), (0.48, 2.5), (0.77, 1.7)] {
        ed.camera.pitch = pitch;
        ed.camera.zoom = zoom;
        let pixels = render(&gpu, &mut painter, &mut ed, 256);
        for y in 94..162 {
            for x in 94..162 {
                let i = (256 * y + x) * 4;
                assert!(pixels[i + 1] > 40, "expected slot 5 behind glass");
                reds.insert(pixels[i + 2]);
            }
        }
    }
    assert!(
        reds.last().unwrap() - reds.first().unwrap() <= 2,
        "one window selected {} colors",
        reds.len()
    );
}

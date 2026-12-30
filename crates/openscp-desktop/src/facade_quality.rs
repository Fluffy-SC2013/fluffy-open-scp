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
        .get_or_init(|| Pipeline::build(&gpu.device, &shared, Kind::Facade, false));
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

#[test]
fn asset_relief_requires_one_percent_above_flat_red() {
    assert!(!relief_has_height(&[]));
    let mut pixels = [23, 255, 255, 255].repeat(101);
    assert!(!relief_has_height(&pixels));
    pixels[0] = 24;
    assert!(relief_has_height(&pixels[..400]));
    assert!(!relief_has_height(&pixels));
    pixels[400] = 24;
    assert!(relief_has_height(&pixels));
}

/// Each rectangle covers one motif. A whole-frame comparison misses a flat
/// door when the differently padded window on the same wall still works.
#[test]
#[ignore = "requires OPENSCP_DESKTOP_GRAPHICS and a graphics adapter"]
fn closeup_preserves_relief_on_facade_and_rooftop_details() {
    let path = std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let package = dbpf::Package::open(path).unwrap();
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    for (id, side, yaw, pitch, zoom, pan, details) in [
        (
            0xd760d499,
            832,
            -0.60,
            1.22,
            9.,
            [3.44, 4.32],
            [("door", 600..746, 158..455), ("window", 165..378, 15..253)],
        ),
        (
            0x4cf5e27f,
            576,
            0.48,
            0.68,
            14.,
            [1.82, -0.15],
            [
                ("far flue", 184..301, 181..265),
                ("near flue", 296..373, 329..400),
            ],
        ),
        (
            0x4a7c5780,
            576,
            -0.5,
            1.25,
            16.,
            [2.7, -0.6],
            [
                ("vent top", 117..218, 148..185),
                ("vent side", 275..365, 233..319),
            ],
        ),
    ] {
        let index = package
            .entries()
            .iter()
            .position(|e| e.id.type_id == 0x2f4e681b && e.id.instance == id)
            .unwrap();
        let mut ed = Editor::new(entry(&package, index).unwrap());
        let mut painter = gpu.prepare(&ed.doc).unwrap();
        ed.dirty = None;
        ed.geometry_dirty = false;
        ed.camera.perspective = false;
        ed.camera.yaw = yaw;
        ed.camera.pitch = pitch;
        ed.camera.zoom = zoom;
        ed.camera.pan = Vec2::from_array(pan);
        let depth = render(&gpu, &mut painter, &mut ed, side);
        ed.relief = false;
        let flat = render(&gpu, &mut painter, &mut ed, side);
        for (surface, xs, ys) in details {
            let changed = ys
                .flat_map(|y| xs.clone().map(move |x| 4 * (y * side as usize + x)))
                .filter(|&i| (i..i + 3).any(|c| depth[c].abs_diff(flat[c]) > 2))
                .count();
            eprintln!("{id:08X} {surface}: {changed} relief pixels");
            assert!(changed > 1000, "{surface} lost its relief at high zoom");
        }
    }
}

/// The same 136 m Lot framing as the package viewer. A lens zoom must
/// cross the relief threshold even when the orbit pivot never moved.
#[test]
#[ignore = "requires a graphics adapter"]
fn asset_zoom_reaches_relief_and_local_lights() {
    use crate::document::{Document, Model, Part, Unit, Vertex};
    use image::{Rgba, RgbaImage};
    use openscp_app::package_service::native_render::{Facade, Maps};
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 0.], [1., 1.], [0., 1.]];
    let maps = Arc::new(Maps {
        columns: 1,
        params: vec![
            [0.; 4],
            [0.5, 1., 0., 0.],
            [0.5, 1., 0.5, 0.],
            [0., 0., 1., 1.],
        ],
        tint: RgbaImage::from_fn(128, 64, |x, y| {
            let level = if x >= 64 && (y / 4) % 2 == 0 { 140 } else { 50 };
            Rgba([0, 0, level, 255])
        })
        .into(),
        normal: None,
        shader: Some(RgbaImage::from_pixel(128, 64, Rgba([152, 210, 0, 255])).into()),
        palette: RgbaImage::from_fn(2, 2, |_, y| {
            if y == 0 {
                Rgba([192, 192, 192, 0])
            } else {
                Rgba([0; 4])
            }
        })
        .into(),
        interior: None,
    });
    let changed = |a: &[u8], b: &[u8]| {
        a.chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(x, y)| x != y)
            .count()
    };
    for kind in ["Point", "Spot", "Line"] {
        let mut doc = Document::height("asset".into(), 2, vec![0; 4]);
        doc.extent = 136.;
        doc.size = [1, 1];
        let facade = Facade {
            vertices: uv.map(|[x, y]| [x, y, x, y, 0., 0., 1., 0., 0.]).into(),
            maps: maps.clone(),
        };
        let building = Model {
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
        };
        let basis = if kind == "Spot" {
            glam::Mat3::from_cols(Vec3::X, -Vec3::Z, Vec3::Y)
        } else {
            glam::Mat3::IDENTITY
        };
        doc.content = Content::Scene {
            building: Some(Box::new(building)),
            floor: None,
            source: None,
            paths: vec![],
            props: None,
            decals: vec![],
            json: serde_json::json!({"packagePreview":true,"units":[{
                "lightType":kind,"outerRadius":20.,"length":20.,"isVolumetric":false,"color":[1.,0.,0.]
            }]}),
            units: vec![Unit {
                index: 0,
                family: "lights".into(),
                position: Vec3::new(0., if kind == "Line" { -10. } else { 0. }, 8.),
                basis: basis.to_cols_array(),
            }],
        };
        let mut painter = gpu.prepare_preview(&doc, None).unwrap();
        let mut ed = Editor::new(doc);
        ed.relief = false;
        ed.dirty = None;
        ed.geometry_dirty = false;
        ed.camera
            .frame_asset([Vec3::new(-0.5, -0.5, 0.), Vec3::new(0.5, 0.5, 0.)]);
        ed.camera.pitch = 0.36;
        ed.camera.yaw = 0.;
        ed.show_lights = false;
        let bytes = painter.uploaded;
        let far = render(&gpu, &mut painter, &mut ed, 256);
        ed.relief = true;
        assert_eq!(changed(&far, &render(&gpu, &mut painter, &mut ed, 256)), 0);
        if kind == "Point" {
            // The near edge crosses 126 m before the placement origin does.
            // Neither edge should switch independently of the rest of the mesh.
            ed.camera.pitch = 0.9;
            ed.camera.zoom = 2.;
            let distant = render(&gpu, &mut painter, &mut ed, 256);
            ed.relief = false;
            assert_eq!(
                changed(&distant, &render(&gpu, &mut painter, &mut ed, 256)),
                0
            );
            ed.relief = true;
            ed.camera.pitch = 0.36;
        }
        ed.camera.zoom = 5.;
        let relief = render(&gpu, &mut painter, &mut ed, 256);
        ed.relief = false;
        let base = render(&gpu, &mut painter, &mut ed, 256);
        let depth = changed(&base, &relief);
        assert!(
            depth > 256,
            "relief remained culled after lens zoom ({depth})"
        );
        ed.show_lights = true;
        assert!(painter.changed(&ed, [256, 256]));
        let lit = render(&gpu, &mut painter, &mut ed, 256);
        let illumination = changed(&base, &lit);
        eprintln!("{kind} receiver: {illumination} pixels, zoomed relief: {depth} pixels");
        assert!(illumination > 256);
        // No visible source mesh: only the receiver's red channel lights up.
        assert!(
            base.chunks_exact(4)
                .zip(lit.chunks_exact(4))
                .all(|(a, b)| a[..2] == b[..2] && a[2] <= b[2])
        );
        ed.powered = false;
        assert_eq!(changed(&base, &render(&gpu, &mut painter, &mut ed, 256)), 0);
        assert_eq!(painter.uploaded, bytes);
    }
}

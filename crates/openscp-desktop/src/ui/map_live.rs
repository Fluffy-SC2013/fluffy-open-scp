//! From a persisted new map through hit testing, per-frame GPU upload and save/reopen.
use super::*;
use crate::{
    document::{self, Loaded, Open},
    edit::{Editor, Tool},
    gpu::{Gpu, Painter},
};
use glam::Vec2;
use wgpu as w;

#[test]
#[ignore = "requires a graphics adapter"]
fn studio_live_terrain_resource_brush_frames() {
    let (app, project) = setup("map");
    let name = project.rel_path.clone();
    let initial = command(&app, &name, "map-editor-open", json!({}), Locale(false)).unwrap();
    let mut payload =
        json!({"revision":initial["revision"],"draft":initial["draft"],"recipe":initial["recipe"]});
    config::set_mode(&mut payload["draft"], "landscape");
    persist(&app, &name, &initial, payload, Locale(false)).unwrap();

    let root = PathBuf::from(project.folder_path.unwrap());
    let open = || {
        let Loaded::Doc(doc) = document::open(&root, Open::Auto).unwrap() else {
            panic!("map")
        };
        Editor::new(doc)
    };
    let mut ed = open();
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    ed.camera.pitch = 0.8;
    ed.camera.zoom = 0.92;
    ed.radius = 16;
    ed.power = 14;
    let format = w::TextureFormat::Bgra8UnormSrgb;
    let size = [1280, 720];
    let view = Vec2::new(1280., 720.);
    let mut painter = Painter::new(&gpu, format, &ed).unwrap();
    let texture = gpu.device.create_texture(&w::TextureDescriptor {
        label: None,
        size: w::Extent3d {
            width: size[0],
            height: size[1],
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
    let pixels = || crate::tests::read_frame(&gpu, &texture, texture.size());
    let draw = |ed: &mut Editor, painter: &mut Painter| {
        painter.draw(&gpu, ed, size, &target).unwrap();
        gpu.device.poll(w::PollType::wait_indefinitely()).unwrap();
    };
    let bytes = |ed: &Editor| ed.map().unwrap().field_image().unwrap().1.to_vec();
    let mut points = vec![];
    let mut painted = vec![];
    for (i, tool) in [Tool::Raise, Tool::Smooth, Tool::Paint, Tool::Erase]
        .into_iter()
        .enumerate()
    {
        match tool {
            Tool::Paint => ed.choose_resource(Some(2)),
            Tool::Erase => ed.choose_resource(None),
            _ => ed.tool = tool,
        }
        ed.cursor = None;
        draw(&mut ed, &mut painter);
        let start = pixels();
        let upload = painter.uploaded;
        let mut times = vec![];
        let mut prev = None;
        for j in 0..40 {
            let t = std::time::Instant::now();
            let ndc = Vec2::new(-0.19 + j as f32 * 0.01, 0.);
            let hit = ed.brush_hit(ndc, view).expect("visible terrain");
            if i == 2 {
                points.push(hit);
            }
            let pt = if i == 3 { points[j] } else { hit };
            ed.line(prev.unwrap_or(pt), pt);
            prev = Some(pt);
            draw(&mut ed, &mut painter);
            times.push(t.elapsed().as_secs_f64() * 1000.);
            if j == 19 {
                let diff = start
                    .iter()
                    .zip(pixels())
                    .filter(|(a, b)| **a != *b)
                    .count();
                eprintln!("brush={i} changed bytes at mid-gesture: {diff}");
                assert!(
                    diff > 0,
                    "brush {i} must already be visible before button-up"
                );
            }
        }
        times.sort_by(f64::total_cmp);
        let delta = painter.uploaded - upload;
        eprintln!(
            "brush={i} terrain={:?}, 40 frames including GPU completion: p50={:.2}ms p95={:.2}ms upload={delta}",
            ed.doc.size, times[19], times[37]
        );
        assert!(delta > 0);
        let full = if i >= 2 {
            bytes(&ed).len() as u64
        } else {
            ed.doc.size[0] as u64 * ed.doc.size[1] as u64 * 2
        };
        assert!(delta < 40 * full);
        ed.finish();
        if i == 2 {
            painted = bytes(&ed);
        }
    }
    let erased = bytes(&ed);
    assert!(erased != painted);
    ed.history(false);
    assert!(bytes(&ed) == painted);
    ed.history(true);
    assert!(bytes(&ed) == erased);
    let n = ed.map().unwrap().field_count();
    assert!(n > 0);
    ed.doc.save(None).unwrap();
    let mut reopened = open();
    reopened.choose_resource(Some(2));
    assert_eq!(reopened.map().unwrap().field_count(), n);
    assert!(
        bytes(&reopened)
            .iter()
            .skip(3)
            .step_by(4)
            .eq(erased.iter().skip(3).step_by(4))
    );
}

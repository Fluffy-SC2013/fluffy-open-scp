use super::{
    document::{Content, Document, Open},
    edit::{Editor, Tool},
    gpu::{Gpu, Painter},
};
use glam::{Vec2, Vec3};
use serde_json::json;
#[path = "lot_preview_tests.rs"]
mod lot_preview_tests;
fn project_dir(name: &str) -> std::path::PathBuf {
    let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp");
    let dir = base.join(format!("native-editor-{}-{}", uuid::Uuid::new_v4(), name));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
#[test]
fn height_orientation_and_history() {
    let mut ed = Editor::new(Document::height("map".into(), 32, vec![5000; 1024]));
    ed.tool = Tool::Raise;
    ed.radius = 3;
    ed.dirty = None;
    ed.line(Vec2::splat(0.5), Vec2::new(5.5, 0.5));
    ed.finish();
    assert!(ed.dirty.unwrap().w <= 9);
    let path = project_dir("height").join("edited.png");
    ed.doc.save(Some(path.clone())).unwrap();
    let img = image::open(&path).unwrap().to_luma16();
    assert_eq!(img.get_pixel(4, 0)[0], 5000);
    assert!(img.get_pixel(4, 31)[0] > 5000);
    let round = Document::decode(
        "map.png".into(),
        &std::fs::read(path).unwrap(),
        Open::Height,
    )
    .unwrap();
    let Content::Height { data, .. } = round.content else {
        panic!()
    };
    ed.mark_saved();
    ed.history(false);
    assert!(ed.changed());
    assert!(matches!(&ed.doc.content,Content::Height{data,..} if data==&vec![5000;1024]));
    ed.history(true);
    assert!(!ed.changed());
    assert!(matches!(&ed.doc.content,Content::Height{data:d,..} if *d==data));
}
#[test]
fn editing_channel_does_not_corrupt_alpha() {
    let raw = vec![11; 8 * 16 * 4];
    let mut ed = Editor::new(Document::texture("rgba".into(), 8, 16, raw.clone()).unwrap());
    ed.channel = 2;
    ed.tool = Tool::Paint;
    ed.radius = 4;
    ed.power = 16;
    ed.line(Vec2::splat(1.), Vec2::splat(4.));
    ed.finish();
    let Content::Texture(v) = &ed.doc.content else {
        panic!()
    };
    assert_eq!(&v[36..40], &[11, 186, 11, 11]);
    ed.history(false);
    assert!(matches!(&ed.doc.content,Content::Texture(d) if d==&raw));
}
#[test]
fn scene_preserves_unedited_fields_and_marks_prop_bin() {
    let scene = json!({"lot":{"keep":19},"units":[{"kind":"prop","bin":3,"transform":{"matrix":[1,0,0,0,1,0,0,0,1,4,5,6]}},{"kind":"pathPoint","x":25}]});
    let mut ed = Editor::new(Document::scene("asset.lot.json".into(), scene.clone()).unwrap());
    ed.selected = Some(0);
    ed.translate(Vec3::X);
    ed.finish();
    ed.history(false);
    ed.history(true);
    let path = project_dir("scene").join("out.json");
    ed.doc.save(Some(path.clone())).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(v["units"][0]["transform"]["matrix"][9], 5.0);
    assert_eq!(v["units"][1], scene["units"][1]);
    assert_eq!(v["editor"]["workbench"]["writes"], json!(["props:3"]));
    assert!(ed.doc.save(Some(path)).is_err());
}
#[test]
#[ignore = "requires a graphics adapter"]
fn gpu_uploads_only_brush_bounds() {
    use wgpu as w;
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let mut ed = Editor::new(Document::height(
        "height".into(),
        1024,
        vec![5000; 1024 * 1024],
    ));
    let fmt = w::TextureFormat::Bgra8UnormSrgb;
    let target = gpu.device.create_texture(&w::TextureDescriptor {
        label: None,
        size: w::Extent3d {
            width: 512,
            height: 512,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: fmt,
        usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let mut painter = Painter::new(&gpu, fmt, &ed).unwrap();
    painter.draw(&gpu, &mut ed, [512, 512], &view).unwrap();
    let base = painter.uploaded;
    assert_eq!(base, 2097152);
    ed.camera.pitch = 0.5;
    painter.draw(&gpu, &mut ed, [512, 512], &view).unwrap();
    assert_eq!(base, painter.uploaded);
    ed.tool = Tool::Raise;
    ed.line(Vec2::splat(500.), Vec2::splat(500.));
    ed.finish();
    painter.draw(&gpu, &mut ed, [512, 512], &view).unwrap();
    assert_eq!(painter.uploaded - base, 24 * 24 * 2);
    let mut tex = Editor::new(
        Document::texture("texture".into(), 8192, 8192, vec![127; 8192 * 8192 * 4]).unwrap(),
    );
    let mut painter = Painter::new(&gpu, fmt, &tex).unwrap();
    assert_eq!(painter.sample_count(), 1);
    painter.draw(&gpu, &mut tex, [512, 512], &view).unwrap();
    let base = painter.uploaded;
    assert_eq!(base, 268435456);
    tex.tool = Tool::Paint;
    tex.line(Vec2::splat(4096.), Vec2::splat(4096.));
    tex.finish();
    painter.draw(&gpu, &mut tex, [512, 512], &view).unwrap();
    assert_eq!(painter.uploaded - base, 24 * 24 * 4);
    gpu.device.poll(w::PollType::wait_indefinitely()).unwrap();
    eprintln!(
        "{} full {} patch {}",
        gpu.adapter.get_info().name,
        base,
        painter.uploaded - base
    );
}

#[test]
#[ignore = "set OPENSCP_DESKTOP_GRAPHICS to a read-only graphics package"]
fn real_graphics_package() {
    let path = std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let super::document::Loaded::Package(p) = super::document::open(&path, Open::Auto).unwrap()
    else {
        panic!()
    };
    let mut found = [false; 2];
    for (i, row) in p.file.entries().iter().enumerate() {
        let index = match row.id.type_id {
            0x2f4e681b => 0,
            0x2f4e681c => 1,
            _ => continue,
        };
        if found[index] {
            continue;
        }
        if let Ok(d) = super::document::entry(&p.file, i) {
            match &d.content {
                Content::Mesh(v) if !v.is_empty() => {
                    found[0] = true;
                    eprintln!("{} triangles {}", d.name, v.len() / 3)
                }
                Content::Texture(data) if !data.is_empty() => {
                    found[1] = true;
                    eprintln!("{} texture {:?}", d.name, d.size)
                }
                _ => {}
            }
        }
        if found == [true, true] {
            break;
        }
    }
    assert_eq!(found, [true, true]);
}
#[test]
fn zoom_keeps_the_pixel_under_the_pointer() {
    let mut ed =
        Editor::new(Document::texture("texture".into(), 16, 32, vec![0; 16 * 32 * 4]).unwrap());
    let view = Vec2::new(960., 640.);
    let cursor = Vec2::new(0.12, 0.23);
    let before = ed.pick(cursor, view);
    ed.camera.zoom_at(cursor, 72.);
    assert!((ed.pick(cursor, view) - before).length() < 0.00001);
}

#[test]
#[ignore = "requires a graphics adapter"]
fn scene_move_replaces_one_marker() {
    use wgpu as w;
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let unit = json!({"kind":"prop","bin":1,"transform":{"matrix":[1,0,0,0,1,0,0,0,1,0,0,0]}});
    let mut ed = Editor::new(
        Document::scene("asset.lot.json".into(), json!({"units":vec![unit;1024]})).unwrap(),
    );
    let fmt = w::TextureFormat::Bgra8UnormSrgb;
    let target = gpu.device.create_texture(&w::TextureDescriptor {
        label: None,
        size: w::Extent3d {
            width: 512,
            height: 512,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: fmt,
        usage: w::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let mut painter = Painter::new(&gpu, fmt, &ed).unwrap();
    painter.draw(&gpu, &mut ed, [512, 512], &view).unwrap();
    let base = painter.uploaded;
    ed.selected = Some(3);
    ed.translate(Vec3::X);
    ed.finish();
    painter.draw(&gpu, &mut ed, [512, 512], &view).unwrap();
    assert_eq!(base, 1024 * 12 * 36);
    assert_eq!(painter.uploaded - base, 12 * 36);
    gpu.device.poll(w::PollType::wait_indefinitely()).unwrap();
}

#[test]
#[ignore = "set OPENSCP_TERRAIN_PACKAGE to a read-only region package"]
fn full_resolution_region_and_ecology() {
    use sc_properties::{region_3d, region_map};
    let file = dbpf::Package::open(std::env::var("OPENSCP_TERRAIN_PACKAGE").unwrap()).unwrap();
    let group = region_map::list_regions(&file)[0].group;
    let doc = Document::region(&file, group, "region".into()).unwrap();
    assert_eq!(doc.size, [4096; 2]);
    let Content::Height {
        ground: Some(ref ed),
        data: ref field,
        ..
    } = doc.content
    else {
        panic!("missing ED")
    };
    assert_eq!(ed.len(), 2048 * 2048 * 4);
    assert_eq!(field, &region_3d::assembled_height(&file, group).unwrap());
    let (water, forest, soil) = region_3d::assembled_ed(&file, group).unwrap();
    assert!(
        ed.chunks_exact(4)
            .enumerate()
            .all(|(i, px)| px == [soil[i], forest[i], water[i], 255])
    );
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let mut editor = Editor::new(doc);
    let fmt = wgpu::TextureFormat::Bgra8UnormSrgb;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: 128,
            height: 128,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: fmt,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let mut painter = Painter::new(&gpu, fmt, &editor).unwrap();
    for channel in 0..=3 {
        editor.channel = channel;
        painter
            .draw(
                &gpu,
                &mut editor,
                [128, 128],
                &target.create_view(&Default::default()),
            )
            .unwrap();
        assert_eq!(painter.uploaded, 4096 * 4096 * 2 + 2048 * 2048 * 4);
    }
    eprintln!(
        "region {group:08x} 4096 height, 2048 ecology, 4 views share {} uploaded bytes",
        painter.uploaded
    );
    let dims = [1920, 1080];
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: dims[0],
            height: dims[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: fmt,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let base = painter.uploaded;
    editor.channel = 0;
    editor.camera.pitch = 0.66;
    let mut times = vec![];
    for frame in 0..30 {
        let start = std::time::Instant::now();
        editor.camera.yaw = 0.5 + 0.007 * frame as f32;
        painter.draw(&gpu, &mut editor, dims, &view).unwrap();
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        times.push(start.elapsed().as_secs_f64() * 1e3);
    }
    times.sort_by(f64::total_cmp);
    eprintln!(
        "4096 terrain 1080p orbit GPU-complete 30 frames p50 {:.2} ms p95 {:.2} ms",
        times[14], times[28]
    );
    assert_eq!(painter.uploaded, base);
    let inclined = read_frame(&gpu, &target, target.size());
    assert!(inclined.chunks_exact(4).any(|p| p != &inclined[..4]));
    editor.camera.pitch = 0.;
    editor.camera.yaw = 0.;
    editor.radius = 12;
    editor.tool = Tool::Raise;
    painter.draw(&gpu, &mut editor, dims, &view).unwrap();
    let flat = read_frame(&gpu, &target, target.size());
    assert!(flat != inclined);
    let mut pos = Vec2::splat(2048.);
    times.clear();
    for _ in 0..30 {
        let start = std::time::Instant::now();
        let next = pos + Vec2::X * 2.;
        editor.line(pos, next);
        painter.draw(&gpu, &mut editor, dims, &view).unwrap();
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        times.push(start.elapsed().as_secs_f64() * 1e3);
        pos = next;
    }
    times.sort_by(f64::total_cmp);
    let patch = painter.uploaded - base;
    eprintln!(
        "4096 terrain 1080p 30 brush frames {patch} bytes, p50 {:.2} ms p95 {:.2} ms",
        times[14], times[28]
    );
    assert!(patch > 0 && patch <= 30 * 24 * 24 * 2);
    editor.finish();
    editor.history(false);
    painter.draw(&gpu, &mut editor, dims, &view).unwrap();
    assert!(
        flat == read_frame(&gpu, &target, target.size()),
        "undo restores the original terrain frame"
    );
}

#[test]
fn project_scene_save_undo_export_and_conflict() {
    use super::document::{Loaded, open};
    let root = project_dir("saved-scene");
    let path = root.join("asset.lot.json");
    let scene = json!({"editor":{"workbench":{"writes":["terrain"],"nodes":[{"custom":true}]}},"units":[
        {"kind":"prop","bin":3,"transform":{"matrix":[1,0,0,0,1,0,0,0,1,4,5,6]}},
        {"kind":"light","transform":{"matrix":[1,0,0,0,1,0,0,0,1,4,5,6]}},
        {"kind":"pathPoint","x":25}]});
    std::fs::write(&path, scene.to_string()).unwrap();
    let Loaded::Doc(mut bare) = open(&path, Open::Auto).unwrap() else {
        panic!()
    };
    assert!(!bare.project());
    assert!(bare.save(None).is_err());
    std::fs::write(root.join("package.json"), r#"{"mod_type":"assets"}"#).unwrap();
    let Loaded::Doc(doc) = open(&path, Open::Auto).unwrap() else {
        panic!()
    };
    let mut ed = Editor::new(doc);
    assert!(ed.doc.project());
    ed.cycle_unit(-1);
    assert_eq!(ed.selected, Some(1));
    ed.cycle_unit(1);
    assert_eq!(ed.selected, Some(0));
    ed.translate(Vec3::Y);
    ed.finish();
    ed.doc.save(None).unwrap();
    let read =
        || serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap();
    let saved = read();
    assert_eq!(saved["units"][0]["transform"]["matrix"][10], 6.0);
    assert_eq!(
        saved["editor"]["workbench"]["writes"],
        json!(["terrain", "props:3"])
    );
    assert_eq!(
        saved["editor"]["workbench"]["nodes"],
        scene["editor"]["workbench"]["nodes"]
    );
    assert_eq!(saved["units"][1], scene["units"][1]);
    ed.history(false);
    ed.doc.save(None).unwrap();
    assert_eq!(read()["units"][0]["transform"]["matrix"][10], 5.0);
    ed.cycle_unit(1);
    ed.translate(Vec3::Z);
    ed.finish();
    std::fs::write(&path, b"external").unwrap();
    assert_eq!(ed.doc.save(None).unwrap_err().to_string(), "scene.changed");
    assert_eq!(std::fs::read(&path).unwrap(), b"external");
    let copy = root.join("copy.json");
    ed.doc.save(Some(copy.clone())).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(copy).unwrap()).unwrap();
    assert_eq!(
        v["editor"]["workbench"]["writes"],
        json!(["terrain", "props:3", "lights"])
    );
}

#[test]
#[ignore = "set OPENSCP_DESKTOP_GRAPHICS and provide a DX12 adapter"]
fn real_rw4_texture_changes_rendered_pixels() {
    use wgpu as w;
    let path = std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let pkg = dbpf::Package::open(path).unwrap();
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let format = w::TextureFormat::Bgra8UnormSrgb;
    let size = w::Extent3d {
        width: 256,
        height: 256,
        depth_or_array_layers: 1,
    };
    let texture = gpu.device.create_texture(&w::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format,
        usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target = texture.create_view(&Default::default());
    let read = || read_frame(&gpu, &texture, size);
    for (index, entry) in pkg
        .entries()
        .iter()
        .enumerate()
        .filter(|(_, e)| e.id.type_id == 0x2f4e681b)
    {
        let Ok(bytes) = pkg.read(entry) else { continue };
        let Ok(file) = rw4::Rw4File::parse(&bytes) else {
            continue;
        };
        if file
            .sections_of_type(rw4::SectionType::MESH)
            .next()
            .is_none()
        {
            continue;
        }
        let Ok(doc) = super::document::entry(&pkg, index) else {
            continue;
        };
        let Content::Mesh(model) = &doc.content else {
            continue;
        };
        if !model.parts.iter().any(|v| v.texture.is_some()) {
            continue;
        }
        let triangles = model.vertices.len() / 3;
        let mut ed = Editor::new(doc);
        let mut painter = gpu.prepare(&ed.doc).unwrap();
        ed.dirty = None;
        ed.geometry_dirty = false;
        let size = [256, 256];
        painter.draw(&gpu, &mut ed, size, &target).unwrap();
        let before = read();
        let uploaded = painter.uploaded;
        assert!(!painter.changed(&ed, size));
        ed.white_model = true;
        assert!(painter.changed(&ed, size));
        painter.draw(&gpu, &mut ed, size, &target).unwrap();
        let white = read();
        ed.white_model = false;
        painter.draw(&gpu, &mut ed, size, &target).unwrap();
        assert_eq!(uploaded, painter.uploaded);
        assert!(
            read() == before,
            "restoring detailed materials must restore the original pixels"
        );
        let Content::Mesh(model) = &mut ed.doc.content else {
            unreachable!()
        };
        for part in &mut model.parts {
            part.texture = None
        }
        // The original no-texture fallback remains independently testable.
        let mut fallback = Painter::new(&gpu, format, &ed).unwrap();
        fallback.draw(&gpu, &mut ed, size, &target).unwrap();
        let after = read();
        let changed = before
            .chunks_exact(4)
            .zip(after.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        if changed >= 32 {
            assert!(
                before != white,
                "white mode must remove material and palette colors"
            );
            assert!(
                after != white,
                "a fallback material and a white mesh are different views"
            );
            eprintln!(
                "RW4 {}: {triangles} triangles, {changed} textured pixels, {uploaded} resident vertex/UV/texture bytes",
                entry.id
            );
            return;
        }
    }
    panic!("No visible textured RW4 mesh in the graphics package");
}

#[test]
#[ignore = "requires OPENSCP_DESKTOP_GRAPHICS, sibling SimCity_Game.package and a DX12 adapter"]
fn real_rw4_detailed_models() {
    use wgpu as w;
    let path = std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let size = w::Extent3d {
        width: 512,
        height: 512,
        depth_or_array_layers: 1,
    };
    let texture = gpu.device.create_texture(&w::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: w::TextureFormat::Bgra8UnormSrgb,
        usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target = texture.create_view(&Default::default());
    for (path, id) in [
        (path.clone(), 0xabad48b2),
        (path.with_file_name("SimCity_Game.package"), 0x4de9912b),
    ] {
        let pkg = dbpf::Package::open(path).unwrap();
        let index = pkg
            .entries()
            .iter()
            .position(|e| e.id.type_id == 0x2f4e681b && e.id.instance == id)
            .unwrap();
        let start = std::time::Instant::now();
        let doc = super::document::entry(&pkg, index).unwrap();
        let Content::Mesh(model) = &doc.content else {
            panic!()
        };
        if id == 0x4de9912b {
            let facade = model.parts[0].facade.as_ref().unwrap();
            let maps = &facade.maps;
            assert_eq!(facade.vertices.len(), model.vertices.len());
            assert_eq!(maps.columns, 40);
            assert_eq!(maps.params.len(), 160);
            assert_eq!(maps.tint.dimensions(), (256, 256));
            assert_eq!(maps.palette.dimensions(), (512, 16));
            assert!(maps.normal.is_some() && maps.shader.is_some() && maps.interior.is_some());
        } else {
            assert_eq!(
                model.parts[0].texture.as_ref().unwrap().image.dimensions(),
                (256, 512)
            );
        }
        let decoded = start.elapsed();
        let mut ed = Editor::new(doc);
        let mut painter = gpu.prepare(&ed.doc).unwrap();
        ed.dirty = None;
        ed.geometry_dirty = false;
        let dims = [size.width, size.height];
        painter.draw(&gpu, &mut ed, dims, &target).unwrap();
        let before = read_frame(&gpu, &texture, size);
        let first = start.elapsed();
        let uploaded = painter.uploaded;
        ed.white_model = true;
        painter.draw(&gpu, &mut ed, dims, &target).unwrap();
        let white = read_frame(&gpu, &texture, size);
        let visible = before
            .chunks_exact(4)
            .zip(white.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .collect::<Vec<_>>();
        let avg = visible
            .iter()
            .map(|(a, _)| (a[0] as f32 + a[1] as f32 + a[2] as f32) / 3.)
            .sum::<f32>()
            / visible.len() as f32;
        eprintln!(
            "{id:X}: decode {decoded:?}, through first readback {first:?}, {} changed, {avg} mean color, {uploaded} bytes",
            visible.len()
        );
        ed.white_model = false;
        painter.draw(&gpu, &mut ed, dims, &target).unwrap();
        assert!(read_frame(&gpu, &texture, size) == before);
        assert_eq!(painter.uploaded, uploaded);
        if id == 0xabad48b2 {
            // The old diffuse lighting left the subject at ~29/255,
            // barely distinguishable from the dark viewport.
            assert!(visible.len() > 10000 && avg > 50.0);
            continue;
        }
        // Use the same painter for time, lighting, relief and white mode.
        let mut frame = |ed: &mut Editor| {
            assert!(painter.changed(ed, dims));
            painter.draw(&gpu, ed, dims, &target).unwrap();
            assert_eq!(painter.uploaded, uploaded);
            assert!(!painter.changed(ed, dims));
            read_frame(&gpu, &texture, size)
        };
        ed.time_of_day = 0.;
        let night = frame(&mut ed);
        ed.powered = false;
        let outage = frame(&mut ed);
        let changed_pixels = |a: &[u8], b: &[u8]| {
            a.chunks_exact(4)
                .zip(b.chunks_exact(4))
                .filter(|(p, q)| p != q)
                .count()
        };
        let day_delta = changed_pixels(&before, &night);
        let power_delta = changed_pixels(&night, &outage);
        assert!(day_delta > 80_000);
        assert!(power_delta > 32 && power_delta < day_delta);
        assert!(night.iter().zip(&outage).all(|(n, o)| n >= o));
        assert!(
            night.iter().map(|v| u64::from(*v)).sum::<u64>()
                < before.iter().map(|v| u64::from(*v)).sum::<u64>()
        );
        ed.white_model = true;
        assert!(frame(&mut ed) == white);
        ed.white_model = false;
        ed.powered = true;
        assert!(frame(&mut ed) == night);
        ed.time_of_day = 12.;
        assert!(ed.relief, "detailed models default to relief");
        ed.relief = false;
        let flat = frame(&mut ed);
        let relief_delta = changed_pixels(&before, &flat);
        eprintln!(
            "day/night {day_delta}, night/outage {power_delta}, relief {relief_delta} pixels changed, 0 additional mesh/texture bytes"
        );
        assert!(relief_delta > 32);
        ed.relief = true;
        assert!(frame(&mut ed) == before);
        let yaw = ed.camera.yaw;
        let mut times = vec![];
        for frame in 0..60 {
            let timer = std::time::Instant::now();
            ed.white_model = frame % 2 == 0;
            ed.camera.yaw = yaw + frame as f32 * 0.025;
            painter.draw(&gpu, &mut ed, dims, &target).unwrap();
            gpu.device.poll(w::PollType::wait_indefinitely()).unwrap();
            times.push(timer.elapsed().as_secs_f64() * 1000.);
            assert_eq!(painter.uploaded, uploaded);
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "Six-slot 512x512, alternating white/detailed with camera, 60 frames GPU complete: p50 {:.3} ms p95 {:.3} ms; no mesh or texture upload",
            times[29], times[56]
        );
        ed.camera.yaw = yaw;
        // Perturb one input at a time and read back real pixels. Mere presence
        // of a texture in a bind group is insufficient to verify a shader.
        let Content::Mesh(model) = &ed.doc.content else {
            unreachable!()
        };
        let original = model.parts[0].facade.as_ref().unwrap().maps.clone();
        for slot in 0..6 {
            let mut maps = (*original).clone();
            match slot {
                0 => {
                    maps.params[2 * maps.columns as usize..3 * maps.columns as usize].fill([0.; 4])
                }
                1 => maps.tint = std::sync::Arc::new(image::RgbaImage::new(1, 1)),
                2 => maps.normal = None,
                3 => maps.shader = None,
                4 => maps.palette = std::sync::Arc::new(image::RgbaImage::new(1, 1)),
                5 => maps.interior = None,
                _ => unreachable!(),
            }
            let Content::Mesh(model) = &mut ed.doc.content else {
                unreachable!()
            };
            model.parts[0].facade.as_mut().unwrap().maps = std::sync::Arc::new(maps);
            let mut altered = gpu.prepare(&ed.doc).unwrap();
            altered.draw(&gpu, &mut ed, dims, &target).unwrap();
            let after = read_frame(&gpu, &texture, size);
            let changed = before
                .chunks_exact(4)
                .zip(after.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            eprintln!("slot {slot}: {changed} pixels changed");
            assert!(changed > 32, "slot {slot} must contribute");
        }
    }
}

#[test]
fn native_variant_scene_with_only_a_building_or_lot_accepts_empty_selection() {
    for data in [
        json!({"$schema":"openscp.lot-asset/1","model":{"lods":[{"lod":1,"ref":{"kind":"tgi","tgi":{"typeId":"0x2F4E681B","group":"0x00000000","instance":"0x94C243EB"}}}]},"units":[]}),
        json!({"$schema":"openscp.lot-asset/1","lot":{"size":[120.,100.]}}),
    ] {
        let mut ed = Editor::new(Document::scene("asset.lot.json".into(), data).unwrap());
        ed.cycle_unit(1);
        ed.cycle_unit(-1);
        ed.choose_unit(0);
        ed.translate(Vec3::X);
        assert!(ed.selected.is_none());
    }
    assert!(Document::scene("asset.lot.json".into(), json!({"units":[]})).is_err());
}

#[test]
fn native_variant_scene_missing_source_preserves_units() {
    use super::document::{Loaded, open_with_game_data};
    let root = project_dir("scene-fallback");
    let scene = root.join("asset.lot.json");
    let unit = json!({"kind":"light","transform":{"matrix":[1,0,0,0,1,0,0,0,1,1,2,3]}});
    let mut prop = unit.clone();
    prop["kind"] = json!("prop");
    prop["resourceId"] = json!(0x0AB4DFE1u32);
    prop["modelPackagePath"] = json!("../other.package");
    let data = json!({"$schema":"openscp.lot-asset/1","units":[unit,prop],"model":{"lods":[
        {"lod":1,"ref":{"kind":"file","path":"../other.package"}},
        {"lod":2,"ref":{"kind":"tgi","tgi":{"typeId":"0x2F4E681B","group":"0x00000000","instance":"0x94C243EB"}}}
    ]}});
    std::fs::write(
        root.join("package.json"),
        r#"{"vanillaVariant":{"packagePath":"../other.package"}}"#,
    )
    .unwrap();
    std::fs::write(&scene, data.to_string()).unwrap();
    std::fs::write(root.join("SimCity_Game.package"), b"bad package").unwrap();
    let Loaded::Doc(doc) = open_with_game_data(&scene, Open::Auto, Some(&root)).unwrap() else {
        panic!()
    };
    let Content::Scene {
        building: None,
        props: None,
        json,
        units,
        ..
    } = doc.content
    else {
        panic!()
    };
    assert_eq!(units.len(), 2);
    assert_eq!(units[1].family, "props:0");
    assert_eq!(units[0].position, Vec3::new(1., 2., 3.));
    assert_eq!(json, data);
}

#[test]
#[ignore = "requires OPENSCP_VARIANT_SCENE, OPENSCP_DESKTOP_GRAPHICS and a DX12 adapter"]
fn native_variant_scene_keeps_building_resident() {
    use super::document::{Loaded, open_with_game_data};
    use wgpu as w;
    let scene = std::path::PathBuf::from(std::env::var_os("OPENSCP_VARIANT_SCENE").unwrap());
    let graphics = std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let game = graphics.parent().unwrap();
    let Loaded::Doc(fallback) = open_with_game_data(&scene, Open::Auto, None).unwrap() else {
        panic!()
    };
    assert!(matches!(
        fallback.content,
        Content::Scene { building: None, .. }
    ));
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    gpu.precompile();
    let root = project_dir("scene-render");
    let workspace = root.join("writing");
    std::fs::create_dir_all(&workspace).unwrap();
    sc_store::Store::open(root.join("openscp.db"))
        .unwrap()
        .set_workspace_config(&workspace.to_string_lossy())
        .unwrap();
    let app = openscp_app::Application::open(openscp_app::Paths {
        local: root.clone(),
        roaming: root.clone(),
        resources: root,
    })
    .unwrap();
    let start = std::time::Instant::now();
    let Loaded::Doc(mut doc) = open_with_game_data(&scene, Open::Auto, Some(game)).unwrap() else {
        panic!()
    };
    let models = start.elapsed();
    crate::scene_floor::attach(
        &mut doc,
        scene.parent().unwrap(),
        Some(&app),
        &game.to_string_lossy(),
        &Default::default(),
    )
    .expect("source floor");
    let Content::Scene {
        building: Some(model),
        floor: Some(_),
        props: Some(props),
        units,
        ..
    } = &doc.content
    else {
        panic!("missing building")
    };
    eprintln!(
        "Model decode {models:?}, {} prop placements in {} distinct meshes {:?}, floor {:?}",
        props.count(),
        props.templates.len(),
        props
            .templates
            .iter()
            .map(|t| (
                t.model.len() / 3,
                t.instances.len(),
                t.model
                    .parts
                    .iter()
                    .filter(|p| p.texture.is_some() || p.facade.is_some())
                    .count()
            ))
            .collect::<Vec<_>>(),
        doc.size
    );
    assert_eq!(props.count(), 17);
    assert_eq!(props.templates.len(), 5);
    assert!(props.templates.iter().all(|t| {
        t.model
            .parts
            .iter()
            .any(|p| p.texture.is_some() || p.facade.is_some())
    }));
    let prop = props.slots.iter().position(Option::is_some).unwrap();
    let matrix = props.matrix(props.slots[prop].unwrap(), units, doc.extent);
    assert!((Vec3::from_slice(&matrix[3]) * doc.extent).abs_diff_eq(units[prop].position, 1e-4));
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for vertex in &model.vertices {
        let p = Vec3::from(vertex.pos) * doc.extent;
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let facades = model
        .parts
        .iter()
        .filter_map(|p| p.facade.as_ref())
        .collect::<Vec<_>>();
    let six = facades
        .iter()
        .filter(|f| f.maps.shader.is_some() && f.maps.normal.is_some() && f.maps.interior.is_some())
        .count();
    eprintln!(
        "{} scene units, extent {:.3} m, {} triangles, bounds {lo:?} - {hi:?}, {} parts, {} building4, {six} six-slot. Decode {:?}",
        units.len(),
        doc.extent,
        model.vertices.len() / 3,
        model.parts.len(),
        facades.len(),
        start.elapsed()
    );
    // Native variant 94C243EB. Absolute bounds catch either centering the
    // building like a single preview or applying the Lot's 12 m Y shift twice.
    assert_eq!(units.len(), 148);
    assert_eq!(model.vertices.len(), 2848 * 3);
    assert!(lo.abs_diff_eq(Vec3::new(-42.68757, -26.450003, -0.354685), 1e-3));
    assert!(hi.abs_diff_eq(Vec3::new(47.45956, 22.58467, 43.11038), 1e-3));
    assert!(six > 0);
    let mut ed = Editor::new(doc);
    let mut painter = gpu.prepare(&ed.doc).unwrap();
    ed.dirty = None;
    ed.geometry_dirty = false;
    let side = if std::env::var_os("OPENSCP_SCENE_HD").is_some() {
        2048
    } else {
        768
    };
    let size = w::Extent3d {
        width: side,
        height: side,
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
    let frame = |painter: &mut Painter, ed: &mut Editor| {
        let dims = [size.width, size.height];
        assert!(painter.changed(ed, dims));
        painter.draw(&gpu, ed, dims, &view).unwrap();
        assert!(!painter.changed(ed, dims));
        read_frame(&gpu, &target, size)
    };
    let uploaded = painter.uploaded;
    let all = frame(&mut painter, &mut ed);
    let first = start.elapsed();
    ed.show_units = false;
    let building = frame(&mut painter, &mut ed);
    assert_eq!(painter.shadow_updates(), 1);
    // Four idle frames reuse the original GPU buffers. Interrupt an
    // unfinished orbit resolve and check the prior camera leaves no trace.
    let resolve = |painter: &mut Painter, ed: &mut Editor| {
        let dims = [size.width, size.height];
        for i in 0..4 {
            painter
                .refine(&gpu, ed, dims, i, (i == 3).then_some(&view))
                .unwrap();
            assert!(!painter.changed(ed, dims));
        }
        read_frame(&gpu, &target, size)
    };
    let still = resolve(&mut painter, &mut ed);
    assert!(still != building);
    let yaw = ed.camera.yaw;
    ed.camera.yaw += 0.17;
    assert!(frame(&mut painter, &mut ed) != building);
    painter
        .refine(&gpu, &mut ed, [size.width, size.height], 0, None)
        .unwrap();
    ed.camera.yaw = yaw;
    assert!(frame(&mut painter, &mut ed) == building);
    assert!(resolve(&mut painter, &mut ed) == still);
    assert_eq!(painter.uploaded, uploaded);
    assert_eq!(
        painter.shadow_updates(),
        1,
        "orbit reused the light-space depth texture"
    );
    ed.show_ground = false;
    let no_ground = frame(&mut painter, &mut ed);
    ed.show_ground = true;
    ed.show_props = false;
    let no_props = frame(&mut painter, &mut ed);
    ed.show_building = false;
    let floor_only = frame(&mut painter, &mut ed);
    ed.time_of_day = 0.;
    let floor_night = frame(&mut painter, &mut ed);
    ed.time_of_day = 12.;
    ed.show_building = true;
    ed.white_model = true;
    let white_no_props = frame(&mut painter, &mut ed);
    ed.show_props = true;
    let white = frame(&mut painter, &mut ed);
    let still_white = resolve(&mut painter, &mut ed);
    ed.white_model = false;
    ed.time_of_day = 0.;
    let night = frame(&mut painter, &mut ed);
    ed.powered = false;
    let blackout = frame(&mut painter, &mut ed);
    if std::env::var_os("OPENSCP_SCENE_REVIEW").is_some() {
        let review = project_dir("scene-review");
        for (state, pixels) in [
            ("day", &still),
            ("interactive", &building),
            ("white", &still_white),
            ("white-interactive", &white),
            ("night", &night),
            ("outage", &blackout),
        ] {
            let mut rgba = pixels.clone();
            if matches!(
                painter.format(),
                w::TextureFormat::Bgra8UnormSrgb | w::TextureFormat::Bgra8Unorm
            ) {
                for p in rgba.chunks_exact_mut(4) {
                    p.swap(0, 2);
                }
            }
            image::save_buffer(
                review.join(format!("{state}.png")),
                &rgba,
                size.width,
                size.height,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        eprintln!("Scene review: {}", review.display());
    }
    ed.show_building = false;
    let empty = frame(&mut painter, &mut ed);
    ed.show_units = true;
    let markers = frame(&mut painter, &mut ed);
    let count = |a: &[u8], b: &[u8]| {
        a.chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(p, q)| p != q)
            .count()
    };
    eprintln!(
        "After pipeline warmup, open through first frame and readback {first:?}, {uploaded} bytes, visible model {} pixels, markers {} pixels, white {} pixels, night {} pixels, outage {} pixels",
        count(&building, &empty),
        count(&all, &building),
        count(&building, &white),
        count(&building, &night),
        count(&night, &blackout)
    );
    // Turning off the floor also enables an editing grid, so a mere diff
    // against that frame would not detect a collapsed placement matrix.
    let floor_pixels = building
        .chunks_exact(4)
        .zip(floor_only.chunks_exact(4))
        .zip(no_ground.chunks_exact(4))
        .filter(|((composite, ground), grid)| {
            composite == ground && *ground != &floor_only[..4] && ground != grid
        })
        .count();
    // The 94C243EB Lot has five trees. Sampling a GLB-flipped V coordinate
    // against raw RW4 data instead would turn the visible crown gray.
    let foliage = building
        .chunks_exact(4)
        .zip(no_props.chunks_exact(4))
        .filter(|(p, b)| p != b && p[1] > p[0].saturating_add(15) && p[1] > p[2].saturating_add(10))
        .count();
    assert!(foliage > 250);
    let props_pixels = count(&building, &no_props);
    let white_props = count(&white, &white_no_props);
    eprintln!(
        "Visible floor {floor_pixels}, props {props_pixels}, foliage {foliage}, white props {white_props} pixels"
    );
    assert!(floor_pixels > 10_000 && props_pixels > 1000 && white_props > 1000);
    let dimmed = building
        .chunks_exact(4)
        .zip(floor_only.chunks_exact(4))
        .zip(night.chunks_exact(4))
        .zip(floor_night.chunks_exact(4))
        .filter(|(((lit, ground), dark), isolated)| {
            lit == ground && dark == isolated && dark[1] < lit[1] && *ground != &floor_only[..4]
        })
        .count();
    eprintln!("Day to night: {dimmed} dimmed ground pixels also match the isolated floor");
    assert!(dimmed > 10_000);
    assert!(markers != empty && all != building && all != markers);
    assert!(white != building && night != building && blackout != night);
    ed.show_building = true;
    ed.powered = true;
    ed.time_of_day = 12.;
    assert!(frame(&mut painter, &mut ed) == all);
    assert_eq!(painter.uploaded, uploaded);
    ed.selected = Some(0);
    ed.translate(Vec3::X);
    ed.finish();
    frame(&mut painter, &mut ed);
    assert_eq!(painter.uploaded - uploaded, 12 * 36);
    ed.show_units = false;
    assert!(frame(&mut painter, &mut ed) == building);
    ed.choose_unit(prop);
    ed.show_units = false;
    assert!(frame(&mut painter, &mut ed) == building);
    let before = painter.uploaded;
    ed.translate(Vec3::new(-13., -33., 1.));
    ed.finish();
    let moved = frame(&mut painter, &mut ed);
    assert_eq!(painter.uploaded - before, 12 * 36 + 64);
    ed.history(false);
    assert!(frame(&mut painter, &mut ed) == building);
    assert_eq!(painter.uploaded - before, 2 * (12 * 36 + 64));
    eprintln!(
        "Moving one prop changed {} pixels and uploaded {} bytes, undo restored the original frame",
        count(&moved, &building),
        (painter.uploaded - before) / 2
    );
    assert!(moved != building);
}

#[path = "../../openscp-project/tests/support/mod.rs"]
mod project_support;

#[test]
fn transport_cache_rejects_stale_results_and_tracks_undo() {
    use sc_map::transport::SHIPPING_SHORE;
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/map-auto-shore-20261231")
        .join(format!("cache-{}", uuid::Uuid::new_v4()));
    project_support::fixture(&root);
    let mut ed = Editor::new(crate::document::open_project(&root, true).unwrap());
    let Content::Height { data, .. } = &mut ed.doc.content else {
        unreachable!()
    };
    for (i, h) in data.iter_mut().enumerate() {
        let level = if i % 256 < 128 { -890. } else { -840. };
        *h = sc_map::native_height::from_world(level).unwrap();
    }
    ed.edit_settings(|d| {
        d["routes"] = json!([{
            "id":"main", "kind":"shipping", "vertices":[[-300.,-1024.,-863.],[-300.,700.,-863.]]
        }]);
    })
    .unwrap();
    let (initial, off) = ed.begin_transport().unwrap();
    ed.transport(false, true);
    assert!(ed.begin_transport().is_none());
    ed.finish_transport(initial, off.compile());
    assert_eq!(ed.transport_revision(), 0);
    let (current, on) = ed.begin_transport().unwrap();
    let mut other = Editor::new(crate::document::open_project(&root, true).unwrap());
    let (other_token, _) = other.begin_transport().unwrap();
    assert_ne!(current, other_token);
    other.finish_transport(current, Ok(Default::default()));
    assert_eq!(other.transport_revision(), 0);
    ed.finish_transport(current, on.compile());
    let has_shore = |e: &Editor| {
        e.map_transport().unwrap().routes.iter().any(|r| r.entry_id == SHIPPING_SHORE)
    };
    assert!(has_shore(&ed));
    ed.camera.zoom_at(Vec2::ZERO, 100.);
    assert!(ed.begin_transport().is_none());
    for redo in [false, true] {
        ed.history(redo);
        let (token, job) = ed.begin_transport().unwrap();
        ed.geometry_dirty = false;
        ed.finish_transport(token, job.compile());
        assert!(ed.geometry_dirty);
        assert_eq!(has_shore(&ed), redo);
    }
}

#[test]
fn second_highway_ignores_click_jitter_and_extends_only_on_finish() {
    use std::fs;
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/map-draft-20261231").join(format!("second-highway-{}", uuid::Uuid::new_v4()));
    project_support::fixture(&root);
    let file = root.join("schemas/map/original.json");
    let mut draft: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    draft["sideMeters"] = json!(8192.);
    draft["cities"][0]["size"] = json!(8192.);
    draft["generation"]["mode"] = json!("baked");
    draft["generation"]["asset"] = json!("flat.png");
    draft["routes"] = json!([
        {"id":"first","kind":"highway","vertices":[[-1000.,-1500.,0.],[1000.,-1500.,0.]],"snapToGround":true,"manualElevation":true},
        {"id":"second","kind":"highway","vertices":[],"snapToGround":true,"manualElevation":true}
    ]);
    fs::write(file, draft.to_string()).unwrap();
    let land = sc_map::native_height::from_world(-838.).unwrap();
    image::ImageBuffer::from_pixel(1024, 1024, image::Luma([land]))
        .save(root.join("flat.png"))
        .unwrap();
    let mut ed = Editor::new(crate::document::open_project(&root, true).unwrap());
    ed.tool = Tool::Route;
    ed.route.lane = 1;
    ed.camera.frame_map(&ed.doc);
    let view = Vec2::new(1190., 845.);
    let matrix = ed.camera.matrix(view);
    let project = |x| matrix.project_point3(Vec3::new(x, 630., 32.) / 8192.).truncate();
    let first = project(-1569.);
    let last = project(-680.);
    let preview = |ed: &mut Editor| {
        let (token, input) = ed.begin_transport().unwrap();
        assert_eq!(ed.finish_transport(token, input.compile()), None);
        ed.map_transport().unwrap().highway_paths.clone()
    };
    let completed = preview(&mut ed);
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].1[0][0], -4096.);
    ed.route_pointer(first, view, true).unwrap();
    ed.route_pointer(first + Vec2::new(2., 4.) / view, view, false).unwrap();
    ed.finish();
    assert_eq!(ed.routes()[1].vertices.len(), 1);
    assert!(ed.map_sidebar.drawing_from.is_none());
    assert_eq!(preview(&mut ed), completed);
    ed.route_pointer(last, view, true).unwrap();
    ed.finish();
    let controls = ed.routes()[1].vertices.clone();
    assert_eq!(controls.len(), 2);
    let partial = preview(&mut ed);
    assert_eq!(partial[0], completed[0]);
    assert_eq!(partial[1].1.first().unwrap()[..2], controls[0][..2]);
    assert_eq!(partial[1].1.last().unwrap()[..2], controls[1][..2]);
    ed.history(false);
    assert_eq!(preview(&mut ed), completed);
    ed.history(true);
    let (old, job) = ed.begin_transport().unwrap();
    ed.tool = Tool::Pan;
    assert!(ed.begin_transport().is_none());
    ed.finish_transport(old, job.compile());
    let finished = preview(&mut ed);
    assert_eq!(finished[0], completed[0]);
    assert_eq!(finished[1].1.first().unwrap()[0], -4096.);
    assert_eq!(finished[1].1.last().unwrap()[0], 4096.);
    assert_eq!(ed.routes()[1].vertices, controls);
}

#[test]
fn map_perspective_routes_follow_the_pointer_and_only_snap_misses() {
    use crate::edit::RouteAction;
    let root = project_dir("route-perspective");
    project_support::fixture(&root);
    let mut ed = Editor::new(crate::document::open_project(&root, true).unwrap());
    ed.tool = Tool::Route;
    let Content::Height { data, .. } = &mut ed.doc.content else {
        unreachable!()
    };
    let raw = ((ed.doc.sea + 1024. + 32.) * ed.doc.scale) as u16;
    data.fill(raw);
    let span = ed.doc.extent;
    let view = Vec2::new(1072., 850.);
    ed.camera.frame_map(&ed.doc);
    for (i, kind) in ["highway", "shipping", "rail", "shore"]
        .into_iter()
        .enumerate()
    {
        ed.route_action(RouteAction::New(kind)).unwrap();
        ed.camera.drag_map(Vec2::new(32., 4.), view, false);
        ed.camera.zoom_at(Vec2::new(0.15, -0.11), 30.);
        let anchor = ed.camera.pivot;
        let before = ed.camera.matrix(view).project_point3(anchor).truncate();
        let delta = Vec2::new(21., 12.);
        ed.camera.drag_map(delta, view, true);
        let matrix = ed.camera.matrix(view);
        let after = matrix.project_point3(anchor).truncate();
        assert!(((after - before) * view * Vec2::new(0.5, -0.5)).abs_diff_eq(delta, 0.001));
        for (j, x) in [-0.19, 0.18].into_iter().enumerate() {
            let pt = Vec2::new(x, (i as f32 - 1.5) * 0.12);
            let ndc = matrix.project_point3(pt.extend(32. / span)).truncate();
            ed.route_pointer(ndc, view, true).unwrap();
            ed.finish();
            let actual = ed.routes()[i].vertices[j];
            assert!(
                Vec2::new(actual[0], actual[1]).distance(pt * span) < 0.1,
                "{kind} {actual:?}"
            );
        }
        // Use distinct edge positions. A second click on the same control
        // point deliberately selects the existing route for editing.
        let x = 0.11 - 0.09 * i as f32;
        let off = matrix.project_point3(Vec3::new(x, 0.58, 0.)).truncate();
        ed.route_pointer(off, view, true).unwrap();
        ed.finish();
        let edge = ed.routes()[i].vertices[2];
        assert!(
            (edge[0] - x * span).abs() < 0.1 && edge[1] == span * 0.5,
            "{edge:?}"
        );
    }
}

#[test]
fn route_undo_and_save_roundtrip() {
    use crate::document::{Loaded, open};
    use crate::edit::RouteAction::*;
    let root = project_dir("routes");
    project_support::fixture(&root);
    let Loaded::Doc(doc) = open(&root, Open::Auto).unwrap() else {
        panic!()
    };
    let mut ed = Editor::new(doc);
    ed.tool = Tool::Route;
    let view = Vec2::splat(512.);
    ed.route_action(New("highway")).unwrap();
    assert!(ed.routes()[0].snap_to_ground.unwrap());
    for position in [-0.5f32, 0.5] {
        ed.route_pointer(Vec2::new(position, 0.), view, true)
            .unwrap();
        ed.finish();
    }
    let before = ed.routes()[0].vertices.clone();
    assert_eq!(ed.route_vertices().len(), 18);
    ed.route_pointer(Vec2::new(-0.5, 0.), view, true).unwrap();
    ed.route_pointer(Vec2::new(-0.5, 0.15), view, false)
        .unwrap();
    ed.route_pointer(Vec2::new(-0.5, 0.25), view, false)
        .unwrap();
    ed.finish();
    let after = ed.routes()[0].vertices.clone();
    assert_ne!(before[0], after[0]);
    assert_eq!(before[1], after[1]);
    ed.history(false);
    assert_eq!(ed.routes()[0].vertices, before);
    ed.history(true);
    assert_eq!(ed.routes()[0].vertices, after);
    ed.route_action(Smooth(false)).unwrap();
    ed.route_action(DeletePoint).unwrap();
    assert_eq!(ed.routes()[0].vertices.len(), 1);
    ed.history(false);
    ed.route_action(New("rail")).unwrap();
    ed.route_action(DeleteRoute).unwrap();
    assert_eq!(ed.routes().len(), 1);
    let Content::Height {
        project: Some(ref mut p),
        ..
    } = ed.doc.content
    else {
        panic!()
    };
    let mut invalid = p.lanes().to_vec();
    invalid[0].manual_elevation = Some(true);
    invalid[0].vertices[0][2] = 121.;
    assert!(p.replace_lanes(invalid).is_err());
    assert_eq!(p.lanes()[0].vertices, after);
    ed.doc.save(None).unwrap();
    let Loaded::Doc(reopened) = open(&root, Open::Auto).unwrap() else {
        panic!()
    };
    let Content::Height {
        data,
        project: Some(project),
        ..
    } = reopened.content
    else {
        panic!()
    };
    assert_eq!(project.lanes()[0].vertices, after);
    assert_eq!(project.lanes()[0].smooth, Some(false));
    assert_eq!(project.lanes()[0].kind, "highway");
    let Content::Height { data: prior, .. } = ed.doc.content else {
        panic!()
    };
    assert!(data == prior);
}

#[test]
#[ignore = "requires a graphics adapter"]
fn dense_model_camera_and_white_mode_keep_resources_resident() {
    use super::document::{Diffuse, Model, Part, Vertex};
    use wgpu as w;
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let side = 320;
    let mut vertices = Vec::<Vertex>::with_capacity(6 * side * side);
    let mut parts = vec![];
    for band in 0..32 {
        let start = vertices.len() as u32;
        let mut uv = vec![];
        for y in band * side / 32..(band + 1) * side / 32 {
            for x in 0..side {
                for (dx, dy) in [(0, 0), (1, 0), (1, 1), (0, 0), (1, 1), (0, 1)] {
                    let u = (x + dx) as f32 / side as f32;
                    let v = (y + dy) as f32 / side as f32;
                    vertices.push(Vertex {
                        pos: [u - 0.5, v - 0.5, 0.],
                        normal: [0., 0., 1.],
                        color: [0.33, 0.8, 0.1],
                    });
                    uv.push([u, v]);
                }
            }
        }
        let texture = (band % 4 != 0).then(|| Diffuse {
            vehicle: None,
            image: image::RgbaImage::from_pixel(256, 256, image::Rgba([30, 60, 90, 255])).into(),
            uv,
        });
        parts.push(Part {
            range: start..vertices.len() as u32,
            texture,
            facade: None,
        });
    }
    let expected = vertices.len() as u64 * 36 + (vertices.len() as u64 * 3 / 4) * 8 + 256 * 256 * 4;
    let mut doc = Document::height("dense".into(), 2, vec![0; 4]);
    doc.content = Content::Mesh(Model {
        radius: 0.6,
        vertices,
        parts,
        colored: 8,
    });
    doc.size = [1, 1];
    let mut ed = Editor::new(doc);
    let format = w::TextureFormat::Bgra8UnormSrgb;
    let dims = [1920, 1080];
    let texture = gpu.device.create_texture(&w::TextureDescriptor {
        label: None,
        size: w::Extent3d {
            width: dims[0],
            height: dims[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format,
        usage: w::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let target = texture.create_view(&Default::default());
    let start = std::time::Instant::now();
    let mut painter = gpu.prepare(&ed.doc).unwrap();
    ed.dirty = None;
    ed.geometry_dirty = false;
    eprintln!("Model samples per pixel = {}", painter.sample_count());
    assert!(matches!(painter.sample_count(), 1 | 4));
    let prep = start.elapsed().as_secs_f64() * 1e3;
    assert_eq!(painter.uploaded, expected);
    painter.draw(&gpu, &mut ed, dims, &target).unwrap();
    gpu.device.poll(w::PollType::wait_indefinitely()).unwrap();
    let first = start.elapsed().as_secs_f64() * 1e3;
    assert_eq!(painter.uploaded, expected);
    assert!(!painter.changed(&ed, dims));
    assert!(painter.changed(&ed, [1280, 720]));
    let mut elapsed = vec![];
    for frame in 0..60 {
        let start = std::time::Instant::now();
        ed.white_model = frame % 2 == 0;
        ed.camera.yaw += 0.012;
        ed.camera.pitch = 0.84;
        ed.camera.pan = Vec2::new(frame as f32 / 1200., 0.);
        ed.camera.zoom_at(Vec2::ZERO, 1.);
        assert!(painter.changed(&ed, dims));
        painter.draw(&gpu, &mut ed, dims, &target).unwrap();
        gpu.device.poll(w::PollType::wait_indefinitely()).unwrap();
        elapsed.push(start.elapsed().as_secs_f64() * 1e3);
        assert!(!painter.changed(&ed, dims));
        assert_eq!(painter.uploaded, expected);
    }
    elapsed.sort_by(f64::total_cmp);
    eprintln!(
        "{} 1920x1080 204800 triangles / 32 parts. Background preparation {prep:.2} ms, total through GPU-complete first frame {first:.2} ms, 60 alternating material/camera GPU-complete frames p50 {:.2} ms p95 {:.2} ms, mesh/texture upload delta 0 bytes",
        gpu.adapter.get_info().name,
        elapsed[29],
        elapsed[56]
    );
}

pub(crate) fn read_frame(gpu: &Gpu, texture: &wgpu::Texture, size: wgpu::Extent3d) -> Vec<u8> {
    use wgpu as w;
    let pixels = gpu.device.create_buffer(&w::BufferDescriptor {
        label: None,
        size: u64::from(size.width * size.height * 4),
        usage: w::BufferUsages::MAP_READ | w::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        w::TexelCopyBufferInfo {
            buffer: &pixels,
            layout: w::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.width * 4),
                rows_per_image: Some(size.height),
            },
        },
        size,
    );
    gpu.queue.submit([encoder.finish()]);
    let slice = pixels.slice(..);
    slice.map_async(w::MapMode::Read, |result| result.unwrap());
    gpu.device.poll(w::PollType::wait_indefinitely()).unwrap();
    let data = slice.get_mapped_range().to_vec();
    pixels.unmap();
    data
}

#[test]
#[ignore = "requires a graphics adapter"]
fn gpu_lot_masks_palette_orientation_and_incremental_brush() {
    use crate::edit::LotAction;
    use wgpu as w;
    let root = project_dir("gpu-lot");
    std::fs::write(root.join("package.json"), r#"{"mod_type":"assets"}"#).unwrap();
    let mut ed = Editor::new(Document::painted_lot(&root, [128., 128.]).unwrap());
    ed.camera.zoom = 1.;
    for (i, c) in [[255, 60, 50], [40, 255, 0], [0, 50, 220], [200, 20, 240]]
        .into_iter()
        .enumerate()
    {
        ed.lot_action(LotAction::Use(i));
        ed.lot_action(LotAction::Color(c));
    }
    let [w, h] = ed.doc.size;
    let Content::Texture(ref mut mask) = ed.doc.content else {
        unreachable!()
    };
    for (i, rgba) in mask.chunks_exact_mut(4).enumerate() {
        let x = i % w as usize;
        let y = i / w as usize;
        rgba.copy_from_slice(&if y < h as usize / 2 {
            if x < w as usize / 2 {
                [127, 0, 0, 0]
            } else {
                [128, 0, 0, 0]
            }
        } else if x < w as usize / 2 {
            [255, 255, 255, 127]
        } else {
            [255, 255, 255, 128]
        })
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
    painter.draw(&gpu, &mut ed, [256, 256], &view).unwrap();
    let original = painter.uploaded;
    assert_eq!(original, u64::from(w * h * 4));
    let pixels = read_frame(&gpu, &target, size);
    let pixel = |pixels: &[u8], x: usize, y: usize| {
        let at = (y * 256 + x) * 4;
        [pixels[at + 2], pixels[at + 1], pixels[at]]
    };
    let close = |actual: [u8; 3], expected: [u8; 3]| {
        assert!(
            actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
            "{actual:?} vs {expected:?}"
        )
    };
    close(pixel(&pixels, 64, 192), [91, 125, 66]);
    close(pixel(&pixels, 192, 192), [255, 60, 50]);
    close(pixel(&pixels, 64, 64), [0, 50, 220]);
    close(pixel(&pixels, 192, 64), [200, 20, 240]);
    ed.lot_action(LotAction::Color([128, 127, 56]));
    assert!(painter.changed(&ed, [256, 256]));
    painter.draw(&gpu, &mut ed, [256, 256], &view).unwrap();
    close(
        pixel(&read_frame(&gpu, &target, size), 192, 64),
        [128, 127, 56],
    );
    assert_eq!(original, painter.uploaded);
    ed.radius = 8;
    let mut times = vec![];
    let mut pos = Vec2::new(0.25 * w as f32, 0.25 * h as f32);
    for _ in 0..30 {
        let start = std::time::Instant::now();
        let next = pos + Vec2::X;
        ed.line(pos, next);
        assert!(painter.changed(&ed, [256, 256]));
        painter.draw(&gpu, &mut ed, [256, 256], &view).unwrap();
        gpu.device.poll(w::PollType::wait_indefinitely()).unwrap();
        times.push(start.elapsed().as_secs_f64() * 1e3);
        pos = next;
    }
    ed.finish();
    let delta = painter.uploaded - original;
    times.sort_by(f64::total_cmp);
    assert!(delta > 0 && delta <= 30 * 18 * 18 * 4);
    close(
        pixel(&read_frame(&gpu, &target, size), 64, 192),
        [128, 127, 56],
    );
    ed.history(false);
    painter.draw(&gpu, &mut ed, [256, 256], &view).unwrap();
    close(
        pixel(&read_frame(&gpu, &target, size), 64, 192),
        [91, 125, 66],
    );
    eprintln!(
        "Lot {w}x{h}, 30 brush frames {delta} bytes, p50 {:.2} ms p95 {:.2} ms",
        times[14], times[28]
    );
}

use super::{
    document::{Content, Document, Open},
    edit::{Editor, Tool},
    gpu::{Gpu, Painter},
};
use glam::{Vec2, Vec3};
use serde_json::json;
fn project_dir(name: &str) -> std::path::PathBuf {
    let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp");
    let dir = base.join(format!("native-editor-{}-{}", std::process::id(), name));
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
    let render = |ed: &mut Editor| {
        let mut painter = Painter::new(&gpu, format, ed).unwrap();
        ed.geometry_dirty = true;
        painter.draw(&gpu, ed, [256, 256], &target).unwrap();
        let upload = painter.uploaded;
        painter.draw(&gpu, ed, [256, 256], &target).unwrap();
        assert_eq!(upload, painter.uploaded);
        let pixels = gpu.device.create_buffer(&w::BufferDescriptor {
            label: None,
            size: 256 * 256 * 4,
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
                    bytes_per_row: Some(1024),
                    rows_per_image: Some(256),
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
    };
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
        let mut ed = Editor::new(doc);
        let before = render(&mut ed);
        let Content::Mesh(model) = &mut ed.doc.content else {
            unreachable!()
        };
        for part in &mut model.parts {
            part.texture = None
        }
        let after = render(&mut ed);
        let changed = before
            .chunks_exact(4)
            .zip(after.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        if changed >= 32 {
            eprintln!(
                "RW4 {} textured vs plain: {changed} changed pixels",
                entry.id
            );
            return;
        }
    }
    panic!("No visible textured RW4 mesh in the graphics package");
}

#[path = "../../openscp-project/tests/support/mod.rs"]
mod project_support;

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

use super::*;

#[test]
#[ignore = "requires hardware Vulkan"]
fn host_frames_without_save() {
    let gpu = crate::native_render::test_gpu(Backends::VULKAN);
    let (device, queue) = gpu.clone();
    let camera = PerspectiveCamera {
        eye: [0., -10., 5.],
        target: [0., 0., 1.],
        vertical_fov_degrees: 50.,
        roll_degrees: 0.,
    };
    let m = camera.reversed_matrix(1., 1., 50000.).unwrap();
    let geometry = Overview {
        terrain: vec![[-30., -30., 0.], [30., -30., 0.], [0., 30., 0.]],
        indices: vec![0, 1, 2],
        points: vec![],
        lines: vec![],
        unresolved: vec![],
        batches: vec![],
    };
    let mut city =
        CityPass::upload_daylight(&device, DaylightLook::TiltShift, &geometry, true).unwrap();
    assert_eq!(
        city.shadow_side,
        4096.min(device.limits().max_texture_dimension_2d)
    );
    city.set_shadow_resolution(&device, 2048).unwrap();
    for bad in [0, 1024, 7777, 16384] {
        assert!(city.set_shadow_resolution(&device, bad).is_err());
        assert_eq!(city.shadow_side, 2048);
    }
    let format = TextureFormat::Rgba8UnormSrgb;
    let mut scene = VulkanScene::new(
        &device,
        &queue,
        city,
        light_target(&device, 32, 32),
        None,
        &m,
        42,
        17,
        format,
    )
    .unwrap();
    scene
        .set_actor_meshes(&[(
            vec![[-2., 0., 0.], [2., 0., 0.], [0., 0., 4.]],
            vec![0, 1, 2],
        )])
        .unwrap();
    let texture = |size, usage| {
        device.create_texture(&TextureDescriptor {
            label: None,
            size: Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            format,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            usage,
            view_formats: &[],
        })
    };
    let out = texture(
        64,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
    );
    let dest = out.create_view(&Default::default());
    let hdr = device
        .create_texture(&TextureDescriptor {
            label: Some("native HDR test"),
            size: scene.depth.texture().size(),
            format: TextureFormat::Rgb10a2Unorm,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            usage: TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default());
    let mut empty = device.create_command_encoder(&Default::default());
    assert!(
        scene
            .resolve_hdr10(&mut empty, &hdr, None, 203., 1000.)
            .is_err()
    );
    let ui = texture(64, TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST);
    let wrong = texture(32, TextureUsages::TEXTURE_BINDING);
    let result = device.create_buffer(&BufferDescriptor {
        label: None,
        size: 256,
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut packet = Packet {
        environment: 42,
        base_tick: 17,
        tick: 17,
        sequence: 0,
        camera: Some(m),
        edits: vec![],
    };
    let identity = [
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ];
    let mut offscreen = identity;
    offscreen[12] = 100.;
    let mut actors = [(0, identity), (0, offscreen)];
    let use_taa = std::cell::Cell::new(false);
    let mut render = |p: &Packet,
                      actors: Option<&[(usize, [f32; 16])]>,
                      ui: Option<&Texture>|
     -> Result<_, &'static str> {
        let mut enc = device.create_command_encoder(&Default::default());
        let frame = VulkanFrame {
            packet: p,
            actors,
            ui,
            visual_seconds: 0.,
            overview: false,
        };
        let report = if use_taa.get() {
            scene.encode_taa(&mut enc, &dest, frame, &[], false)?
        } else {
            scene.encode(&mut enc, &dest, frame)?
        };
        assert!(
            scene
                .resolve_hdr10(&mut enc, &dest, None, 203., 1000.)
                .is_err()
        );
        assert!(
            scene
                .resolve_hdr10(&mut enc, &hdr, None, f32::NAN, 1000.)
                .is_err()
        );
        assert!(
            scene
                .resolve_hdr10(&mut enc, &hdr, None, 1000., 1000.)
                .is_err()
        );
        assert!(
            scene
                .resolve_hdr10(&mut enc, &hdr, Some(&out), 203., 1000.)
                .is_err()
        );
        scene.resolve_hdr10(&mut enc, &hdr, Some(&wrong), 203., 1000.)?;
        let mut src = out.as_image_copy();
        src.origin.y = 32;
        enc.copy_texture_to_buffer(
            src,
            TexelCopyBufferInfo {
                buffer: &result,
                layout: Default::default(),
            },
            Extent3d {
                width: 64,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([enc.finish()]);
        result.slice(..).map_async(MapMode::Read, |r| r.unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        let row = result.slice(..).get_mapped_range().to_vec();
        result.unmap();
        Ok((report, row))
    };
    // Invalid submissions must not consume a sequence or change the camera.
    packet.camera = camera.matrix(1., 1., 50000.);
    assert!(render(&packet, None, None).is_err());
    packet.camera = Some(m);
    assert!(render(&packet, Some(&actors), Some(&wrong)).is_err());
    assert!(render(&packet, Some(&[(1, identity)]), None).is_err());
    let (first, base) = render(&packet, Some(&actors), None).unwrap();
    assert_eq!(
        first,
        FrameWork {
            scene_redrawn: true,
            transform_bytes: 192,
            actor_draws_per_pass: 1
        }
    );
    assert!(render(&packet, None, None).is_err());
    packet.camera = None;
    packet.sequence += 1;
    let write = |rgba: [u8; 4]| {
        let mut tex = ui.as_image_copy();
        tex.origin = Origin3d { x: 32, y: 32, z: 0 };
        queue.write_texture(
            tex,
            &rgba,
            TexelCopyBufferLayout::default(),
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    };
    write([255, 0, 0, 255]);
    let (idle, red) = render(&packet, Some(&actors), Some(&ui)).unwrap();
    assert!(!idle.scene_redrawn && idle.transform_bytes == 0);
    assert_eq!(&red[128..132], &[255, 0, 0, 255]);
    assert_eq!(&red[..128], &base[..128]);
    assert_eq!(&red[132..], &base[132..]);
    packet.sequence += 1;
    write([0, 255, 0, 255]);
    let (idle, green) = render(&packet, None, Some(&ui)).unwrap();
    assert!(!idle.scene_redrawn);
    assert_eq!(&green[128..132], &[0, 255, 0, 255]);
    packet.sequence += 1;
    write([255, 255, 255, 128]);
    let (_, blended) = render(&packet, None, Some(&ui)).unwrap();
    for i in 128..131 {
        // Half white in linear space encodes at least 187 in sRGB.
        assert!(blended[i] >= 187 && blended[i] >= base[i]);
    }
    packet.sequence += 1;
    let (_, clean) = render(&packet, None, None).unwrap();
    assert_eq!(base, clean);
    packet.sequence += 1;
    actors[0].1 = offscreen;
    let (moved, other) = render(&packet, Some(&actors), None).unwrap();
    assert!(moved.scene_redrawn);
    assert_eq!(moved.transform_bytes, 64);
    assert_ne!(base, other);
    packet.sequence += 1;
    let (cleared, _) = render(&packet, Some(&[]), None).unwrap();
    assert!(cleared.scene_redrawn && cleared.actor_draws_per_pass == 0);
    packet.sequence += 1;
    let mut repeated = vec![(0, offscreen); 4096];
    repeated[4095].1 = identity;
    let (full, row) = render(&packet, Some(&repeated), None).unwrap();
    assert_eq!(full.actor_draws_per_pass, 1);
    assert_eq!(full.transform_bytes, 4096 * 64);
    assert_eq!(base, row);
    // UI pixels bypass both temporal history and the lower resolution lens.
    use_taa.set(true);
    for pixel in [[255, 0, 0, 255], [0, 255, 0, 255]] {
        packet.sequence += 1;
        write(pixel);
        let (_, row) = render(&packet, Some(&[]), Some(&ui)).unwrap();
        assert_eq!(&row[128..132], &pixel);
    }
    use_taa.set(false);
    packet.sequence += 1;
    let (restored, row) = render(&packet, Some(&actors), None).unwrap();
    assert!(restored.scene_redrawn);
    assert_eq!(row, other);
}

#[test]
#[ignore = "requires hardware Vulkan"]
fn rigid_velocities_follow_identity_and_visible_depth() {
    check_rigid_velocities(false);
    check_rigid_velocities(true);
}

fn check_rigid_velocities(taa: bool) {
    use crate::restoration::{Batch, Binding, Bounds, Instance as Placement};
    let gpu = crate::native_render::test_gpu(Backends::VULKAN);
    let (device, queue) = gpu.clone();
    let camera = |x| {
        PerspectiveCamera {
            eye: [x, -8., 0.],
            target: [x, 0., 0.],
            vertical_fov_degrees: 90.,
            roll_degrees: 0.,
        }
        .reversed_matrix(1., 1., 50000.)
        .unwrap()
    };
    let tr = |x, y, z| [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., x, y, z, 1.];
    let model = crate::ResourceId {
        type_id: 1,
        group: 2,
        instance: 3,
    };
    let vertices = vec![[-5., 0., -5.], [5., 0., -5.], [0., 0., 5.]];
    let bounds = Bounds {
        center: [0.; 3],
        extent: [5., 0., 5.],
    };
    let view = Overview {
        terrain: vec![[-32., 0., -20.], [32., 0., -20.], [0., 30., -20.]],
        indices: vec![0, 1, 2],
        points: vec![],
        lines: vec![],
        unresolved: vec![],
        batches: vec![Batch {
            model,
            package_index: 0,
            vertices: vertices.clone(),
            indices: vec![0, 1, 2],
            local: bounds,
            instances: vec![Placement {
                key: 123,
                matrix: tr(0., 8., 0.),
                bounds: Bounds {
                    center: [0., 8., 0.],
                    ..bounds
                },
                binding: Binding {
                    normal_preview: false,
                    root_package: 0,
                    graphics_package: 0,
                    lod_source: model,
                    lod_package: 0,
                    root: model,
                    graphics: model,
                    model,
                    lod: 0,
                },
            }],
        }],
    };
    let city = CityPass::upload_daylight(&device, DaylightLook::TiltShift, &view, true).unwrap();
    let fmt = TextureFormat::Rgba8UnormSrgb;
    let mut scene = VulkanScene::new(
        &device,
        &queue,
        city,
        light_target(&device, 32, 32),
        None,
        &camera(0.),
        23,
        7,
        fmt,
    )
    .unwrap();
    scene
        .set_actor_meshes(&[(vertices, vec![0, 1, 2])])
        .unwrap();
    let out = sunlight::target(&device, 32, 32, fmt);
    let result = device.create_buffer(&BufferDescriptor {
        label: None,
        size: 4,
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut read = |sequence,
                    eye,
                    actors: Option<&[(usize, [f32; 16])]>,
                    ids: &[u64],
                    edit: Option<f32>,
                    cut|
     -> Result<[u16; 2], &'static str> {
        let packet = Packet {
            environment: 23,
            base_tick: 7,
            sequence,
            tick: 7,
            camera: Some(camera(eye)),
            edits: edit
                .into_iter()
                .map(|x| (123, model, tr(x, 8., 0.)))
                .collect(),
        };
        let mut enc = device.create_command_encoder(&Default::default());
        let encode = if taa {
            VulkanScene::encode_taa
        } else {
            VulkanScene::encode_with_motion
        };
        let before = scene
            .city
            .revision
            .load(std::sync::atomic::Ordering::Relaxed);
        let report = encode(
            &mut scene,
            &mut enc,
            &out,
            VulkanFrame {
                packet: &packet,
                actors,
                ui: None,
                visual_seconds: 0.,
                overview: false,
            },
            ids,
            cut,
        )?;
        if sequence == 2 {
            assert_eq!(
                scene
                    .city
                    .revision
                    .load(std::sync::atomic::Ordering::Relaxed),
                before
            );
            assert_eq!(report.transform_bytes, if taa { 64 } else { 0 });
        }
        let planes = scene.temporal_inputs().unwrap();
        let raw = scene.reconstruction_color().unwrap().texture();
        assert_eq!(raw.format(), TextureFormat::Rgba16Float);
        assert_eq!(raw.size(), planes.motion.texture().size());
        assert_eq!(raw == scene.color.texture(), taa);
        assert_eq!(
            planes.raster_shift != [0.; 2],
            taa && planes.previous_camera.is_some()
        );
        assert_eq!(planes.sequence, sequence);
        assert_eq!(planes.current_camera, camera(eye));
        assert_eq!(
            planes.previous_camera.is_none(),
            cut || sequence == 0 || sequence == 10
        );
        assert_eq!(
            planes.hudless.texture().size(),
            planes.depth.texture().size()
        );
        assert_eq!(
            planes.motion.texture().size(),
            planes.depth.texture().size()
        );
        let mut src = planes.motion.texture().as_image_copy();
        src.origin = Origin3d { x: 16, y: 16, z: 0 };
        enc.copy_texture_to_buffer(
            src,
            TexelCopyBufferInfo {
                buffer: &result,
                layout: Default::default(),
            },
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([enc.finish()]);
        result.slice(..).map_async(MapMode::Read, |r| r.unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        let bits = bytemuck::pod_read_unaligned::<[u16; 2]>(&result.slice(..).get_mapped_range());
        result.unmap();
        Ok(bits)
    };
    let a = (0, tr(0., 0., 0.));
    let b = (0, tr(100., 0., 0.));
    let c = (0, tr(1., 0., 0.5));
    let zero = |v: [u16; 2]| assert!(v.iter().all(|x| x & 0x7fff <= 0x0100), "{v:x?}");
    let check = |v: [u16; 2], expected: [u16; 2]| {
        for (x, y) in v.into_iter().zip(expected) {
            assert!(
                x.abs_diff(y) <= 1 || (y == 0 && x & 0x7fff <= 0x0100),
                "{v:x?} vs {expected:x?}"
            );
        }
    };
    zero(read(0, 0., Some(&[a, b]), &[1, 2], None, false).unwrap());
    assert!(read(1, 0., Some(&[b, c]), &[2, 2], None, false).is_err());
    assert!(read(1, 0., Some(&[a]), &[], None, false).is_err());
    // The foreground moved right 2 pixels and up 1. Sorting changed.
    check(
        read(1, 0., Some(&[b, c]), &[2, 1], None, false).unwrap(),
        [0xc000, 0x3c00],
    );
    // Geometry stayed cached. Do not repeat a previous nonzero velocity.
    zero(read(2, 0., None, &[], None, false).unwrap());
    // Behind the foreground, the resident model moves left by one pixel.
    zero(read(3, 0., None, &[], Some(-1.), false).unwrap());
    // Remove the occluder. The resident now moves right by one pixel.
    check(
        read(4, 0., Some(&[]), &[], Some(0.), false).unwrap(),
        [0xbc00, 0],
    );
    // Camera translation by 1 m at depth 16 m = 1 pixel to the right.
    check(read(5, 1., None, &[], None, false).unwrap(), [0x3c00, 0]);
    // A newly spawned actor does not inherit background motion.
    zero(read(6, 0., Some(&[a]), &[99], None, false).unwrap());
    // Both camera and object move. Subtract the camera once.
    check(
        read(7, 0.5, Some(&[c]), &[99], None, false).unwrap(),
        [0xbc00, 0x3c00],
    );
    zero(read(8, 0., Some(&[a]), &[99], None, true).unwrap());
    zero(read(10, 1., Some(&[c]), &[99], None, false).unwrap());
    let packet = Packet {
        environment: 23,
        base_tick: 7,
        sequence: 11,
        tick: 7,
        camera: None,
        edits: vec![],
    };
    let mut enc = device.create_command_encoder(&Default::default());
    scene
        .encode(
            &mut enc,
            &out,
            VulkanFrame {
                packet: &packet,
                actors: None,
                ui: None,
                visual_seconds: 0.,
                overview: false,
            },
        )
        .unwrap();
    queue.submit([enc.finish()]);
    device.poll(PollType::wait_indefinitely()).unwrap();
    assert!(scene.temporal_inputs().is_none());
    assert!(scene.reconstruction_color().is_none());
    assert!(scene.motion_vectors().is_none());
}

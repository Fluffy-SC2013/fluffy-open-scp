use super::*;

#[test]
#[ignore = "requires hardware Vulkan"]
fn host_frames_without_save() {
    let mut desc = InstanceDescriptor::new_without_display_handle();
    desc.backends = Backends::VULKAN;
    let gpu = Instance::new(desc);
    let adapter = pollster::block_on(gpu.request_adapter(&RequestAdapterOptions {
        power_preference: PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .unwrap();
    let (device, queue) =
        pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap();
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
    let city =
        CityPass::upload_daylight(&device, DaylightLook::TiltShift, &geometry, true).unwrap();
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
    let mut render = |p: &Packet,
                      actors: Option<&[(usize, [f32; 16])]>,
                      ui: Option<&Texture>|
     -> Result<_, &'static str> {
        let mut enc = device.create_command_encoder(&Default::default());
        let report = scene.encode(
            &mut enc,
            &dest,
            VulkanFrame {
                packet: p,
                actors,
                ui,
                visual_seconds: 0.,
                overview: false,
            },
        )?;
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
}

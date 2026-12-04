use sc_save::{
    Save,
    resource_output::{ImageScale, OutputMode},
};
use std::io::Cursor;

fn fixture() -> Save {
    let mut bytes: Vec<u8> = [
        20u32,
        1,
        1,
        0,
        1,
        0,
        123,
        10,
        1,
        4,
        0xD779C976,
        4,
        u32::MAX,
        0,
        65535,
        131070,
    ]
    .into_iter()
    .flat_map(u32::to_be_bytes)
    .collect();
    bytes.extend_from_slice(&196604i64.to_be_bytes());
    Save::parse(&bytes, Default::default()).unwrap()
}

#[test]
fn png_and_parameters_share_exact_grid_and_preserve_orientation() {
    let save = fixture();
    let before = save.decoded_bytes().to_vec();
    let snapshot = save.inspect().unwrap();
    let output = snapshot
        .resource_output(0xD779C976, OutputMode::Both, ImageScale::default())
        .unwrap()
        .unwrap();
    let parameters = output.parameters.unwrap();
    assert_eq!(parameters.snapshot_ticks, 123);
    assert_eq!(parameters.values, [-1, 0, 65535, 131070]);
    assert_eq!(parameters.grid.signed_total, 196604);
    assert_eq!(
        (parameters.image_width, parameters.image_height),
        (512, 512)
    );
    let json = serde_json::to_value(&parameters).unwrap();
    assert_eq!(json["values"][0], -1);
    let mut reader = png::Decoder::new(Cursor::new(output.png.unwrap()))
        .read_info()
        .unwrap();
    let mut decoded = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut decoded).unwrap();
    assert_eq!(
        (info.width, info.height, info.color_type),
        (512, 512, png::ColorType::Rgba)
    );
    let pixel = |x: usize, y: usize| &decoded[(y * 512 + x) * 4..(y * 512 + x) * 4 + 4];
    assert_eq!(pixel(0, 0), parameters.negative_rgba);
    assert_eq!(pixel(255, 255), parameters.negative_rgba);
    assert_eq!(pixel(256, 0), parameters.low_rgba);
    assert_eq!(pixel(0, 256), parameters.high_rgba);
    assert_eq!(pixel(511, 511), parameters.high_rgba);
    assert_eq!(save.decoded_bytes(), before);
}

#[test]
fn output_modes_absent_maps_and_invalid_scales_are_explicit() {
    let save = fixture();
    let snapshot = save.inspect().unwrap();
    let params = snapshot
        .resource_output(0xD779C976, OutputMode::Parameters, ImageScale::default())
        .unwrap()
        .unwrap();
    assert!(params.parameters.is_some() && params.png.is_none());
    let png = snapshot
        .resource_output(0xD779C976, OutputMode::Png, ImageScale::default())
        .unwrap()
        .unwrap();
    assert!(png.parameters.is_none() && png.png.is_some());
    assert!(
        snapshot
            .resource_output(0, OutputMode::Both, ImageScale::default())
            .unwrap()
            .is_none()
    );
    for scale in [
        ImageScale {
            minimum: 1,
            maximum: 1,
        },
        ImageScale {
            minimum: -1,
            maximum: 10,
        },
        ImageScale {
            minimum: 10,
            maximum: 1,
        },
    ] {
        assert!(
            snapshot
                .resource_output(0xD779C976, OutputMode::Both, scale)
                .is_err()
        );
    }
}

#[test]
fn pollution_and_radiation_support_parameters_and_png_without_changing_old_layers() {
    for (id, kind) in [(0xF69DF1C6, "groundPollution"), (0x1D716F2E, "radiation")] {
        let mut bytes: Vec<u8> = [20u32, 1, 1, 0, 1, 0, 123, 10, 1, 4, id, 4, 0, 10, 20, 30]
            .into_iter()
            .flat_map(u32::to_be_bytes)
            .collect();
        bytes.extend_from_slice(&60i64.to_be_bytes());
        let save = Save::parse(&bytes, Default::default()).unwrap();
        let snapshot = save.inspect().unwrap();
        let out = snapshot
            .resource_output(
                id,
                OutputMode::Both,
                ImageScale {
                    minimum: 0,
                    maximum: 30,
                },
            )
            .unwrap()
            .unwrap();
        let params = out.parameters.unwrap();
        assert_eq!(params.grid.kind, kind);
        assert_eq!(params.values, [0, 10, 20, 30]);
        assert_eq!(params.grid.signed_total, 60);
        let mut reader = png::Decoder::new(Cursor::new(out.png.unwrap()))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height), (512, 512));
        assert_eq!(&pixels[pixels.len() - 4..], params.high_rgba);
    }
}

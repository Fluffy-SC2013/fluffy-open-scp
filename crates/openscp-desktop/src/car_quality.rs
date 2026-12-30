//! Headless readback of the three parked-vehicle tiers, through the Lot path.
use super::*;
use crate::{document::scene_props, tests::read_frame};
use serde_json::json;
use std::path::PathBuf;

#[test]
#[ignore = "requires DX12, OPENSCP_DESKTOP_GRAPHICS and its sibling Game and EcoGame packages"]
fn vehicle_preview() {
    let game = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let gpu = pollster::block_on(Gpu::new()).unwrap();
    let target = texture(
        &gpu.device,
        [512, 512],
        w::TextureFormat::Bgra8UnormSrgb,
        w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
    );
    let output = std::env::var_os("OPENSCP_CAR_TEST").map(PathBuf::from);
    if let Some(folder) = &output {
        std::fs::create_dir_all(folder).unwrap();
    }
    for tier in 1..=3 {
        let id = 0x0AB4DFE0u32 + tier;
        let mut doc = Document::scene(
            "asset.lot.json".into(),
            json!({
                "$schema":"openscp.lot-asset/1",
                "packagePreview":true,
                "units":[{
                    "kind":"prop", "resourceId":id, "index":0,
                    "transform":{"matrix":[1,0,0,0,1,0,0,0,1,0,0,0]}
                }]
            }),
        )
        .unwrap();
        let Content::Scene {
            props, json, units, ..
        } = &mut doc.content
        else {
            panic!()
        };
        *props = scene_props::load(json, units, game.parent().unwrap());
        let p = props.as_ref().unwrap();
        let maps = p.templates[0].model.parts[0]
            .texture
            .as_ref()
            .unwrap()
            .vehicle
            .as_ref()
            .unwrap();
        assert!(maps.normal.is_some() && maps.specular.is_some() && maps.cabin.is_some());
        assert!(maps.palette.as_ref().unwrap().width() >= 4);
        if tier == 2 {
            // EP1 2F0F5C25 contains the second-tier CA265D8B. Both UVs have
            // zero slot-0 alpha. Slot 3 distinguishes glass from painted roof.
            let mask = maps.control.as_ref().unwrap();
            assert_eq!(maps.diffuse.get_pixel(45, 36)[3], 0);
            assert_eq!(maps.diffuse.get_pixel(45, 54)[3], 0);
            assert_eq!(mask.get_pixel(45, 36)[2], 0);
            assert_eq!(mask.get_pixel(45, 54)[2], 255);
        }
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        let m = glam::Mat4::from_cols_array_2d(&p.matrix(1, units, doc.extent));
        for v in &p.templates[0].model.vertices {
            let xyz = m.transform_point3(Vec3::from_array(v.pos));
            lo = lo.min(xyz);
            hi = hi.max(xyz);
        }
        let mut ed = Editor::new(doc);
        ed.show_ground = false;
        ed.camera.perspective = false;
        ed.camera.pivot = (lo + hi) * 0.5;
        ed.camera.zoom = 0.9 / (hi - lo).max_element();
        ed.camera.pitch = 0.;
        ed.camera.yaw = 0.;
        let mut painter = gpu.prepare_preview(&ed.doc, None).unwrap();
        painter
            .draw(
                &gpu,
                &mut ed,
                [512, 512],
                &target.create_view(&Default::default()),
            )
            .unwrap();
        let mut rgba = read_frame(&gpu, &target, target.size());
        for px in rgba.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        if let Some(out) = &output {
            image::save_buffer(
                out.join(format!("tier-{tier}-frame.png")),
                &rgba,
                512,
                512,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        let level = |pixels: &[u8], y: usize| {
            let mut total = 0;
            for row in y - 3..=y + 3 {
                for x in 253..=259 {
                    total += pixels[4 * (512 * row + x)..][..3]
                        .iter()
                        .map(|v| u32::from(*v))
                        .sum::<u32>();
                }
            }
            total / (7 * 7 * 3)
        };
        let roof = level(&rgba, 256);
        let window = level(&rgba, [180, 180, 212][tier as usize - 1]);
        eprintln!("Vehicle tier {tier} roof {roof} / windshield {window}");
        assert!(
            roof < 230 && roof > window + 45,
            "tier {tier}: roof clipped or glass painted over"
        );
        if tier == 2 {
            // A/B the same mesh with only the authored window mask removed.
            let Content::Scene { props: Some(p), .. } = &mut ed.doc.content else {
                panic!()
            };
            let tex = p.templates[0].model.parts[0].texture.as_mut().unwrap();
            let vehicle = tex.vehicle.as_mut().unwrap();
            std::sync::Arc::get_mut(vehicle).unwrap().control = None;
            let mut missing = gpu.prepare_preview(&ed.doc, None).unwrap();
            missing
                .draw(
                    &gpu,
                    &mut ed,
                    [512, 512],
                    &target.create_view(&Default::default()),
                )
                .unwrap();
            let fallback = read_frame(&gpu, &target, target.size());
            assert!(level(&fallback, 180) > window + 45);
            assert!(level(&fallback, 256).abs_diff(roof) <= 1);
        }
    }
}

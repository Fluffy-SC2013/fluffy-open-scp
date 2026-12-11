use super::*;
use crate::road_asset::{GRAPHICS, SIM, build, default_schema, payload};
use serde_json::json;

// Inspect the resource rows and the emitted RW4 triangles, including the
// asymmetric side whose intersection matching bounds extend past the mesh.
#[test]
fn road_junction_roles_and_end_caps_follow_the_saved_cross_section() {
    let Some(source) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
        return;
    };
    let root = std::env::temp_dir().join(format!(
        "junction-{}",
        crate::asset_build_m1::events::now_ms()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let id = 0xA531_C024u32;
    let mut schema = default_schema("Junction", Some(std::path::Path::new(&source)));
    schema["identity"] = json!(id);
    schema["recipe"] = json!("mediumStreet");
    schema["baseRecipe"] = json!("mediumStreet");
    let profile = [
        ("walk", 3.0),
        ("margin", 0.75),
        ("trees", 1.25),
        ("backward", 3.2),
        ("median", 1.0),
        ("margin", 1.0),
        ("forward", 3.2),
        ("trees", 1.0),
        ("walk", 3.0),
    ];
    schema["section"] = json!(
        profile
            .iter()
            .enumerate()
            .map(|(i, (k, w))| json!({"id":i.to_string(),"kind":k,"width":w}))
            .collect::<Vec<_>>()
    );
    let result = build(&root, &schema.to_string(), None).unwrap();
    let pkg = Package::open(&result.path).unwrap();
    assert!(pkg.entry(property_id(SIM, id)).is_some());
    let mut gfx = property(&pkg, property_id(GRAPHICS, id)).unwrap();
    for field in [0x0953_2375, 0x1024_8904, 0x107E_2B61, 0x1048_5F9D] {
        let key = composition::key_mut(&mut gfx, field).unwrap();
        let appearance = property(&pkg, property_id(key.group, key.instance)).unwrap();
        let tags = composition::column(&appearance, TAGS).unwrap();
        let models = composition::column(&appearance, MODEL).unwrap();
        let mut bounds_by_role: [Vec<(f32, f32)>; 4] = Default::default();
        let mut cap_rows = [Vec::new(), Vec::new()];
        let mut walls = Vec::new();
        for (i, tag) in tags.iter().enumerate() {
            let Value::Key(tag) = tag else {
                panic!("expected tag")
            };
            let Value::Key(model) = &models[i] else {
                panic!("expected model key")
            };
            let Value::Vector3(point) = composition::column(&appearance, OFFSET).unwrap()[i] else {
                panic!("expected position")
            };
            if point[2] < -1.0 {
                let Value::Key(wall) = &composition::column(&appearance, KEYS).unwrap()[i] else {
                    panic!("expected wall ribbon")
                };
                let (edge, angle, side_tag) = match wall.instance {
                    0x4CAE_DDC1 => (-9.2, -90.0, 0xE816_F049),
                    0xA83E_46F5 => (8.2, 90.0, 0x003E_B432),
                    _ => panic!("unexpected below-grade component"),
                };
                assert!((point[0] - edge).abs() < 1e-4);
                assert_eq!(
                    composition::column(&appearance, ROTATION).unwrap()[i],
                    Value::Vector3([0.0, angle, 0.0])
                );
                assert_eq!(tag.instance, side_tag);
                walls.push((wall.instance, point[2]));
                continue;
            }
            if let Some(role) = [0xE816_F049, 0x4A00_A8C3, 0x9FDD_012C, 0x003E_B432]
                .iter()
                .position(|v| *v == tag.instance)
            {
                if role == 0 || role == 3 {
                    assert_ne!(
                        model.instance, 0,
                        "tee shoulder must accept the native component offset"
                    );
                    let part = property(&pkg, property_id(model.group, model.instance)).unwrap();
                    let Value::BoundingBox { min, max } =
                        &part.get(0x00F9_EFBA).unwrap().array().unwrap()[0]
                    else {
                        panic!("expected bounds")
                    };
                    bounds_by_role[role].push((min[0], max[0]));
                } else {
                    let Value::Key(group) = &composition::column(&appearance, KEYS).unwrap()[i]
                    else {
                        panic!("expected carriageway group")
                    };
                    let children =
                        property(&pkg, property_id(group.group, group.instance)).unwrap();
                    for (j, child) in composition::column(&children, KEYS)
                        .unwrap()
                        .iter()
                        .enumerate()
                    {
                        let Value::Key(key) = child else {
                            panic!("expected ribbon")
                        };
                        let ribbon = property(&pkg, property_id(key.group, key.instance)).unwrap();
                        let Value::Vector3(offset) =
                            composition::column(&children, OFFSET).unwrap()[j]
                        else {
                            panic!("expected offset")
                        };
                        let Value::Vector3(scale) =
                            composition::column(&children, SCALE).unwrap()[j]
                        else {
                            panic!("expected scale")
                        };
                        let half =
                            (vector2(&ribbon, 0x0D94_2BD1).unwrap()[0] * scale[0]).abs() * 0.5;
                        bounds_by_role[role].push((offset[0] - half, offset[0] + half));
                    }
                }
            } else if tag.instance == START_CAP || tag.instance == END_CAP {
                cap_rows[usize::from(tag.instance == END_CAP)].push(*model);
            }
        }
        if matches!(field, 0x0953_2375 | 0x1024_8904) {
            assert_eq!(
                walls,
                [
                    (0xA83E_46F5, -19.9),
                    (0x4CAE_DDC1, -19.9),
                    (0xA83E_46F5, -59.9),
                    (0x4CAE_DDC1, -59.9)
                ]
            );
        } else {
            assert!(walls.is_empty());
        }
        // The four-way template intersects pairs of these intervals: each
        // arm must partition its entire matching width, including the axis.
        for (role, bounds) in bounds_by_role.iter_mut().enumerate() {
            bounds.sort_by(|a, b| a.0.total_cmp(&b.0));
            for pair in bounds.windows(2) {
                assert!((pair[0].1 - pair[1].0).abs() < 1e-4);
            }
            let (left, right) = [(-9.2, -4.2), (-4.2, 0.0), (0.0, 4.2), (4.2, 9.2)][role];
            assert!((bounds.first().unwrap().0 - left).abs() < 1e-4);
            assert!((bounds.last().unwrap().1 - right).abs() < 1e-4);
        }
        assert_eq!(cap_rows[0], cap_rows[1]);
        if cap_rows[0].is_empty() {
            assert_eq!(field, 0x1048_5F9D);
            continue;
        }
        let mut seam = Vec::new();
        let mut area = 0.0;
        for model in &cap_rows[0] {
            let bytes = payload(
                &pkg,
                ResourceId {
                    type_id: 0x2F4E_681B,
                    group: model.group,
                    instance: model.instance,
                },
            )
            .unwrap();
            let rw = rw4::Rw4File::parse(&bytes).unwrap();
            for section in rw
                .sections()
                .iter()
                .filter(|s| s.type_code == rw4::SectionType::MESH)
            {
                let mesh = rw.decode_mesh(&bytes, section.number).unwrap();
                let points: Vec<_> = mesh
                    .vertices
                    .iter()
                    .map(|v| v.position().unwrap())
                    .collect();
                seam.extend(points.iter().filter(|p| p[1].abs() < 1e-5).map(|p| p[0]));
                for [a, b, c] in mesh.triangles {
                    let [a, b, c] = [a, b, c].map(|i| points[i as usize]);
                    area +=
                        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() * 0.5;
                }
            }
        }
        let mut x = -9.2f32;
        for (_, width) in profile {
            assert!(
                seam.iter().any(|p| (p - x).abs() < 1e-4),
                "missing cap edge at {x}"
            );
            x += width as f32;
        }
        assert!(seam.iter().any(|p| (p - x).abs() < 1e-4));
        let expected = 12.0 * 8.7f32.powi(2) * (std::f32::consts::PI / 24.0).sin();
        assert!(
            (area - expected).abs() < 0.01,
            "overlap or hole: {area}, expected {expected}"
        );
    }
}

#[test]
fn road_junction_splits_material_changes_but_keeps_adjacent_native_ribbons_together() {
    let Some(source) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
        return;
    };
    let game = Package::open(std::path::Path::new(&source).join("SimCity_Game.package")).unwrap();
    let donor = property(&game, property_id(APPEARANCE, 0x22A8_5851)).unwrap();
    let materials = [-9.0, 9.0, 3.0, -9.0].map(|x| {
        let row = source_row(&donor, x).unwrap();
        mesh::Surface::from_ribbon(&component(&game, &donor, row).unwrap()).unwrap()
    });
    // The two sidewalk ribbons share the tile texture. The asphalt between
    // the second and fourth ribbon must keep its own sweep and leave no gap.
    assert_eq!(
        junction::material_runs(0..4, &materials),
        [0..2, 2..3, 3..4]
    );
}

#![cfg(all(feature = "visual", feature = "save", feature = "properties"))]
use openscp_sdk::{
    ResourceId,
    properties::region_state::{self, RegionState, StateCurve, StateUnit},
    save::{Limits, Save},
    visual::{
        city::City,
        playback::{Camera, Pose, channel},
    },
};
use std::time::Duration;
fn data() -> Vec<u8> {
    let unit = || StateUnit {
        id: 42,
        graphics_group: 3,
        graphics_state: 7,
        position: [100., -200., -750.],
        scale: 2.,
        rotation: [0., -1., 0., 1., 0., 0., 0., 0., 1.],
    };
    let mut d = region_state::write_state(&RegionState {
        version: 20,
        environment: 123,
        maps: vec![],
        units: vec![unit(), unit()],
        curves: vec![StateCurve {
            path: 0,
            entry_id: 56,
            controls: [[1., 2., 3.]; 4],
        }],
    })
    .unwrap();
    // v20 minimal header: tick at 24, first UID at 40 + 12 + 8.
    d[24..28].copy_from_slice(&1234u32.to_be_bytes());
    d[60..64].copy_from_slice(&99u32.to_be_bytes());
    d
}
fn camera() -> Camera {
    Camera {
        cut: 0,
        pose: Pose::new([0.; 3], [0., 0., 0., 1.]).unwrap(),
    }
}
fn model() -> ResourceId {
    ResourceId {
        type_id: 0x2f4e681b,
        group: 0,
        instance: 123,
    }
}
#[test]
fn preserves_uid_slot_scale_rotation_and_missing_bindings() {
    let bytes = data();
    let s = Save::parse(&bytes, Limits::default()).unwrap();
    let c = City::read(&s, 2, 1).unwrap();
    assert_eq!(c.header.environment, 123);
    assert_eq!(c.curves[0].entry_id, 56);
    assert_eq!(c.units[0].key(), 99u64 << 32);
    assert_eq!(c.units[1].key(), 1);
    assert_eq!(c.units[0].state.id, c.units[1].state.id);
    let batch = c
        .prepare(Duration::ZERO, camera(), |u| {
            (u.identity.slot == 0).then_some((model(), 12))
        })
        .unwrap();
    assert_eq!(batch.unresolved, [c.units[1].identity]);
    assert_eq!(batch.snapshot.tick, 1234);
    let (_, player) = channel(batch.snapshot);
    let mut n = 0;
    player.frame(Duration::ZERO, Duration::ZERO).visit(|e| {
        n += 1;
        let mut m = e.pose.matrix();
        for x in &mut m[..12] {
            *x *= batch.scales[&e.id];
        }
        assert_eq!(e.model, model());
        assert_eq!(e.generation, 12);
        assert!((m[1] + 2.).abs() < 1e-5);
        for (a, b) in m.iter().zip(c.units[0].matrix()) {
            assert!((a - b).abs() < 1e-5);
        }
    });
    assert_eq!(n, 1);
    assert_eq!(s.original_bytes(), bytes);
}
#[test]
fn rejects_limits_bad_transform_and_truncation() {
    let mut d = data();
    let s = Save::parse(&d, Limits::default()).unwrap();
    assert!(City::read(&s, 1, 1).is_err());
    assert!(City::read(&s, 2, 0).is_err());
    let mut c = City::read(&s, 2, 1).unwrap();
    c.units[0].state.rotation[0] = 0.7;
    assert_eq!(
        c.prepare(Duration::ZERO, camera(), |_| Some((model(), 0)))
            .err()
            .unwrap()
            .code(),
        "visual.city_transform"
    );
    d.pop();
    let s = Save::parse(&d, Limits::default()).unwrap();
    assert!(City::read(&s, 2, 1).is_err());
}

#[test]
fn saved_axes_move_off_center_geometry_without_moving_the_anchor() {
    let bytes = data();
    let save = Save::parse(&bytes, Limits::default()).unwrap();
    let mut city = City::read(&save, 2, 1).unwrap();
    let unit = &mut city.units[0];
    // Non-cardinal clockwise basis. A transpose flips the road-facing side.
    unit.state.rotation = [0.8, -0.6, 0., 0.6, 0.8, 0., 0., 0., 1.];
    let m = unit.matrix();
    let world = |x: f32, y: f32, z: f32| -> [f32; 3] {
        std::array::from_fn(|i| m[i] * x + m[i + 4] * y + m[i + 8] * z + m[12 + i])
    };
    assert_eq!(world(0., 0., 0.), [100., -200., -750.]);
    assert_eq!(world(5., 0., 1.), [108., -206., -748.]);
    assert_eq!(world(0., 5., 0.), [106., -192., -750.]);
}

#[cfg(feature = "restoration")]
#[test]
#[ignore = "requires local Las Vegas tick 22276 and retail package set"]
fn las_vegas_static_model_coverage() {
    use openscp_sdk::{package::Package, restoration};
    let path = std::path::PathBuf::from(std::env::var_os("OPENSCP_MAP_SOURCE_DIR").unwrap());
    let input = std::fs::read(std::env::var_os("OPENSCP_CITY_EGB").unwrap()).unwrap();
    let save = Save::parse(&input, Limits::default()).unwrap();
    let city = City::read(&save, 100_000, 200_000).unwrap();
    assert_eq!(
        (city.header.environment, city.header.ticks, city.units.len()),
        (0xf3ee9272, 22276, 2141)
    );
    let packs: Vec<_> = restoration::package_paths(&path)
        .unwrap()
        .iter()
        .map(|p| Package::open(p).unwrap())
        .collect();
    let map=packs.iter().find(|p|p.path().file_name().unwrap()=="OpenSCP_eca45db1554ab80f26069d18548281bed4ef7a44fca6aa3e02b9f6c3e21d69ac.package").unwrap();
    let (colored, atlas) = restoration::facade::inspection_with_interiors(
        &city,
        map,
        &packs,
        2_000_000,
        128 << 20,
        128 << 20,
        192 << 20,
    )
    .unwrap();
    let (gray, empty) = restoration::facade::inspection(&city, map, &packs, 2_000_000, 0).unwrap();
    assert!(empty.textures.is_empty());
    assert!(
        empty
            .models
            .values()
            .flat_map(|m| &m.surfaces)
            .all(|s| s.maps.is_none())
    );
    assert_eq!(colored.batches.len(), gray.batches.len());
    assert!(empty.models.values().all(|m| m.frames.is_empty()));
    assert!(
        empty
            .models
            .values()
            .all(|m| m.seeds.is_empty() && m.surfaces.iter().all(|s| s.interiors.is_none()))
    );
    let mut rooms = 0;
    let mut normals = 0;
    let mut textured = 0;
    for (batch, plain) in colored.batches.iter().zip(&gray.batches) {
        assert_eq!(batch.model, plain.model);
        assert_eq!(batch.vertices, plain.vertices);
        assert_eq!(batch.indices, plain.indices);
        let m = &atlas.models[&batch.model];
        assert_eq!(m.seeds.len(), batch.vertices.len());
        if m.surfaces.iter().all(|s| s.interiors.is_some()) {
            rooms += batch.instances.len();
        }
        for s in &m.surfaces {
            if let Some(pair) = s.interiors {
                assert!(s.maps.is_some());
                for id in pair {
                    let t = &atlas.textures[id];
                    assert!(
                        matches!(&t.pixels,restoration::facade::Pixels::Rgba(p) if p.len()==t.width*t.height*4)
                    );
                }
            }
        }
        assert_eq!(m.frames.len(), batch.vertices.len());
        if m.surfaces.iter().all(|s| s.normal_map.is_some()) {
            normals += batch.instances.len();
        }
        for s in &m.surfaces {
            if let Some(id) = s.normal_map {
                assert!(s.maps.is_some());
                let t = &atlas.textures[id];
                assert!(
                    matches!(&t.pixels,restoration::facade::Pixels::Rgba(p) if p.len()==t.width*t.height*4)
                );
            }
        }
        assert_eq!(m.attributes.len(), batch.vertices.len());
        let mut end = 0;
        for s in &m.surfaces {
            assert_eq!(s.first_index, end);
            end += s.index_count;
            if let Some([params, tint, palette]) = s.maps {
                use restoration::facade::Pixels;
                assert!(matches!(atlas.textures[params].pixels, Pixels::Params(_)));
                for id in [tint, palette] {
                    let t = &atlas.textures[id];
                    assert!(matches!(&t.pixels,Pixels::Rgba(v) if v.len()==4*t.width*t.height));
                }
            }
        }
        assert_eq!(end, batch.indices.len());
        if m.surfaces.iter().all(|r| r.maps.is_some()) {
            textured += batch.instances.len();
        }
    }
    assert!(rooms >= 2093, "interior bindings: {rooms}");
    assert!(normals >= 2093, "normal-mapped instances: {normals}");
    assert!(textured >= 2093, "fully textured instances: {textured}");
    drop((colored, gray, atlas, empty));
    for detail in [false, true] {
        let view = if detail {
            restoration::inspection(&city, map, &packs, 2_000_000)
        } else {
            restoration::overview(&city, map, &packs, 2_000_000)
        }
        .unwrap();
        let mut covered = std::collections::HashSet::new();
        let mut slots = std::collections::HashMap::new();
        for batch in &view.batches {
            assert!(!batch.indices.is_empty());
            for i in &batch.instances {
                assert!(covered.insert(i.key));
                assert_eq!(i.binding.model, batch.model);
                slots.insert(i.key as u32, i);
            }
        }
        for &(key, reason) in &view.unresolved {
            assert!(covered.insert(key));
            assert!(
                matches!(
                    reason,
                    restoration::Missing::Property(_) | restoration::Missing::Lod(_)
                ),
                "slot {}: {reason:?}",
                key as u32
            );
        }
        for unit in &city.units {
            assert!(covered.contains(&unit.key()));
            if let Some(i) = slots.get(&unit.identity.slot) {
                assert_eq!(i.matrix, unit.matrix())
            }
        }
        assert!(slots.len() >= 2097);
        for (slot, variant, source) in [
            (179, 0x938678be, 0x85a5e95c),
            (2307, 0x938678be, 0x85a5e95c),
            (739, 0xa8b3f49c, 0xe619095a),
        ] {
            let b = slots[&slot].binding;
            assert_eq!(
                (b.graphics.instance, b.lod_source.instance),
                (variant, source)
            );
            assert_ne!(b.lod_package, b.graphics_package);
        }
        for (slot, id) in [
            (32, 0x94c243eb),
            (33, 0x2efe7959),
            (469, 0x9ac06c93),
            (221, 0x4dc31f9b),
        ] {
            let b = slots[&slot].binding;
            assert_eq!(b.root.instance, id);
            if detail {
                assert_eq!(b.model.instance, id);
            }
        }
        assert!(slots[&2223].binding.normal_preview);
        assert!(
            view.indices
                .iter()
                .all(|&i| (i as usize) < view.terrain.len())
        );
    }
}

#[cfg(feature = "restoration")]
#[test]
#[ignore = "requires OPENSCP_FEED_TEST_DIR pointing at a fresh scratch directory"]
fn saved_city_feed_retries_partial_files_and_rotations() {
    use openscp_sdk::restoration::{Overview, feed::SavedCityFeed};
    use std::fs;
    let dir = std::path::PathBuf::from(std::env::var_os("OPENSCP_FEED_TEST_DIR").unwrap());
    fs::create_dir(&dir).unwrap();
    let mut feed = SavedCityFeed::new(&dir).unwrap();
    let render = |city: &City| {
        Ok(Overview {
            batches: vec![],
            unresolved: vec![],
            points: city.units.iter().map(|u| u.state.position).collect(),
            lines: vec![],
            terrain: vec![],
            indices: vec![],
        })
    };
    assert!(feed.poll(render).unwrap().is_none());
    let initial = dir.join("state_file_1234_100.egb");
    fs::write(&initial, data()).unwrap();
    assert_eq!(feed.poll(render).unwrap().unwrap().header.ticks, 1234);
    assert!(
        feed.poll(|_| panic!("unchanged snapshot rebuilt"))
            .unwrap()
            .is_none()
    );
    let next = dir.join("state_file_1235_110.egb");
    fs::write(&next, b"partial").unwrap();
    assert!(feed.poll(render).is_err());
    let mut bytes = data();
    bytes[24..28].copy_from_slice(&1235u32.to_be_bytes());
    fs::write(&next, &bytes).unwrap();
    assert!(
        feed.poll(|_| Err(openscp_sdk::visual::city::Error::Terrain))
            .is_err()
    );
    let restored = feed
        .poll_with_save(|city, save| {
            assert_eq!(save.decoded_bytes(), bytes);
            render(city)
        })
        .unwrap()
        .unwrap();
    assert_eq!(restored.header.ticks, 1235);
    let third = dir.join("state_file_1236_120.egb");
    bytes[24..28].copy_from_slice(&1236u32.to_be_bytes());
    fs::write(&third, &bytes).unwrap();
    let fourth = dir.join("state_file_1237_130.egb");
    assert!(
        feed.poll(|city| {
            bytes[24..28].copy_from_slice(&1237u32.to_be_bytes());
            fs::write(&fourth, &bytes).unwrap();
            render(city)
        })
        .unwrap()
        .is_none()
    );
    assert_eq!(feed.poll(render).unwrap().unwrap().header.ticks, 1237);
    for file in [initial, next, third, fourth] {
        fs::remove_file(file).unwrap()
    }
    fs::remove_dir(dir).unwrap();
}

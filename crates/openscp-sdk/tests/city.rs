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

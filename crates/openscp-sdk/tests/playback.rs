#![cfg(feature = "visual")]
use openscp_sdk::{
    ResourceId,
    visual::{
        playback::*,
        timeline::{Error as Clock, Snapshot},
    },
};
use std::time::Duration;
const GAP: Duration = Duration::from_millis(100);
fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
fn pose(x: f32) -> Pose {
    Pose::new([x, 0., 0.], [0., 0., 0., 1.]).unwrap()
}
fn instance(id: u64, x: f32) -> Instance {
    Instance {
        id,
        generation: 1,
        model: ResourceId {
            type_id: 1,
            group: 2,
            instance: 3,
        },
        pose: pose(x),
    }
}
fn sample(t: u64, entities: Vec<Instance>) -> Snapshot<World> {
    Snapshot {
        at: ms(t),
        tick: t,
        value: World::new(
            Camera {
                cut: 0,
                pose: pose(t as f32),
            },
            entities,
            20,
        )
        .unwrap(),
    }
}
fn items(f: &Frame) -> Vec<Instance> {
    let mut v = vec![];
    f.visit(|e| v.push(e));
    v
}

#[test]
fn lifecycle_changes_are_discrete_and_input_order_is_irrelevant() {
    let mut reused = instance(2, 900.);
    reused.generation += 1;
    let mut swapped = instance(4, 10.);
    swapped.model.instance = 5;
    let (mut tx, rx) = channel(sample(
        0,
        vec![
            instance(4, 0.),
            instance(3, 0.),
            instance(2, 0.),
            instance(1, 0.),
        ],
    ));
    tx.publish(sample(
        100,
        vec![swapped, instance(0, 4.), reused, instance(3, 10.)],
    ))
    .unwrap();
    let mid = rx.frame(ms(50), GAP);
    assert_eq!(mid.ticks(), (0, 100));
    assert_eq!(mid.phase(), Phase::Interpolated);
    assert_eq!(
        items(&mid),
        vec![
            instance(1, 0.),
            instance(2, 0.),
            instance(3, 5.),
            instance(4, 0.)
        ]
    );
    assert_eq!(
        items(&rx.frame(ms(100), GAP)),
        vec![instance(0, 4.), reused, instance(3, 10.), swapped]
    );
}

#[test]
fn pause_camera_cut_and_short_arc() {
    let mut start = instance(1, 0.);
    start.pose = Pose::new([0.; 3], [0., 0., 0., -1.]).unwrap();
    let mut end = instance(1, 10.);
    end.pose = Pose::new([10., 0., 0.], [0., 0., 1., 1.]).unwrap();
    let (mut tx, rx) = channel(sample(0, vec![start]));
    tx.publish(Snapshot {
        tick: 0,
        at: ms(100),
        value: World::new(
            Camera {
                cut: 1,
                pose: pose(500.),
            },
            vec![end],
            1,
        )
        .unwrap(),
    })
    .unwrap();
    let frame = rx.frame(ms(50), GAP);
    assert_eq!(frame.camera(None), pose(0.));
    assert_eq!(frame.camera(Some(pose(5.))), pose(5.));
    let m = items(&frame)[0].pose.matrix();
    assert_eq!(m[12], 5.);
    assert!((m[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
    assert!((m[1] - m[0]).abs() < 1e-5);
    let held = rx.frame(ms(500), GAP);
    assert_eq!(held.camera(None), pose(500.));
    assert_eq!(held.camera(Some(pose(8.))), pose(8.));
    assert_eq!(held.phase(), Phase::Held);
}

#[test]
fn rejects_invalid_input_without_evicting_previous_samples() {
    let c = Camera {
        pose: pose(0.),
        cut: 0,
    };
    let e = instance(0, 0.);
    assert!(matches!(
        World::new(c, vec![e, e], 2),
        Err(Error::Duplicate)
    ));
    assert!(matches!(World::new(c, vec![e], 0), Err(Error::Limit)));
    assert_eq!(Pose::new([0.; 3], [0.; 4]), Err(Error::Pose));
    assert_eq!(Pose::new([f32::NAN; 3], [1.; 4]), Err(Error::Pose));
    assert_eq!(Pose::new([0.; 3], [f32::INFINITY; 4]), Err(Error::Pose));
    let (mut tx, rx) = channel(sample(10, vec![]));
    assert_eq!(
        tx.publish(sample(10, vec![])),
        Err(Error::Clock(Clock::TimeOrder))
    );
    let mut stale = sample(20, vec![]);
    stale.tick = 1;
    assert_eq!(tx.publish(stale), Err(Error::Clock(Clock::TickReset)));
    tx.publish(sample(500, vec![])).unwrap();
    let frame = rx.frame(ms(250), GAP);
    assert_eq!(frame.phase(), Phase::Gap);
    assert_eq!(frame.camera(None), pose(10.));
    assert_eq!(rx.frame(ms(500), GAP).phase(), Phase::Exact);
}

#[test]
fn readers_keep_stable_pairs_across_eviction() {
    let (mut tx, rx) = channel(sample(0, vec![instance(1, 0.)]));
    for n in [10, 20] {
        tx.publish(sample(n, vec![instance(1, n as f32)])).unwrap();
    }
    let old = rx.frame(ms(5), GAP);
    let other = rx.clone();
    std::thread::scope(|s| {
        let writer = s.spawn(move || {
            for n in 21..=1000 {
                tx.publish(sample(n, vec![instance(1, n as f32)])).unwrap();
            }
        });
        for _ in 0..1000 {
            let frame = other.frame(ms(2000), GAP);
            assert_eq!(items(&frame)[0].pose, frame.camera(None));
        }
        writer.join().unwrap();
    });
    assert_eq!(items(&old)[0].pose, pose(5.));
    assert_eq!(rx.frame(ms(5), GAP).phase(), Phase::BeforeHistory);
    assert_eq!(rx.frame(ms(5), GAP).ticks(), (998, 998));
}

#[test]
fn jitter_pause_and_recovery_never_predict_motion() {
    let mut tx_time = 0;
    let (mut tx, rx) = channel(sample(0, vec![instance(1, 0.)]));
    let mut last = 0.;
    let arrivals = [0, 37, 82, 130, 450, 474, 534];
    let mut saw_gap = false;
    for now in 0..=720 {
        if now != 0 && arrivals.contains(&now) {
            tx.publish(sample(now, vec![instance(1, now as f32)]))
                .unwrap();
            tx_time = now;
        }
        let target = ms(now).saturating_sub(ms(50));
        let f = rx.frame(target, GAP);
        let x = f.camera(None).position()[0];
        assert_eq!(items(&f)[0].pose.position()[0], x);
        assert!(x >= last && x <= tx_time as f32);
        if (181..=449).contains(&now) {
            assert_eq!(f.phase(), Phase::Held);
            assert_eq!(x, 130.);
        }
        if f.phase() == Phase::Gap {
            saw_gap = true;
            assert_eq!(x, 130.);
        }
        if now == 500 {
            assert_eq!(x, 450.);
        }
        if now > 584 {
            assert_eq!(x, 534.);
        }
        last = x;
    }
    assert!(saw_gap);
}

#[test]
fn presentation_independent_clocks_pause_jump_and_camera() {
    use openscp_sdk::visual::presentation::{Clocks, Layer::*};
    let world = |x| (0..4).map(|i| instance(i, x)).collect();
    let (mut tx, rx) = channel(sample(0, world(0.)));
    tx.publish(sample(100, world(100.))).unwrap();
    let mut clocks = Clocks::new([ms(50), ms(25), ms(100), ms(0)]);
    let mut poses = [0.; 4];
    for (t, expected) in [
        (0, [1; 4]),
        (25, [0, 1, 0, 1]),
        (25, [0; 4]),
        (10, [0; 4]),
        (50, [1, 1, 0, 1]),
        (900, [1; 4]),
    ] {
        let f = rx.frame(ms(t), GAP);
        let counts = clocks.update(
            ms(t),
            &f,
            |e| [Pedestrian, Vehicle, Light, Swarm][e.id as usize],
            |_| false,
            |e| {
                let x = &mut poses[e.id as usize];
                assert!(e.pose.position()[0] >= *x);
                *x = e.pose.position()[0];
            },
        );
        assert_eq!(counts, expected);
        if t == 50 {
            assert_eq!(poses, [50., 50., 0., 50.]);
        }
        assert_eq!(f.camera(Some(pose(200.))), pose(200.));
    }
    assert_eq!(poses, [100.; 4]);
}

//! Deterministic virtual-clock workload. No screen capture, sleep or GPU.
use openscp_sdk::{
    ResourceId,
    visual::{playback::*, timeline::Snapshot},
};
use std::time::{Duration, Instant};
const COUNT: usize = 32768;
fn pose(x: f32) -> Pose {
    Pose::new([x, 0., 0.], [0., 0., 0., 1.]).unwrap()
}
fn sample(tick: u64, hz: u64) -> Snapshot<World> {
    let x = (tick * 60 / hz) as f32;
    let model = ResourceId {
        type_id: 0x2f4e681b,
        group: 0,
        instance: 1,
    };
    let entities = (0..COUNT)
        .map(|i| Instance {
            id: i as u64,
            generation: 0,
            model,
            pose: pose(x + i as f32),
        })
        .collect();
    Snapshot {
        at: Duration::from_secs(tick) / hz as u32,
        tick,
        value: World::new(
            Camera {
                pose: pose(x),
                cut: 0,
            },
            entities,
            COUNT,
        )
        .unwrap(),
    }
}
fn main() {
    for hz in [10, 20, 30] {
        let (mut producer, player) = channel(sample(0, hz));
        let delay = 60 / hz;
        let mut last = 0.;
        let mut times = Vec::new();
        let mut interpolated = 0;
        let mut checksum = 0.;
        for now in 0..=60 + delay {
            if now > 0 && now <= 60 && now % delay == 0 {
                producer.publish(sample(now / delay, hz)).unwrap();
            }
            if now < delay {
                continue;
            }
            let at = Duration::from_secs(now - delay) / 60;
            let start = Instant::now();
            let f = player.frame(at, Duration::from_millis(101));
            let mut count = 0;
            f.visit(|entity| {
                let m = std::hint::black_box(entity.pose.matrix());
                checksum += f64::from(m[12]);
                count += 1;
            });
            times.push(start.elapsed().as_micros());
            assert_eq!(count, COUNT);
            let x = f.camera(None).position()[0];
            assert!(x >= last && (x - (now - delay) as f32).abs() < 0.001);
            last = x;
            if f.phase() == Phase::Interpolated {
                interpolated += 1;
            }
        }
        assert_eq!(interpolated, 60 - hz);
        assert_eq!(
            player
                .frame(Duration::from_secs(3), Duration::ZERO)
                .camera(None),
            pose(60.)
        );
        // Sum of i + frame for every entity i and frame in 0..=60.
        let expected = 61 * COUNT as u64 * (COUNT as u64 - 1) / 2 + COUNT as u64 * 1830;
        assert_eq!(checksum, expected as f64);
        times.sort_unstable();
        println!(
            "source={hz}Hz target=60Hz delay={:.1}ms samples=61 interpolated={interpolated} entities={COUNT} CPU p50={}us p95={}us checksum={checksum}",
            1000. / hz as f64,
            times[30],
            times[57]
        );
    }
}

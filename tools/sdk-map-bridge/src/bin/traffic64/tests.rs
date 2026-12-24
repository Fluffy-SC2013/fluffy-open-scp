use super::service::Service;
fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|v| v.to_le_bytes()).collect()
}
fn graph() -> Vec<u8> {
    // One road, two terminal junctions.
    bytes(&[1, 2, 2, 131072, 0, 0, 1, 0, 1, 0, 0, 0, 1, 0])
}
fn loaded() -> Service {
    let mut state = Service::default();
    assert_eq!(state.apply(1, 1, 1, &graph()), Some(vec![64]));
    state
}
const ONE: u32 = 1f32.to_bits();

#[test]
fn malformed_world_cannot_retire_the_previous_epoch() {
    let mut s = loaded();
    let mut bad = graph();
    for end in 0..bad.len() {
        assert!(s.apply(1, 2, 1, &bad[..end]).is_none())
    }
    bad[28] = 1;
    assert!(s.apply(1, 2, 1, &bad).is_none());
    assert!(s.apply(1, 1, 2, &graph()).is_none());
    assert!(s.apply(7, 1, 2, &[]).is_some());
    assert!(s.apply(7, 1, 2, &[]).is_none());
    assert!(s.apply(1, 1, 3, &graph()).is_none());
    assert!(s.apply(1, 2, 1, &graph()).is_some());
}
#[test]
fn invalid_batch_is_atomic_and_a_paired_direction_uses_reverse_demand() {
    let mut s = loaded();
    let mut pool = [0, ONE, 0, 3, ONE, 8, 1];
    for invalid in [f32::NAN, f32::INFINITY, -1.] {
        pool[1] = invalid.to_bits();
        assert!(s.apply(2, 1, 2, &bytes(&pool)).is_none());
    }
    pool[1] = ONE;
    assert!(s.apply(2, 1, 2, &bytes(&pool)).is_some());
    assert!(
        s.apply(3, 1, 3, &bytes(&[0, 2, 0, 1, 1, 1, 1, ONE, 100, 2]))
            .is_none()
    );
    let out = s
        .apply(3, 1, 3, &bytes(&[0, 2, 0, 10, 0, 2, 0, 1]))
        .unwrap();
    assert_eq!(&out[2..], &[(-8f32).to_bits(); 4]);
    assert!(s.apply(6, 1, 3, &bytes(&[0, 2, 0])).is_none());
}
#[test]
fn stale_lanes_and_invalid_tail_do_not_consume_a_reservation() {
    let mut s = loaded();
    let lanes = bytes(&[
        1,
        0,
        3,
        100f32.to_bits(),
        0,
        ONE,
        0,
        ONE,
        0,
        ONE,
        1,
        0.1f32.to_bits(),
        1.5f32.to_bits(),
    ]);
    assert!(s.apply(4, 1, 2, &lanes).is_some());
    assert!(
        s.apply(
            5,
            1,
            3,
            &bytes(&[2, 0, 2, 1, 0, 0, 1, 7, 0, 2, 0, 0, 1, 8, 0])
        )
        .is_none()
    );
    let plan = bytes(&[2, 0, 1, 1, 0, 0, 1, 7, 0]);
    assert_eq!(s.apply(5, 1, 3, &plan), Some(vec![0]));
    assert_eq!(s.apply(5, 1, 4, &plan), Some(vec![0]));
    assert_eq!(
        s.apply(5, 1, 5, &bytes(&[2, 0, 1, 1, 0, 0, 1, 0, 2])),
        Some(vec![u32::MAX])
    );
    assert!(s.apply(4, 1, 6, &lanes).is_some());
    assert!(s.apply(5, 1, 7, &plan).is_none());
}
#[test]
fn directional_sink_order_and_capacity_updates() {
    let mut s = loaded();
    s.apply(2, 1, 2, &bytes(&[0, ONE, 10, 1, ONE, 11, 1]))
        .unwrap();
    s.apply(3, 1, 3, &bytes(&[0, 2, 0, 50, 0, 0])).unwrap();
    let sinks = bytes(&[0, 2, 0, 1, 2, 2, 1, 1, 1, 0, 1, 0]);
    assert_eq!(s.apply(8, 1, 4, &sinks), Some(vec![0, 1]));
    s.apply(3, 1, 5, &bytes(&[0, 2, 0, 50, 1, 0, 0, ONE, 0]))
        .unwrap();
    assert_eq!(s.apply(8, 1, 6, &bytes(&[0, 2, 0, 0])), Some(vec![1]));
}

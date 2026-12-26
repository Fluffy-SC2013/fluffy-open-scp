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

fn hot(slot: u32) -> [u32; 16] {
    // Equal (stale) keys, edge 1 precedes edge 0. Heapify would reorder.
    [
        slot,
        2,
        0,
        1,
        9f32.to_bits(),
        ONE,
        ONE,
        0,
        1,
        0,
        0,
        9f32.to_bits(),
        ONE,
        ONE,
        0,
        1,
    ]
}
#[test]
fn warm_rejects_inconsistent_rank_order_or_input_before_install() {
    let mut s = loaded();
    let good = hot(0);
    for (idx, x) in [
        (1, 3),
        (3, 0),
        (3, u32::MAX),
        (3, 2),
        (9, ONE),
        (6, f32::NAN.to_bits()),
        (11, f32::INFINITY.to_bits()),
        (15, 0),
        (8, 4),
    ] {
        let mut bad = good;
        bad[idx] = x;
        assert!(s.apply(10, 1, 2, &bytes(&bad)).is_none());
    }
    assert!(s.apply(10, 1, 2, &bytes(&good[..15])).is_none());
    assert_eq!(s.apply(10, 1, 2, &bytes(&good)), Some(vec![0, 0, 2]));
    assert!(s.apply(10, 1, 3, &bytes(&good)).is_none());
    let page = bytes(&[0, 2, 0, 2, 0, 0, 2]);
    let before = s.apply(11, 1, 3, &page).unwrap();
    assert_eq!((before[2], before[6]), (1, 0));
    // The older key causes a requeue, not a propagation.
    assert_eq!(
        s.apply(12, 1, 4, &bytes(&[1, 0, 2, 0, 1])),
        Some(vec![1, 2])
    );
    assert!(s.apply(11, 1, 5, &page).is_none());
    let after = s.apply(11, 1, 5, &bytes(&[0, 2, 0, 4, 0, 0, 2])).unwrap();
    assert_eq!(
        (after[2], after[6], after[5], after[7]),
        (0, 1, ONE, 9f32.to_bits())
    );
    assert!(s.apply(11, 1, 6, &bytes(&[0, 2, 0, 4, 0, 1, 2])).is_none());
    assert!(s.apply(11, 1, 6, &bytes(&[0, 2, 0, 4, 0, 1, 0])).is_none());
    assert!(s.apply(6, 1, 6, &bytes(&[0, 2, 0])).is_some());
    assert!(s.apply(10, 1, 7, &bytes(&good)).is_some());
    assert!(s.apply(11, 1, 8, &page).is_none());
}
#[test]
fn warm_batch_rejects_stale_tail_duplicates_and_budget_before_step() {
    let mut s = loaded();
    for i in 0..2 {
        assert!(s.apply(10, 1, i + 2, &bytes(&hot(i as u32))).is_some())
    }
    for (slot, generation, budget) in [(1, 22, 2), (0, 2, 1), (1, 3, 2_000_000)] {
        assert!(
            s.apply(
                12,
                1,
                4,
                &bytes(&[2, 0, 2, 0, 1, slot, generation, 0, budget])
            )
            .is_none()
        );
    }
    let page = s.apply(11, 1, 4, &bytes(&[0, 2, 0, 2, 0, 0, 2])).unwrap();
    assert_eq!((page[2], page[6]), (1, 0));
    assert_eq!(
        s.apply(12, 1, 5, &bytes(&[2, 0, 2, 0, 1, 1, 3, 0, 2])),
        Some(vec![1, 2, 2, 2])
    );
    assert!(s.apply(7, 1, 6, &[]).is_some());
    assert!(s.apply(12, 1, 7, &bytes(&[1, 0, 2, 0, 1])).is_none());
}

#[test]
fn checkpoint_page_rejects_interleaved_demand_edit() {
    let mut s = loaded();
    assert!(s.apply(10, 1, 2, &bytes(&hot(0))).is_some());
    let mut page = [0, 2, 0, 2, 0, 0, 1];
    assert!(s.apply(11, 1, 3, &bytes(&page)).is_some());
    assert!(
        s.apply(3, 1, 4, &bytes(&[0, 2, 0, 0, 1, 0, 1, ONE, 12]))
            .is_some()
    );
    page[5] = 1;
    assert!(s.apply(11, 1, 5, &bytes(&page)).is_none());
    page[3] = 4;
    assert!(s.apply(11, 1, 5, &bytes(&page)).is_some());
}

#[test]
fn snapshot_plans_are_atomic_and_do_not_commit_lane_changes() {
    let mut s = loaded();
    let mut v = vec![1, 0.1f32.to_bits(), 1, 3, 0, 3, 3];
    v.extend((1..=10).map(|i| (i as f32 * 10.).to_bits()));
    for (t, speed, lane) in [(0.60f32, 0f32, 1), (0.50, 40., 1), (0.41, 40., 0)] {
        v.extend([t.to_bits(), speed.to_bits(), 8f32.to_bits(), lane, lane, 7]);
    }
    let data = bytes(&v);
    for end in 0..data.len() {
        assert!(s.apply(13, 1, 2, &data[..end]).is_none());
    }
    for (i, bad) in [
        (0, 0),
        (1, ONE),
        (4, 2),
        (5, 5),
        (6, 513),
        (8, 0),
        (17, f32::NAN.to_bits()),
        (23, ONE),
        (27, 3),
        (34, 8),
    ] {
        let mut m = v.clone();
        m[i] = bad;
        assert!(s.apply(13, 1, 2, &bytes(&m)).is_none());
    }
    assert!(s.apply(13, 2, 2, &data).is_none());
    let out = s.apply(13, 1, 2, &data).unwrap();
    assert_eq!(out.len(), 18);
    assert_eq!(out[3], 1);
    assert!((f32::from_bits(out[6]) - 0.54).abs() < 1e-6);
    assert_eq!(&out[8..12], &[0, u32::MAX, 0, 2]);
    assert!(s.apply(13, 1, 2, &data).is_none());
    // A close follower now blocks the left lane, leaving the right lane.
    v[29] = 0.45f32.to_bits();
    let out = s.apply(13, 1, 3, &bytes(&v)).unwrap();
    assert_eq!(&out[10..12], &[2, 3]);
    assert!(s.apply(7, 1, 4, &[]).is_some());
    assert!(s.apply(13, 1, 5, &data).is_none());
}

#[test]
fn lane_fast_path_preserves_multi_link_parser_and_rejections() {
    use super::{lanes::Traffic, service::Reader};
    for count in 1..=4 {
        let mut v = vec![1, 3, count, 100f32.to_bits()];
        for _ in 0..count {
            v.extend([0, ONE]);
        }
        v.push(64);
        for i in 0..64 {
            v.extend([(i as f32 / 64.).to_bits(), ((i % 9) as f32 * 0.5).to_bits()]);
        }
        let data = bytes(&v);
        for end in 0..=data.len() {
            let mut r = Reader(&data[..end]);
            let old = Traffic::load(&mut r, 524288).and_then(|t| t.spaces(3));
            assert_eq!(Traffic::scores(&mut Reader(&data[..end]), 3), old);
        }
        assert!(Traffic::scores(&mut Reader(&data), 2).is_none());
        v[0] = 2;
        v.extend([4, 1, ONE, 0, ONE, 0]);
        assert_eq!(
            Traffic::scores(&mut Reader(&bytes(&v)), 4),
            Some([1., 0., 0., 0.])
        );
    }
}

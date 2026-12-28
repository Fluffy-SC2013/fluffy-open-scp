//! A frame is indivisible to the host. Only the final tick reduces bins.
//! Never drop outstanding ticks or merge a catch-up frame into one update.
mod rules;
pub use rules::{
    LocalResourcePlan, MapLayer, MoodInterval, PipeTimers, apply_cell_rule, apply_cell_rule_wide,
    path_mood, path_mood_iter,
};

pub fn schedule(ticks: u32, mut run: impl FnMut(u32, bool) -> bool) -> bool {
    if !(1..=64).contains(&ticks) {
        return false;
    }
    for i in 0..ticks {
        if !run(i, i + 1 == ticks) {
            return false;
        }
    }
    true
}
pub fn accumulate(
    dst: &mut [u32],
    n: usize,
    mut get: impl FnMut(usize) -> (i16, u32),
    global: bool,
) -> bool {
    for i in 0..n {
        let (id, amount) = get(i);
        if global && id < 0 {
            continue;
        }
        let Some(bin) = dst.get_mut(id as usize) else {
            return false;
        };
        *bin = bin.wrapping_add(amount);
    }
    true
}
#[test]
fn tick_order() {
    for n in [0, 1, 2, 17, 64, 65] {
        let mut count = 0;
        assert_eq!(
            schedule(n, |i, last| {
                assert_eq!(i, count);
                assert_eq!(last, i == n - 1);
                count += 1;
                true
            }),
            (1..=64).contains(&n)
        );
        assert_eq!(count, if n > 64 { 0 } else { n });
    }
    assert!(!schedule(4, |i, _| i == 0));
}
#[test]
fn bins() {
    let mut dst = [0, 0];
    assert!(accumulate(
        &mut dst,
        4,
        |i| [(-1, 5), (0, u32::MAX), (0, 2), (1, 4)][i],
        true
    ));
    assert_eq!(dst, [1, 4]);
    assert!(!accumulate(&mut dst, 1, |_| (2, 10), false));
    assert!(!accumulate(&mut dst, 1, |_| (-1, 10), false));
}

/// A frame owns numeric values, never a pointer to live units or transactions.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Contribution {
    pub id: u32,
    pub amount: u32,
}

/// Apply exact differences in private scratch. Addition modulo 2^32
/// permits reordering, growth and deletion without stable object IDs.
pub fn reconcile(dst: &mut [u32], old: &[Contribution], live: &[Contribution]) -> bool {
    let shared = old.len().min(live.len());
    for (a, b) in old[..shared].chunks(64).zip(live[..shared].chunks(64)) {
        if a == b {
            continue;
        }
        for (x, y) in a.iter().zip(b) {
            if x == y {
                continue;
            }
            if x.id as usize >= dst.len() || y.id as usize >= dst.len() {
                return false;
            }
            dst[x.id as usize] = dst[x.id as usize].wrapping_sub(x.amount);
            dst[y.id as usize] = dst[y.id as usize].wrapping_add(y.amount);
        }
    }
    for a in &old[shared..] {
        let Some(v) = dst.get_mut(a.id as usize) else {
            return false;
        };
        *v = v.wrapping_sub(a.amount);
    }
    for b in &live[shared..] {
        let Some(v) = dst.get_mut(b.id as usize) else {
            return false;
        };
        *v = v.wrapping_add(b.amount);
    }
    true
}
#[test]
fn frame_rebase_after_growth_deletion_and_reorder() {
    let make = |i: u32| Contribution {
        id: i % 29,
        amount: i.wrapping_mul(0x873a2b1d),
    };
    let mut old = Vec::new();
    let mut sum = [0u32; 29];
    for n in [1, 4097, 4097, 81920, 8191, 64, 0, 128] {
        let mut next: Vec<_> = (0..n).map(make).collect();
        if n % 2 == 0 {
            next.reverse();
        }
        assert!(reconcile(&mut sum, &old, &next));
        let mut expected = [0u32; 29];
        for x in &next {
            expected[x.id as usize] = expected[x.id as usize].wrapping_add(x.amount);
        }
        assert_eq!(sum, expected);
        old = next;
    }
    assert!(!reconcile(
        &mut sum,
        &[],
        &[Contribution { id: 29, amount: 1 }]
    ));
}

/// Clock input for one real cEcoGame update. Game time, never wall time.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct FrameInput {
    pub tick: u32,
    pub rate: f32,
    pub carry: f32,
    pub elapsed: f32,
    pub samples: f32,
}
#[repr(C)]
pub struct FrameProgram {
    pub pending: f32,
    pub samples: f32,
    pub period: f32,
    pub divisor: f32,
    pub count: u32,
    pub ticks: [u32; 64],
}
/// Retail 5E54D0. A fractional frame spends the rule budget and advances
/// periods by the delta. A whole frame publishes the residual fraction.
pub fn frame(i: FrameInput) -> Option<FrameProgram> {
    let delta = i.rate * i.elapsed;
    let pending = delta + i.carry;
    if !(i.elapsed > 0.
        && i.rate > 0.
        && (0.0..1.0).contains(&i.carry)
        && (0.0..65.0).contains(&pending)
        && (0.0..8388607.).contains(&i.samples))
    {
        return None;
    }
    let count = pending as u32;
    let samples = i.samples + 1.;
    let mut p = FrameProgram {
        pending,
        samples,
        period: if count == 0 {
            delta
        } else {
            pending - count as f32
        },
        divisor: ((samples - 1.) - 1.).floor().max(1.),
        count,
        ticks: [0; 64],
    };
    for j in 0..count {
        p.ticks[j as usize] = i.tick.wrapping_add(j + 1);
    }
    Some(p)
}
#[test]
fn real_elapsed_clock() {
    let mut i = FrameInput {
        tick: u32::MAX - 2,
        rate: 4.,
        carry: 0.25,
        elapsed: 0.0625,
        samples: 4.,
    };
    let first = frame(i).unwrap();
    assert_eq!((first.count, first.period, first.pending), (0, 0.25, 0.5));
    i.carry = first.pending;
    i.elapsed = 1.;
    let next = frame(i).unwrap();
    assert_eq!(&next.ticks[..4], &[u32::MAX - 1, u32::MAX, 0, 1]);
    assert_eq!((next.period, next.divisor), (0.5, 3.));
    for bad in [0., -1., f32::INFINITY, f32::NAN, 17.] {
        i.elapsed = bad;
        assert!(frame(i).is_none());
    }
}

/// Leave one logical processor each for the owner and graphics when
/// available. Small frames stay on the dedicated city lane.
pub fn workers(rows: u32, bins: u32, cores: u32, limit: u32) -> u32 {
    let useful = rows / (bins.saturating_mul(4).max(32768));
    useful.min(cores.saturating_sub(2)).min(limit).clamp(1, 4)
}

pub fn merge_totals(dst: &mut [u32], partial: &[u32]) {
    for (sum, value) in dst.iter_mut().zip(partial) {
        *sum = sum.wrapping_add(*value);
    }
}

#[test]
fn parallel_city_budget() {
    assert_eq!(workers(800000, 128, 16, 4), 4);
    assert_eq!(workers(800000, 128, 4, 4), 2);
    assert_eq!(workers(800000, 128, 1, 4), 1);
    assert_eq!(workers(8192, 128, 16, 4), 1);
    assert_eq!(workers(65536, 32768, 16, 4), 1);
    let mut sum = [u32::MAX, 0];
    merge_totals(&mut sum, &[3, 7]);
    assert_eq!(sum, [2, 7]);
}

//! A frame is indivisible to the host. Only the final tick reduces bins.
//! Never drop outstanding ticks or merge a catch-up frame into one update.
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

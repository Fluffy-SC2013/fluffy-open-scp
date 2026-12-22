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

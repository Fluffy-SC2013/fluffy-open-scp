//! EA location ordering on the owner. Only value rows survive a call.
//! Never ship camera-dependent scratch tables across the process boundary.
use std::sync::Mutex;

type Row = [u32; 4];
type Native = unsafe extern "C" fn(*mut Row, *mut Row, u32);
const PAD: Row = [u32::MAX, u32::MAX, 3, f32::MIN.to_bits()];
const LIMIT: usize = 65536;
const EMPTY: Row = [u32::MAX; 4];

#[derive(Default)]
struct Order {
    before: Vec<Row>,
    after: Vec<Row>,
    slots: Vec<Row>,
}

fn resize(rows: &mut Vec<Row>, n: usize) -> bool {
    if n > LIMIT
        || rows
            .try_reserve_exact(n.next_power_of_two().saturating_sub(rows.len()))
            .is_err()
    {
        return false;
    }
    rows.resize(n, EMPTY);
    true
}

impl Order {
    // A segment may share its most important endpoint with several neighbours.
    // Preserve the native permutation of all ties at the quality cutoff.
    fn rank(&mut self, rows: &mut [Row], sort: impl FnOnce(&mut [Row])) -> bool {
        if self.before == rows && self.after.len() == rows.len() {
            rows.copy_from_slice(&self.after);
            return true;
        }
        self.before.clear();
        if resize(&mut self.after, rows.len()) && resize(&mut self.before, rows.len()) {
            self.before.copy_from_slice(rows);
            sort(rows);
            self.after.copy_from_slice(rows);
        } else {
            sort(rows);
        }
        false
    }

    // Retail 737320: unsigned type then signed index. Units are dense
    // ordinals, segment IDs can have holes. Padding is identical and sorts last.
    // Do not touch the original until every key has been validated.
    fn restore(&mut self, rows: &mut [Row]) -> bool {
        let (mut units, mut segments) = (0usize, 0usize);
        for &[kind, index, quality, weight] in rows.iter() {
            match kind {
                0 => units += 1,
                1 if index < LIMIT as u32 => segments = segments.max(index as usize + 1),
                _ if [kind, index, quality, weight] == PAD => (),
                _ => return false,
            }
        }
        let n = units + segments;
        if n > rows.len() * 4 || !resize(&mut self.slots, n) {
            return false;
        }
        self.slots.fill(EMPTY);
        for &row in rows.iter() {
            let index = row[1] as usize;
            let target = match row[0] {
                0 if index < units => index,
                0 => return false,
                1 => units + index,
                _ => continue,
            };
            if self.slots[target] != EMPTY {
                return false;
            }
            self.slots[target] = row;
        }
        let mut out = rows.iter_mut();
        for row in self.slots.iter().filter(|row| row[0] != u32::MAX) {
            if let Some(dst) = out.next() {
                *dst = *row;
            }
        }
        out.into_slice().fill(PAD);
        true
    }
}

// 0 = untouched, caller must use native. 1 = native rank captured.
// 2 = byte-identical rank replay or exact linear restore.
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_pedestrian_order(
    start: *mut Row,
    count: u32,
    rank: Option<Native>,
    comparator: u32,
) -> u32 {
    static CACHE: Mutex<Order> = Mutex::new(Order {
        before: Vec::new(),
        after: Vec::new(),
        slots: Vec::new(),
    });
    if !(64..=LIMIT as u32).contains(&count) || start.is_null() || !start.is_aligned() {
        return 0;
    }
    let Ok(mut order) = CACHE.try_lock() else {
        return 0;
    };
    // SAFETY: The caller provides the same exclusive array and count used
    // by the two fingerprinted cdecl sort calls. The native sort is synchronous.
    let rows = unsafe { std::slice::from_raw_parts_mut(start, count as usize) };
    if let Some(native) = rank {
        let hit = order.rank(rows, |values| {
            let range = values.as_mut_ptr_range();
            unsafe { native(range.start, range.end, comparator) };
        });
        1 + u32::from(hit)
    } else {
        2 * u32::from(order.restore(rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_requires_identical_input_and_keeps_native_ties() {
        let mut order = Order::default();
        let input = [[1, 42, 3, 7], [0, 0, 3, 7], [1, 3, 3, 7], PAD];
        let mut a = input;
        assert!(!order.rank(&mut a, |a| a.swap(0, 2)));
        let mut b = input;
        assert!(order.rank(&mut b, |_| panic!()));
        assert_eq!(a, b);
        for col in 0..4 {
            let mut b = input;
            b[1][col] ^= 1;
            assert!(!order.rank(&mut b, |_| {}));
        }
    }

    #[test]
    fn exact_restore_includes_sparse_roads_and_padding() {
        let mut order = Order::default();
        for n in [64, 257, 4096, 32768] {
            let mut rows: Vec<_> = (0..n)
                .map(|i| match i % 4 {
                    0 => [0, i / 4, 3, i],
                    1 => PAD,
                    _ => [1, i, i % 2 * 3, i ^ 77],
                })
                .collect();
            rows.sort_unstable_by_key(|v| v[3].wrapping_mul(0x9e3779b9));
            let mut expected = rows.clone();
            expected.sort_unstable_by_key(|v| (v[0], v[1] as i32));
            assert!(order.restore(&mut rows));
            assert_eq!(rows, expected);
        }
    }

    #[test]
    fn unexpected_keys_leave_the_entire_buffer_intact() {
        let mut order = Order::default();
        for bad in [
            [2, 1, 3, 4],
            [0, 3, 3, 4],
            [1, 0, 0, 0],
            [1, u32::MAX, 0, 0],
            [1, 65535, 0, 0],
            [u32::MAX, 0, 0, 0],
        ] {
            let mut rows = [PAD, [1, 0, 3, 1], [0, 0, 3, 1], bad];
            let before = rows;
            assert!(!order.restore(&mut rows));
            assert_eq!(rows, before);
        }
    }
}

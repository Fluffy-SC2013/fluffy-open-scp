//! Numeric helpers for hosts that own rule dispatch. No callbacks, transaction
//! state, object addresses or cross-city caches are retained here.

/// One entry per local resource operation, in script order. Bind once per
/// immutable operation list. A missing definition stays missing (-1).
/// Rebind on any change to the script library or operation list.
pub struct LocalResourcePlan {
    generation: u64,
    indices: Vec<i32>,
}

impl LocalResourcePlan {
    /// Use the host's own ID resolution policy, including its alias rules.
    pub fn bind(
        generation: u64,
        ids: impl IntoIterator<Item = u32>,
        mut resolve: impl FnMut(u32) -> i32,
    ) -> Self {
        let indices = ids.into_iter().map(|id| resolve(id).max(-1)).collect();
        Self {
            generation,
            indices,
        }
    }

    /// Live alternative for hosts without a script generation number.
    /// Only a sorted-table position is retained. Both the first occurrence
    /// of the key and its mapped value are checked on the current table.
    pub fn resolve_sorted(entries: &[[u32; 2]], id: u32, hint: &mut usize) -> i32 {
        let mut i = *hint;
        if entries.get(i).is_none_or(|row| row[0] != id) || (i != 0 && entries[i - 1][0] >= id) {
            i = entries.partition_point(|row| row[0] < id);
            *hint = i;
        }
        match entries.get(i) {
            Some([key, value]) if *key == id => *value as i32,
            _ => -1,
        }
    }

    /// Share indices between condition and application. Both phases must
    /// still find the current bin and read its current amount and capacity.
    pub fn indices(&self, generation: u64) -> Option<&[i32]> {
        (self.generation == generation).then_some(&self.indices)
    }
}

/// One distinct layer in a deterministic, cell-local RuleOnly operation.
/// The narrow API uses wrapping 32-bit totals. EA uses apply_cell_rule_wide.
pub struct MapLayer<'a> {
    pub values: &'a mut [i32],
    pub sum: u32,
    pub modifications: u32,
    pub capacity: i32,
    pub input: i32,
    pub output: i32,
}

#[derive(Clone, Copy)]
struct Change {
    min: i32,
    max: i32,
    delta: i32,
}

impl MapLayer<'_> {
    // anonymous/MapRuleSetup. Negative output is a read-only range test.
    fn change(&self) -> Change {
        if self.output < 0 {
            Change {
                min: self.input,
                max: !self.output,
                delta: 0,
            }
        } else {
            Change {
                min: self.input,
                max: self
                    .input
                    .wrapping_add(self.capacity)
                    .wrapping_sub(self.output),
                delta: self.output.wrapping_sub(self.input.max(0)),
            }
        }
    }
    fn finish(&mut self, delta: i32, count: u32) {
        let total = count.wrapping_mul(delta as u32);
        if total != 0 {
            self.sum = self.sum.wrapping_add(total);
            self.modifications = self.modifications.wrapping_add(1);
        }
    }
}

impl Change {
    #[inline(always)]
    fn accepts(self, value: i32) -> bool {
        (value >= self.min) & (value <= self.max)
    }
}

// Specialized contiguous slices let LLVM vectorize independent columns.
// Evaluate the complete predicate before writing any of the cell's layers.
macro_rules! apply_layers {
    ($n:expr, $($layer:ident : $op:ident),+) => {{
        $(let $op = $layer.change();)+
        // Pass disjoint slices to a separate loop so the optimizer can
        // prove that updating one layer cannot change a later predicate.
        #[inline(never)]
        fn run(n: usize, $($layer: &mut [i32], $op: Change),+) -> u32 {
            $(let $layer = &mut $layer[..n];)+
            let mut count = 0u32;
            for i in 0..n {
                let mask = -(( $($op.accepts($layer[i]))&+ ) as i32);
                count = count.wrapping_sub(mask as u32);
                $($layer[i] = $layer[i].wrapping_add($op.delta & mask);)+
            }
            count
        }
        run($n, $($layer.values, $op),+)
    }}
}

/// Run one RuleOnly pass on independent cells. Supports the one-, two-
/// and four-layer forms. Returns false without writes for other layouts.
/// The caller retains order, history, and all random, diffusion and shift rules.
pub fn apply_cell_rule(layers: &mut [MapLayer<'_>]) -> bool {
    let Some(count) = run_cells(layers) else {
        return false;
    };
    for layer in layers {
        layer.finish(layer.change().delta, count);
    }
    true
}

/// EA RuleOnly accumulates each signed delta into a 64-bit sum. The host
/// applies these changes to the existing sums and increments the version
/// once per nonzero change. Leaves layer metadata alone.
pub fn apply_cell_rule_wide(layers: &mut [MapLayer<'_>]) -> Option<[i64; 4]> {
    let count = run_cells(layers)?;
    let mut totals = [0; 4];
    for (total, layer) in totals.iter_mut().zip(layers) {
        *total = i64::from(layer.change().delta) * i64::from(count);
    }
    Some(totals)
}

fn run_cells(layers: &mut [MapLayer<'_>]) -> Option<u32> {
    let n = layers.first()?.values.len();
    if n > u32::MAX as usize || layers.iter().any(|x| x.values.len() != n) {
        return None;
    }
    Some(match layers {
        [a] => apply_layers!(n, a: x),
        [a, b] => apply_layers!(n, a: x, b: y),
        [a, b, c, d] => apply_layers!(n, a: x, b: y, c: z, d: w),
        _ => return None,
    })
}

#[derive(Clone, Copy)]
pub struct MoodInterval {
    pub id: u32,
    pub start: f32,
    pub end: f32,
}

/// GetAgentMoodOnPath uses open intervals in authored order. A later
/// conditional mood (2) overrides 3, but cannot override 1.
pub fn path_mood(flags: &[MoodInterval], position: f32) -> u32 {
    path_mood_iter(flags.iter().copied(), position)
}

/// The host may borrow a strided flag table without repacking it.
#[inline]
pub fn path_mood_iter(flags: impl DoubleEndedIterator<Item = MoodInterval>, position: f32) -> u32 {
    let mut later = 0;
    for flag in flags.rev() {
        if position > flag.start && position < flag.end {
            match flag.id {
                1349573165 => return 1,
                0x9e705c66 => return if later == 2 { 2 } else { 3 },
                0xea357d4c => later = 2,
                _ => {}
            }
        }
    }
    later
}

/// Per-point pipe timers, owned by one city. Rebuild on point renumbering.
/// Each slice stores pool IDs and elapsed times in the host's order.
pub struct PipeTimers {
    points: Vec<Vec<(u32, f32)>>,
    active: Vec<u64>,
    occupied: usize,
}

impl PipeTimers {
    pub fn new(points: Vec<Vec<(u32, f32)>>) -> Self {
        let mut active = vec![0; points.len().div_ceil(64)];
        let mut occupied = 0;
        for (i, p) in points.iter().enumerate() {
            if !p.is_empty() {
                active[i / 64] |= 1 << (i % 64);
                occupied += 1;
            }
        }
        Self {
            points,
            active,
            occupied,
        }
    }

    /// Mutate values without permitting the list length to change.
    pub fn timers_mut(&mut self, point: usize) -> Option<&mut [(u32, f32)]> {
        self.points.get_mut(point).map(Vec::as_mut_slice)
    }

    pub fn points(&self) -> &[Vec<(u32, f32)>] {
        &self.points
    }

    /// Swap in a point's new membership, returning the old allocation.
    pub fn replace(&mut self, point: usize, timers: Vec<(u32, f32)>) -> Option<Vec<(u32, f32)>> {
        let dest = self.points.get_mut(point)?;
        self.occupied -= usize::from(!dest.is_empty());
        self.occupied += usize::from(!timers.is_empty());
        let word = &mut self.active[point / 64];
        let bit = 1 << (point % 64);
        if timers.is_empty() {
            *word &= !bit;
        } else {
            *word |= bit;
        }
        Some(std::mem::replace(dest, timers))
    }

    /// Borrowed spans need no persistent copy of the host's pool membership.
    #[inline]
    pub fn advance_span<'a>(times: impl Iterator<Item = &'a mut f32>, elapsed: f32) {
        let delta = elapsed * 0.15000001_f32;
        for time in times {
            *time += delta;
        }
    }

    /// UpdateAgentPerPointData. Visit active points in slot order, with one
    /// f32 addition per timer and step, even when the input delta repeats.
    pub fn advance(&mut self, elapsed: f32) {
        // Sequential reads are cheaper than decoding a nearly full bitset.
        if self.occupied >= self.points.len() - self.points.len() / 4 {
            for point in &mut self.points {
                Self::advance_span(point.iter_mut().map(|x| &mut x.1), elapsed);
            }
            return;
        }
        for (word, mut bits) in self.active.iter().copied().enumerate() {
            while bits != 0 {
                let i = word * 64 + bits.trailing_zeros() as usize;
                Self::advance_span(self.points[i].iter_mut().map(|x| &mut x.1), elapsed);
                bits &= bits - 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_resolution_rechecks_duplicates_and_reloads() {
        let mut hint = usize::MAX;
        let mut entries = [[1, 4], [4, 2], [5, 9]];
        assert_eq!(LocalResourcePlan::resolve_sorted(&entries, 5, &mut hint), 9);
        entries[1] = [5, 12];
        assert_eq!(
            LocalResourcePlan::resolve_sorted(&entries, 5, &mut hint),
            12
        );
        entries[1][1] = 33;
        assert_eq!(
            LocalResourcePlan::resolve_sorted(&entries, 5, &mut hint),
            33
        );
        assert_eq!(
            LocalResourcePlan::resolve_sorted(&entries[..1], 5, &mut hint),
            -1
        );
    }

    #[test]
    fn wide_totals_include_signed_carries() {
        let mut x = [1 << 30; 4];
        let mut y = [0; 4];
        let mut layers = [layer(&mut x, 1 << 30, 0), layer(&mut y, 0, 1 << 30)];
        layers[1].capacity = i32::MAX;
        assert_eq!(
            apply_cell_rule_wide(&mut layers),
            Some([-(1i64 << 32), 1i64 << 32, 0, 0])
        );
        assert_eq!(x, [0; 4]);
        assert_eq!(y, [1 << 30; 4]);
    }

    #[test]
    fn binding_preserves_order_and_invalidates_on_reload() {
        let plan = LocalResourcePlan::bind(7, [44, 99, 44, 22], |id| match id {
            44 => 3,
            22 => 0,
            _ => -1,
        });
        assert_eq!(plan.indices(7), Some([3, -1, 3, 0].as_slice()));
        assert!(plan.indices(8).is_none());
    }

    fn layer(cells: &mut [i32], input: i32, output: i32) -> MapLayer<'_> {
        MapLayer {
            values: cells,
            sum: 0,
            modifications: 0,
            capacity: 20,
            input,
            output,
        }
    }

    #[test]
    fn cell_rules_use_original_values_and_inclusive_bounds() {
        let mut a = [0, 1, 2, 18, 19, 20, 5];
        let mut b = [2, 1, 2, 3, 4, 5, 6];
        let mut layers = [layer(&mut a, 1, 3), layer(&mut b, 1, -4)];
        layers[0].sum = u32::MAX;
        assert!(apply_cell_rule(&mut layers));
        assert_eq!(layers[0].values, [0, 3, 4, 20, 19, 20, 5]);
        assert_eq!((layers[0].sum, layers[0].modifications), (5, 1));
        assert_eq!((layers[1].sum, layers[1].modifications), (0, 0));
        assert_eq!(b, [2, 1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn four_layers_and_rejected_layouts() {
        let (mut a, mut b, mut c, mut d) = ([1, 0], [1, 1], [4, 4], [5, 6]);
        let mut x = [
            layer(&mut a, 1, 0),
            layer(&mut b, 1, 0),
            layer(&mut c, 4, 4),
            layer(&mut d, 0, 3),
        ];
        assert!(!apply_cell_rule(&mut x[..3]));
        assert!(apply_cell_rule(&mut x));
        assert_eq!(x[0].sum, u32::MAX);
        assert_eq!(x[1].values, [0, 1]);
        assert_eq!(x[2].modifications, 0);
        assert_eq!(x[3].values, [8, 6]);
        let mut short = [1];
        assert!(!apply_cell_rule(&mut [
            layer(&mut d, 0, 2),
            layer(&mut short, 1, 0)
        ]));
        assert_eq!(d, [8, 6]);
        assert_eq!(short, [1]);
    }

    #[test]
    fn mood_matches_forward_priority_and_strict_endpoints() {
        let ids = [
            0,
            1349573165,
            (-365593268i32) as u32,
            (-1636803482i32) as u32,
        ];
        for code in 0..65536u32 {
            let mut expected = 0;
            let flags: [MoodInterval; 8] = std::array::from_fn(|i| {
                let k = (code >> (2 * i)) & 3;
                if k != 0 && !(k == 2 && expected == 1) {
                    expected = k;
                }
                MoodInterval {
                    id: ids[k as usize],
                    start: 0.,
                    end: 1.,
                }
            });
            assert_eq!(path_mood(&flags, 0.5), expected);
            for t in [0., 1., f32::NAN] {
                assert_eq!(path_mood(&flags, t), 0);
            }
        }
    }

    #[test]
    fn dense_and_sparse_updates_keep_the_same_float_order() {
        let mut expected = vec![vec![(1, 3.5f32)]; 65];
        let mut timers = PipeTimers::new(expected.clone());
        for i in (0..65).chain((0..65).rev()) {
            let next = if expected[i].is_empty() {
                vec![(2, 0.)]
            } else {
                vec![]
            };
            expected[i] = next.clone();
            timers.replace(i, next).unwrap();
            timers.advance(0.016);
            for (_, v) in expected.iter_mut().flatten() {
                *v += 0.016f32 * 0.15000001_f32;
            }
            assert_eq!(timers.points(), expected);
            assert_eq!(
                timers.occupied,
                expected.iter().filter(|p| !p.is_empty()).count()
            );
        }
    }

    #[test]
    fn sparse_points_track_removal_reinsertion_and_word_boundaries() {
        let mut expected = vec![vec![]; 131];
        expected[0] = vec![(9, 1.)];
        let mut timers = PipeTimers::new(expected.clone());
        for i in [63, 64, 130, 64, 0, 64, 128] {
            let next = if expected[i].is_empty() {
                vec![(4, 0.), (8, 2.)]
            } else {
                vec![]
            };
            assert_eq!(
                timers.replace(i, next.clone()),
                Some(std::mem::replace(&mut expected[i], next))
            );
            for dt in [0.016f32, 0.05, 0.012] {
                timers.advance(dt);
                for (_, v) in expected.iter_mut().flatten() {
                    *v += dt * 0.15000001_f32;
                }
                assert_eq!(timers.points(), expected);
            }
        }
        assert!(timers.replace(131, vec![]).is_none());
    }
}

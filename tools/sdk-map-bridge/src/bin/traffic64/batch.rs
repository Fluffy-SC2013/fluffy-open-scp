//! EA39 imports a live heap and a closed neighbourhood of its minima. An
//! uncovered junction is a boundary, never an empty road or a zero cost.
use super::route::{Frontier, Graph, Node};
use openscp_sdk::resource::city::NO_EDGE;
use std::sync::atomic::{
    AtomicU32,
    Ordering::{Acquire, Relaxed, Release},
};

const ROADS: usize = 1024;
const STARS: usize = 512;
const STAR: usize = 8 + 16 * ROADS;
const OUT: usize = STAR + 6 * STARS;
pub(super) const SLOT: usize = OUT + 2 + 8 * ROADS;
pub(super) const WORDS: usize = SLOT * 16;
pub(super) const READY: u32 = 0x39365452;

#[derive(Default)]
pub(super) struct Batch {
    data: Vec<u32>,
    nodes: Vec<Node>,
    graph: Option<Graph>,
}
impl Batch {
    pub(super) fn drain(
        &mut self,
        memory: &[AtomicU32],
        mut audit: Option<&mut super::audit::Audit>,
    ) {
        for (idx, slot) in memory.as_chunks::<SLOT>().0.iter().enumerate() {
            if slot[0].load(Acquire) != 1 {
                continue;
            }
            // An EA46 turn may arrive between the high-priority drain
            // and this scan. The auto-reset event preserves that wake.
            if slot[7].load(Relaxed) & 0xffff0000 == super::owner::MAGIC {
                continue;
            }
            let task = super::audit::Task::begin(audit.as_deref_mut(), 4, idx);
            let n = slot[3].load(Relaxed) as usize;
            let m = slot[4].load(Relaxed) as usize;
            if !(1..=ROADS).contains(&n) || !(1..=STARS).contains(&m) {
                task.end(None, true);
                slot[0].store(3, Release);
                continue;
            }
            self.data.resize(OUT, 0);
            for span in [1..8 + 16 * n, STAR..STAR + 6 * m] {
                for (a, b) in self.data[span.clone()].iter_mut().zip(&slot[span]) {
                    *a = b.load(Relaxed)
                }
            }
            let Some((used, depth)) = self.solve(n, m) else {
                task.end(None, false);
                slot[0].store(3, Release);
                continue;
            };
            slot[OUT].store(used, Relaxed);
            slot[OUT + 1].store(depth, Relaxed);
            for (row, node) in slot[OUT + 2..].as_chunks::<4>().0.iter().zip(&self.nodes) {
                for (p, v) in row.iter().zip([
                    node.key.to_bits(),
                    node.rank.get(),
                    node.g.to_bits(),
                    node.rhs.to_bits(),
                ]) {
                    p.store(v, Relaxed)
                }
            }
            task.end(Some(used), false);
            slot[0].store(2, Release)
        }
    }
    fn solve(&mut self, n: usize, m: usize) -> Option<(u32, u32)> {
        let data = &self.data;
        let depth = data[6] as usize;
        let raw_budget = data[7];
        if raw_budget & !0xffff != 0 {
            return None;
        }
        let ftz = raw_budget & 0x8000;
        let budget = raw_budget & 0x7fff;
        if depth == 0 || depth > 2 * n || !(1..=1000).contains(&budget) {
            return None;
        }
        let _fp = super::live::MxcsrScope::enter(ftz)?;
        let graph = self.graph.get_or_insert_with(|| Graph {
            starts: Vec::new(),
            penalty: Vec::new(),
            exits: Vec::new(),
            reverse: Vec::new(),
        });
        graph.starts.clear();
        graph.starts.resize(2 * n, NO_EDGE);
        graph.penalty.clear();
        graph.exits.clear();
        graph.reverse.clear();
        self.nodes.clear();
        for road in data[8..STAR].as_chunks::<16>().0.iter().take(n) {
            let penalty = f32::from_bits(road[1]);
            if !penalty.is_finite() {
                return None;
            }
            graph.penalty.push(penalty);
            for v in road[2..].as_chunks::<7>().0 {
                let f = |k: usize| f32::from_bits(v[k]);
                if ![0, 2, 3, 4].iter().all(|&k| f(k).is_finite())
                    || v[5] > i32::MAX as u32
                    || !matches!(v[6], 0 | 1 | 3)
                {
                    return None;
                }
                let mut node = Node::new(f(4), v[5] as i32, v[6]);
                node.key = f(0);
                node.rank.set(v[1]);
                node.g = f(2);
                node.rhs = f(3);
                self.nodes.push(node);
            }
        }
        for (j, row) in data[STAR..].as_chunks::<6>().0.iter().take(m).enumerate() {
            let count = (row[1] & 7) as usize;
            if !(1..=4).contains(&count) || row[1] > 12 {
                return None;
            }
            let mut exits = [NO_EDGE; 4];
            for (k, &id) in row[2..2 + count].iter().enumerate() {
                let start = graph.starts.get_mut(id as usize)?;
                if *start != NO_EDGE || exits[..k].iter().any(|e| e / 2 == id / 2) {
                    return None;
                }
                exits[k] = id;
                *start = j as u32;
            }
            graph.reverse.push(count == 1 || row[1] & 8 != 0);
            graph.exits.push(exits);
        }
        // Barrier roads (policy 0: one-way, disabled or deleted heap entries)
        // must remain uncovered so step_covered stops before popping them.
        if self
            .nodes
            .iter()
            .enumerate()
            .any(|(idx, node)| node.policy == 0 && graph.starts[idx] != NO_EDGE)
        {
            return None;
        }
        let mut queue = Frontier::restore_partial(&self.nodes, depth)?;
        let used = queue.step_covered(graph, &mut self.nodes, budget);
        (used > 0).then_some((used, queue.len() as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_batch_stops_before_open_boundary_and_rejects_bad_ranks() {
        let mut b = Batch {
            data: vec![0; OUT],
            ..Default::default()
        };
        b.data[6] = 1;
        b.data[7] = 1000;
        for i in 0..4 {
            let k = 10 + 16 * (i / 2) + 7 * (i % 2);
            let inf = f32::MAX.to_bits();
            b.data[k..k + 7].copy_from_slice(&[inf, NO_EDGE, inf, inf, 1f32.to_bits(), 0, 1]);
        }
        b.data[10] = 0;
        b.data[11] = 0;
        b.data[13] = 0;
        b.data[STAR..STAR + 4].copy_from_slice(&[7, 2, 0, 2]);
        assert_eq!(b.solve(2, 1), Some((1, 1)));
        assert_eq!(b.nodes[3].rhs, 2.);
        b.data[STAR + 3] = 1;
        assert!(b.solve(2, 1).is_none());
        b.data[STAR + 3] = 2;
        b.data[11] = 1;
        assert!(b.solve(2, 1).is_none());
        b.data[11] = 0;
        b.data[14] = f32::NAN.to_bits();
        assert!(b.solve(2, 1).is_none());
    }

    #[test]
    fn ftz_mode_and_barrier_heap_entry_match_x86_contract() {
        let mut b = Batch {
            data: vec![0; OUT],
            ..Default::default()
        };
        // 3 roads: roads 0 & 1 form a covered 2-way junction star; road 2 is a
        // policy=0 barrier (e.g., one-way highway) sitting at rank 1 in the heap.
        let inf = f32::MAX.to_bits();
        let subnormal = f32::from_bits(1); // smallest positive subnormal (~1.4e-45)
        b.data[6] = 2;
        for i in 0..6 {
            let k = 10 + 16 * (i / 2) + 7 * (i % 2);
            let policy = if i / 2 == 2 { 0 } else { 1 };
            b.data[k..k + 7].copy_from_slice(&[
                inf,
                NO_EDGE,
                inf,
                inf,
                subnormal.to_bits(),
                0,
                policy,
            ]);
        }
        // Root (node 0, road 0 side 0) at rank 0 with key=0, rhs=0; barrier (node 4, road 2 side 0) at rank 1 with key=5.
        b.data[10] = 0;
        b.data[11] = 0;
        b.data[13] = 0;
        let k_bar = 10 + 16 * 2;
        b.data[k_bar] = 5f32.to_bits();
        b.data[k_bar + 1] = 1;
        b.data[k_bar + 3] = 5f32.to_bits();
        b.data[STAR..STAR + 4].copy_from_slice(&[7, 2, 0, 2]);

        // Under FTZ=0 (0x1f80), subnormal + subnormal stays non-zero subnormal.
        b.data[7] = 1000;
        assert_eq!(b.solve(3, 1), Some((1, 2)));
        assert_eq!(b.nodes[3].rhs.to_bits(), 2);

        // Under FTZ=1 (0x9f80, live EA), subnormal sum flushes to +0.0!
        b.data[7] = 1000 | 0x8000;
        assert_eq!(b.solve(3, 1), Some((1, 2)));
        assert_eq!(b.nodes[3].rhs.to_bits(), 0);
        // Barrier node remains untouched in heap at rank 1 (stopped before popping).
        assert_eq!(b.nodes[4].rank.get(), 1);

        // Invalid extra flag bits above bit 15 are rejected.
        b.data[7] = 1000 | 0x10000;
        assert!(b.solve(3, 1).is_none());

        // Covering a policy=0 barrier road in a star must be rejected.
        b.data[7] = 1000;
        b.data[STAR..STAR + 4].copy_from_slice(&[7, 2, 0, 4]);
        assert!(b.solve(3, 1).is_none());
    }
}

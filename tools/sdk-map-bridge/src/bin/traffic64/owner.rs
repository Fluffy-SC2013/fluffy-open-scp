//! EA46. An exclusive turn, from its first pop to exhaustion or quota.
//! No pointers, worker callbacks or per-pop IPC. The mapped working copy
//! can be discarded in full, including after the owner times out.
use super::{
    audit::{Audit, Task},
    batch,
    live::MxcsrScope,
};
use openscp_sdk::resource::city::{self, Arc, NO_EDGE};
use std::sync::atomic::{
    AtomicU32 as Word,
    Ordering::{Acquire, Relaxed, Release},
};

const LIMIT: usize = 65536;
const MAX_QUOTA: u32 = 4000;
pub(super) const WORDS: usize = 4 + 24 * LIMIT + 24;
pub(super) const MAGIC: u32 = 0x46000000;
const SLOT: usize = 14;
const ENABLE: u32 = 1;
const SHARE: u32 = 2;
const DELETED: u32 = 4;
const ONE_WAY: u32 = 8;
const DIRECTION: u32 = 16;

#[derive(Default)]
pub(super) struct Resident {
    topology: Topology,
    // Bounded direct map. A colliding pool must fully reconcile its order.
    queues: [Queue; 32],
    dirty_stamp: Vec<u32>,
    dirty_list: Vec<u32>,
    dirty_gen: u32,
}
#[derive(Default)]
struct Topology {
    serial: u32,
    ends: Vec<u32>,
    rings: Vec<[u32; 4]>,
}
#[derive(Default)]
struct Queue {
    order: Vec<(u32, f32)>,
}
#[inline(always)]
fn read(v: &Word) -> u32 {
    v.load(Relaxed)
}
impl Resident {
    pub(super) fn dispatch(
        &mut self,
        arena: &[Word],
        slots: &[Word],
        audit: Option<&mut Audit>,
    ) -> bool {
        let slot = &slots[SLOT * batch::SLOT..][..batch::SLOT];
        if slot[0].load(Acquire) != 1 || read(&slot[7]) & 0xffff0000 != MAGIC {
            return false;
        }
        let task = Task::begin(audit, 4, SLOT);
        let result = self.run(arena, slot);
        task.end(result, false);
        slot[0].store(if result.is_some() { 2 } else { 3 }, Release);
        true
    }
    fn run(&mut self, mem: &[Word], slot: &[Word]) -> Option<u32> {
        let _fp = MxcsrScope::enter(read(&slot[7]) & 0xffff)?;
        let key = read(&slot[2]) as usize;
        let n = read(&slot[3]) as usize;
        let m = read(&slot[4]) as usize;
        let depth = read(&slot[6]) as usize;
        if !(1..=LIMIT).contains(&n) || !(1..=2 * LIMIT).contains(&m) || depth == 0 || depth > 2 * n
        {
            return None;
        }
        let mem = mem.get(..4 + 20 * n + 2 * m)?;
        let serial = read(&mem[0]);
        let quota = read(&mem[1]);
        if serial == 0 || !(1..=MAX_QUOTA).contains(&quota) {
            return None;
        }
        let (roads, tail) = mem[4..].split_at(4 * n);
        let (heads, tail) = tail.split_at(m);
        let (reverse, tail) = tail.split_at(m);
        let (policy, tail) = tail.split_at(n);
        let (penalty, tail) = tail.split_at(n);
        let (travel, tail) = tail.split_at(2 * n);
        let (demand, tail) = tail.split_at(2 * n);
        let (nodes, heap) = tail.split_at(8 * n);
        let map = &mut self.topology;
        if serial != map.serial || map.ends.len() != 2 * n || map.rings.len() != m {
            map.serial = 0;
            map.ends.clear();
            map.rings.clear();
            let mut links = Vec::with_capacity(n);
            for road in roads.as_chunks::<4>().0 {
                map.ends.extend([read(&road[0]), read(&road[1])]);
                links.push([read(&road[2]), read(&road[3])]);
            }
            for head in heads {
                map.rings.push(city::exits(read(head), &links));
            }
            map.serial = serial;
        }
        if self.dirty_stamp.len() < 2 * n {
            self.dirty_stamp.resize(2 * n, 0);
        }
        self.dirty_gen = self.dirty_gen.wrapping_add(1);
        if self.dirty_gen == 0 {
            self.dirty_stamp.fill(0);
            self.dirty_gen = 1;
        }
        self.dirty_list.clear();
        let q = &mut self.queues[key % 32].order;
        // Capacity updates can add, erase and re-key nodes between turns.
        // Preserve equal-key order exactly. Never rebuild by inserting roots.
        q.resize(depth, (NO_EDGE, f32::MAX));
        let mut turn = Turn {
            n,
            map,
            reverse,
            policy,
            penalty,
            travel,
            demand,
            nodes,
            q,
            dirty_stamp: &mut self.dirty_stamp,
            dirty_list: &mut self.dirty_list,
            dirty_gen: self.dirty_gen,
        };
        for (k, id) in heap[..depth].iter().map(read).enumerate() {
            let id = id as usize;
            if id >= 2 * n || turn.rank(id) != k {
                return None;
            }
            let key = turn.f(id, 0);
            if !key.is_finite() {
                return None;
            }
            if k > 0 && turn.q[(k - 1) / 2].1 > key {
                return None;
            }
            turn.q[k] = (id as u32, key);
        }
        let mut used = 0;
        while used < quota && !turn.q.is_empty() {
            turn.pop()?;
            used += 1;
        }
        for (p, &(id, _)) in heap.iter().zip(turn.q.iter()) {
            p.store(id, Relaxed);
        }
        // Publish sparse dirty node indices into the unused payload tail of slot 14
        // so the x86 host skips copying untouched 16-byte nodes on small turns.
        if slot.len() >= 9 {
            let cap = slot.len() - 9;
            if turn.dirty_list.len() <= cap && turn.dirty_list.len() * 2 < 2 * n {
                slot[8].store(turn.dirty_list.len() as u32, Relaxed);
                for (dst, &idx) in slot[9..].iter().zip(turn.dirty_list.iter()) {
                    dst.store(idx, Relaxed);
                }
            } else {
                slot[8].store(u32::MAX, Relaxed);
            }
        }
        mem[2].store(used, Relaxed);
        mem[3].store(turn.q.len() as u32, Relaxed);
        Some(used)
    }
}
// IDs are 2*road+direction. Numeric columns retain native direction-major
// order for two bulk transfers per column, independently of the queue.
struct Turn<'a> {
    n: usize,
    map: &'a Topology,
    reverse: &'a [Word],
    policy: &'a [Word],
    penalty: &'a [Word],
    travel: &'a [Word],
    demand: &'a [Word],
    nodes: &'a [Word],
    q: &'a mut Vec<(u32, f32)>,
    dirty_stamp: &'a mut [u32],
    dirty_list: &'a mut Vec<u32>,
    dirty_gen: u32,
}
impl Turn<'_> {
    #[inline(always)]
    fn idx(&self, id: usize) -> usize {
        (id >> 1) + (id & 1) * self.n
    }
    #[inline(always)]
    fn touch(&mut self, idx: usize) {
        if self.dirty_stamp[idx] != self.dirty_gen {
            self.dirty_stamp[idx] = self.dirty_gen;
            self.dirty_list.push(idx as u32);
        }
    }
    #[inline(always)]
    fn rank(&self, id: usize) -> usize {
        read(&self.nodes[4 * self.idx(id) + 1]) as usize
    }
    #[inline(always)]
    fn set_rank(&mut self, id: usize, k: u32) {
        let idx = self.idx(id);
        self.touch(idx);
        self.nodes[4 * idx + 1].store(k, Relaxed);
    }
    #[inline(always)]
    fn f(&self, id: usize, col: usize) -> f32 {
        f32::from_bits(read(&self.nodes[4 * self.idx(id) + col]))
    }
    #[inline(always)]
    fn set(&mut self, id: usize, col: usize, x: f32) {
        let idx = self.idx(id);
        self.touch(idx);
        self.nodes[4 * idx + col].store(x.to_bits(), Relaxed);
    }
    #[inline(always)]
    fn place(&mut self, id: usize, mut pos: usize, key: f32) {
        let len = self.q.len();
        if pos > 0 && self.q[(pos - 1) / 2].1 > key {
            while pos > 0 {
                let parent = (pos - 1) / 2;
                let edge = self.q[parent];
                if !(edge.1 > key) {
                    break;
                }
                self.q[pos] = edge;
                self.set_rank(edge.0 as usize, pos as u32);
                pos = parent;
            }
        } else {
            while pos * 2 + 1 < len {
                let mut child = pos * 2 + 1;
                if child + 1 < len && self.q[child].1 > self.q[child + 1].1 {
                    child += 1;
                }
                let edge = self.q[child];
                if !(key > edge.1) {
                    break;
                }
                self.q[pos] = edge;
                self.set_rank(edge.0 as usize, pos as u32);
                pos = child;
            }
        }
        self.q[pos] = (id as u32, key);
        self.set_rank(id, pos as u32);
    }
    fn remove(&mut self, id: usize) -> Option<()> {
        let k = self.rank(id);
        if k == NO_EDGE as usize {
            return Some(());
        }
        if self.q.get(k)?.0 != id as u32 {
            return None;
        }
        let last = self.q.pop()?;
        self.set_rank(id, NO_EDGE);
        if k < self.q.len() {
            self.place(last.0 as usize, k, last.1);
        }
        Some(())
    }
    fn put(&mut self, id: usize, key: f32) -> Option<()> {
        if !key.is_finite() {
            return None;
        }
        let mut k = self.rank(id);
        if k == NO_EDGE as usize {
            k = self.q.len();
            if k >= 2 * self.n {
                return None;
            }
            self.q.push((id as u32, key));
        } else {
            let entry = *self.q.get(k)?;
            if entry.0 != id as u32 {
                return None;
            }
            if entry.1 == key {
                return Some(());
            }
        }
        self.set(id, 0, key);
        self.place(id, k, key);
        Some(())
    }
    fn relax(&mut self, id: usize, j: usize) -> Option<()> {
        let policy = read(&self.policy[id >> 1]);
        let one = policy & ONE_WAY != 0;
        if one && (id & 1) != usize::from(policy & DIRECTION != 0) {
            // The blocked direction becomes unreachable before refreshing
            // its opposite. Its rank is retired only after that refresh.
            self.set(id, 2, f32::MAX);
            self.set(id, 3, f32::MAX);
            self.relax(id ^ 1, self.map.ends[id] as usize)?;
            return self.remove(id);
        }
        let exits = self.map.rings.get(j)?;
        let reverse = exits[1] == NO_EDGE || read(&self.reverse[j]) != 0;
        let mut arcs = [Arc {
            travel: 0.,
            penalty: 0.,
            downstream: 0.,
        }; 4];
        let mut size = 0;
        for &e in exits {
            if e == NO_EDGE {
                break;
            }
            let edge = e as usize;
            let road = edge >> 1;
            if (road == (id >> 1) && !reverse) || read(&self.policy[road]) & ENABLE == 0 {
                continue;
            }
            let arc = Arc {
                travel: f32::from_bits(read(&self.travel[self.idx(edge)])),
                penalty: f32::from_bits(read(&self.penalty[road])),
                downstream: self.f(edge, 2),
            };
            if !arc.travel.is_finite() || !arc.penalty.is_finite() || !arc.downstream.is_finite() {
                return None;
            }
            arcs[size] = arc;
            size += 1;
        }
        let idx = self.idx(id);
        let mut demand = read(&self.demand[idx]) as i32;
        if demand == 0 && (one || policy & SHARE != 0) {
            demand = read(&self.demand[self.idx(id ^ 1)]) as i32;
        }
        let base = f32::from_bits(read(&self.travel[idx]));
        let g = self.f(id, 2);
        if !base.is_finite() || !g.is_finite() {
            return None;
        }
        let next = city::relax(&arcs[..size], base, g, demand);
        self.set(id, 3, next.rhs);
        if next.dirty == 0 {
            self.remove(id)
        } else {
            self.put(id, next.key)
        }
    }
    // Evaluate each outgoing cost once per junction, in native adjacency
    // order. A one-way refresh mutates g, so it must remain sequential.
    fn junction(&mut self, j: usize) -> Option<()> {
        let ring = *self.map.rings.get(j)?;
        let mut ids = [0; 4];
        let mut rows = [city::Approach {
            arc: Arc {
                travel: 0.,
                penalty: 0.,
                downstream: 0.,
            },
            base: 0.,
            current: 0.,
            demand: 0,
        }; 4];
        let mut count = 0;
        for e in ring {
            if e == NO_EDGE {
                break;
            }
            let edge = e as usize;
            let road = edge >> 1;
            let policy = read(&self.policy[road]);
            if policy & ENABLE == 0 {
                continue;
            }
            let id = edge ^ 1;
            if policy & ONE_WAY != 0 || ids[..count].iter().any(|other| (other >> 1) == road) {
                for k in ring {
                    if k == NO_EDGE {
                        break;
                    }
                    if read(&self.policy[(k as usize) >> 1]) & ENABLE != 0 {
                        self.relax((k as usize) ^ 1, j)?;
                    }
                }
                return Some(());
            }
            let out = self.idx(edge);
            let input = self.idx(id);
            let mut demand = read(&self.demand[input]) as i32;
            if demand == 0 && policy & SHARE != 0 {
                demand = read(&self.demand[out]) as i32;
            }
            let row = city::Approach {
                arc: Arc {
                    travel: f32::from_bits(read(&self.travel[out])),
                    penalty: f32::from_bits(read(&self.penalty[road])),
                    downstream: self.f(edge, 2),
                },
                base: f32::from_bits(read(&self.travel[input])),
                current: self.f(id, 2),
                demand,
            };
            if !(row.arc.travel.is_finite()
                && row.arc.penalty.is_finite()
                && row.arc.downstream.is_finite()
                && row.base.is_finite()
                && row.current.is_finite())
            {
                return None;
            }
            ids[count] = id;
            rows[count] = row;
            count += 1;
        }
        if count == 0 {
            return Some(());
        }
        let mut results = [const {
            city::Relaxed {
                rhs: 0.,
                key: 0.,
                dirty: 0,
            }
        }; 4];
        if !city::junction(
            &rows[..count],
            ring[1] == NO_EDGE || read(&self.reverse[j]) != 0,
            &mut results[..count],
        ) {
            return None;
        }
        for (&id, next) in ids.iter().zip(results).take(count) {
            self.set(id, 3, next.rhs);
            if next.dirty == 0 {
                self.remove(id)?;
            } else {
                self.put(id, next.key)?;
            }
        }
        Some(())
    }
    fn pop(&mut self) -> Option<()> {
        let (root, old_key) = self.q[0];
        let id = root as usize;
        self.remove(id)?;
        if read(&self.policy[id >> 1]) & DELETED != 0 {
            return Some(());
        }
        let g = self.f(id, 2);
        let rhs = self.f(id, 3);
        if !g.is_finite() || !rhs.is_finite() {
            return None;
        }
        let lower = g > rhs;
        let key = if lower { rhs } else { g };
        if key > old_key {
            return self.put(id, key);
        }
        self.set(id, 2, if lower { rhs } else { f32::MAX });
        let j = self.map.ends[id] as usize;
        self.junction(j)?;
        if !lower {
            self.relax(id, self.map.ends[id ^ 1] as usize)?;
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn case() -> ([Word; 28], [Word; 8]) {
        let inf = f32::MAX.to_bits();
        let one = 1f32.to_bits();
        let neg = (-1f32).to_bits();
        (
            [
                1, 1000, 0, 0, 0, 1, 0, 1, 0, 1, 0, 0, ENABLE, 0, one, one, 1, 0, neg, 0, inf, neg,
                0, NO_EDGE, inf, inf, 0, 0,
            ]
            .map(Word::new),
            [1, 1, 0, 1, 2, 0, 1, MAGIC].map(Word::new),
        )
    }
    #[test]
    fn full_turn_reverse_and_resume() {
        let (a, h) = case();
        let mut worker = Resident::default();
        h[2].store(32, Relaxed);
        a[1].store(1, Relaxed);
        assert_eq!(worker.run(&a, &h), Some(1));
        assert_eq!((read(&a[3]), read(&a[26])), (1, 1));
        h[2].store(0, Relaxed);
        assert_eq!(worker.run(&a, &h), Some(1));
        assert_eq!(read(&a[3]), 0);
        assert_eq!(f32::from_bits(read(&a[24])), 1.);
    }
    #[test]
    fn sparse_dirty_list_and_budget_2000() {
        let (a, h8) = case();
        let mut h = [0u32; 16].map(Word::new);
        for i in 0..8 {
            h[i].store(read(&h8[i]), Relaxed);
        }
        a[1].store(2000, Relaxed);
        let mut worker = Resident::default();
        assert_eq!(worker.run(&a, &h), Some(2));
        assert_eq!(read(&a[3]), 0);
        assert_eq!(read(&h[8]), u32::MAX); // 2/2 nodes dirty -> bulk memcpy fallback
        // With only 1 pop on a 1-road graph where 1 of 2 nodes is dirty or larger graph:
        // verify sparse list triggers when dirty < n.
        let n = 4usize;
        let m = 5usize;
        let mut big = vec![0u32; 4 + 20 * n + 2 * m].into_iter().map(Word::new).collect::<Vec<_>>();
        big[0].store(1, Relaxed);
        big[1].store(2000, Relaxed);
        // road 0 connects 0..1, isolated from roads 1..3
        for i in 0..n {
            big[4 + 4 * i].store(i as u32, Relaxed);
            big[4 + 4 * i + 1].store((i + 1) as u32, Relaxed);
            big[4 + 4 * i + 2].store((2 * i) as u32, Relaxed);
            big[4 + 4 * i + 3].store((2 * i + 1) as u32, Relaxed);
        }
        for j in 0..m {
            big[4 + 4 * n + j].store((2 * j.min(n - 1)) as u32, Relaxed);
        }
        let pol = 4 + 4 * n + 2 * m;
        for i in 0..n {
            big[pol + i].store(ENABLE | DELETED, Relaxed);
        }
        let nodes = 4 + 10 * n + 2 * m;
        let inf = f32::MAX.to_bits();
        for idx in 0..2 * n {
            big[nodes + 4 * idx].store(0, Relaxed);
            big[nodes + 4 * idx + 1].store(NO_EDGE, Relaxed);
            big[nodes + 4 * idx + 2].store(inf, Relaxed);
            big[nodes + 4 * idx + 3].store(inf, Relaxed);
        }
        big[nodes + 1].store(0, Relaxed);
        let heap = nodes + 8 * n;
        big[heap].store(0, Relaxed);
        let mut slot = [0u32; 16].map(Word::new);
        slot[0].store(1, Relaxed);
        slot[3].store(n as u32, Relaxed);
        slot[4].store(m as u32, Relaxed);
        slot[6].store(1, Relaxed);
        slot[7].store(MAGIC, Relaxed);
        assert_eq!(worker.run(&big, &slot), Some(1));
        assert_eq!(read(&slot[8]), 1);
        assert_eq!(read(&slot[9]), 0);
    }
    #[test]
    fn invalid_input_no_commit() {
        let mut worker = Resident::default();
        for (i, x) in [
            (19, 1),
            (26, 2),
            (18, f32::NAN.to_bits()),
            (1, 0),
            (1, MAX_QUOTA + 1),
        ] {
            let (a, h) = case();
            a[i].store(x, Relaxed);
            assert_eq!(worker.run(&a, &h), None);
            assert_eq!(read(&a[2]), 0);
        }
        let (a, h) = case();
        assert_eq!(worker.run(&a[..27], &h), None);
        h[7].store(MAGIC | 0x40, Relaxed);
        assert_eq!(worker.run(&a, &h), None);
    }
    #[test]
    fn deleted_root_counts_and_ends_turn() {
        let (a, h) = case();
        a[12].store(ENABLE | DELETED, Relaxed);
        assert_eq!(Resident::default().run(&a, &h), Some(1));
        assert_eq!(read(&a[3]), 0);
        assert_eq!(read(&a[20]), f32::MAX.to_bits());
    }
}

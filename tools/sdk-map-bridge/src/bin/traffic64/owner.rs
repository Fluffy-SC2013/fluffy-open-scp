//! EA46. An exclusive turn, from its first pop to exhaustion or quota.
//! No pointers, worker callbacks or per-pop IPC. The mapped working copy
//! can be discarded in full, including after the owner times out.
use super::{
    audit::{Audit, Task},
    batch,
    live::MxcsrScope,
};
use openscp_sdk::resource::city::{self, Arc, NO_EDGE};
use std::{
    cell::Cell,
    sync::atomic::{
        AtomicU32 as Word,
        Ordering::{Acquire, Relaxed, Release},
    },
};

const LIMIT: usize = 65536;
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
}
#[derive(Default)]
struct Topology {
    serial: u32,
    ends: Vec<u32>,
    rings: Vec<[u32; 4]>,
}
#[derive(Default)]
struct Queue {
    order: Vec<Cell<(u32, f32)>>,
}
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
        if serial == 0 || !(1..=1000).contains(&quota) {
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
        let q = &mut self.queues[key % 32].order;
        // Capacity updates can add, erase and re-key nodes between turns.
        // Preserve equal-key order exactly. Never rebuild by inserting roots.
        q.resize_with(depth, || Cell::new((NO_EDGE, f32::MAX)));
        let mut turn = Turn {
            map,
            reverse,
            policy,
            penalty,
            travel,
            demand,
            nodes,
            q,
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
            if k > 0 && turn.key_at((k - 1) / 2) > key {
                return None;
            }
            turn.q[k].set((id as u32, key));
        }
        let mut used = 0;
        while used < quota && !turn.q.is_empty() {
            turn.pop()?;
            used += 1;
        }
        for (p, id) in heap.iter().zip(turn.q.iter()) {
            p.store(id.get().0, Relaxed);
        }
        mem[2].store(used, Relaxed);
        mem[3].store(turn.q.len() as u32, Relaxed);
        Some(used)
    }
}
// IDs are 2*road+direction. Numeric columns retain native direction-major
// order for two bulk transfers per column, independently of the queue.
struct Turn<'a> {
    map: &'a Topology,
    reverse: &'a [Word],
    policy: &'a [Word],
    penalty: &'a [Word],
    travel: &'a [Word],
    demand: &'a [Word],
    nodes: &'a [Word],
    q: &'a mut Vec<Cell<(u32, f32)>>,
}
impl Turn<'_> {
    fn idx(&self, id: usize) -> usize {
        (id >> 1) + (id & 1) * self.policy.len()
    }
    fn rank(&self, id: usize) -> usize {
        read(&self.nodes[4 * self.idx(id) + 1]) as usize
    }
    fn set_rank(&self, id: usize, k: u32) {
        self.nodes[4 * self.idx(id) + 1].store(k, Relaxed)
    }
    fn f(&self, id: usize, col: usize) -> f32 {
        f32::from_bits(read(&self.nodes[4 * self.idx(id) + col]))
    }
    fn set(&self, id: usize, col: usize, x: f32) {
        self.nodes[4 * self.idx(id) + col].store(x.to_bits(), Relaxed)
    }
    fn key_at(&self, k: usize) -> f32 {
        self.q[k].get().1
    }
    fn place(&self, id: usize, k: usize, key: f32) {
        let at = city::sift(
            k,
            self.q.len(),
            key,
            |p| self.key_at(p),
            |a, b| {
                let edge = self.q[a].get();
                self.q[b].set(edge);
                self.set_rank(edge.0 as usize, b as u32);
            },
        );
        self.q[at].set((id as u32, key));
        self.set_rank(id, at as u32);
    }
    fn remove(&mut self, id: usize) -> Option<()> {
        let k = self.rank(id);
        if k == NO_EDGE as usize {
            return Some(());
        }
        if self.q.get(k)?.get().0 != id as u32 {
            return None;
        }
        let last = self.q.pop()?.get();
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
            if k >= 2 * self.policy.len() {
                return None;
            }
            self.q.push(Cell::new((id as u32, key)));
        } else {
            if self.q.get(k)?.get().0 != id as u32 {
                return None;
            }
            if self.key_at(k) == key {
                return Some(());
            }
        }
        self.set(id, 0, key);
        self.place(id, k, key);
        Some(())
    }
    fn relax(&mut self, id: usize, j: usize) -> Option<()> {
        let policy = read(&self.policy[id / 2]);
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
            if (edge / 2 == id / 2 && !reverse) || read(&self.policy[edge / 2]) & ENABLE == 0 {
                continue;
            }
            let arc = Arc {
                travel: f32::from_bits(read(&self.travel[self.idx(edge)])),
                penalty: f32::from_bits(read(&self.penalty[edge / 2])),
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
            let policy = read(&self.policy[edge / 2]);
            if policy & ENABLE == 0 {
                continue;
            }
            let id = edge ^ 1;
            if policy & ONE_WAY != 0 || ids[..count].iter().any(|other| other / 2 == id / 2) {
                for k in ring {
                    if k == NO_EDGE {
                        break;
                    }
                    if read(&self.policy[k as usize / 2]) & ENABLE != 0 {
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
                    penalty: f32::from_bits(read(&self.penalty[edge / 2])),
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
        let (root, old_key) = self.q[0].get();
        let id = root as usize;
        self.remove(id)?;
        if read(&self.policy[id / 2]) & DELETED != 0 {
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
    fn invalid_input_no_commit() {
        let mut worker = Resident::default();
        for (i, x) in [
            (19, 1),
            (26, 2),
            (18, f32::NAN.to_bits()),
            (1, 0),
            (1, 1001),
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

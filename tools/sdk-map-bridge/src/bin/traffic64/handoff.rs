//! Hot migration on the offline RT64 transport. Use stable directional IDs
//! and the original rank, never a serialized pointer or a reseeded queue.
use super::{Frontier, Node, Pool, Reader, World};
use std::collections::HashSet;

impl World {
    pub(super) fn transfer(&mut self, op: u32, seq: u64, mut r: Reader) -> Option<Vec<u32>> {
        let count = self.graph.starts.len();
        match op {
            10 => {
                let slot = r.n()?;
                let depth = r.n()?;
                if depth > count || self.pools.contains_key(&slot) || r.remaining() != count * 28 {
                    return None;
                }
                let mut data = Vec::with_capacity(count);
                for _ in 0..count {
                    let key = r.float()?;
                    let rank = r.word()?;
                    let g = r.float()?;
                    let rhs = r.float()?;
                    let mut v = Node::new(r.cost()?, r.demand()?, r.word()?);
                    if v.policy > 3 {
                        return None;
                    }
                    v.key = key;
                    v.rank.set(rank);
                    v.g = g;
                    v.rhs = rhs;
                    data.push(v);
                }
                let queue = Frontier::restore(&data, depth)?;
                let at = self.storage.insert(slot, &data)?;
                self.pools.insert(
                    slot,
                    Pool {
                        generation: seq,
                        revision: seq,
                        queue,
                        sinks: Default::default(),
                    },
                );
                Some(vec![at as u32, (at >> 32) as u32, depth as u32])
            }
            11 => {
                let slot = r.n()?;
                let p = self.pools.get(&slot)?;
                if p.generation != r.wide()? || p.revision != r.wide()? {
                    return None;
                }
                let first = r.n()?;
                let n = r.n()?;
                r.end()?;
                // Page reads are serialized by the owner, with no intervening
                // edits. A checkpoint may not straddle two state revisions.
                if n == 0 || n > 4096 {
                    return None;
                }
                let rows = self
                    .storage
                    .nodes(slot)?
                    .get(first..first.checked_add(n)?)?;
                let mut out = Vec::with_capacity(1 + n * 4);
                out.push(p.queue.len() as u32);
                for v in rows {
                    out.extend([
                        v.key.to_bits(),
                        v.rank.get(),
                        v.g.to_bits(),
                        v.rhs.to_bits(),
                    ]);
                }
                Some(out)
            }
            12 => {
                // Only independent, already prepared pools. Validate the entire
                // command before advancing any queue; never reorder callbacks.
                let n = r.n()?;
                if !(1..=1024).contains(&n) || r.remaining() != 16 * n {
                    return None;
                }
                let mut seen = HashSet::with_capacity(n);
                let mut total = 0;
                let mut plan = Vec::with_capacity(n);
                for _ in 0..n {
                    let slot = r.n()?;
                    if self.pools.get(&slot)?.generation != r.wide()? || !seen.insert(slot) {
                        return None;
                    }
                    let budget = r.word()?;
                    if budget > 2_000_000 - total {
                        return None;
                    }
                    total += budget;
                    plan.push((slot, budget));
                }
                let mut out = Vec::with_capacity(2 * n);
                for (slot, budget) in plan {
                    let pool = self.pools.get_mut(&slot)?;
                    if budget > 0 {
                        pool.revision = seq;
                    }
                    let q = &mut pool.queue;
                    let used = q.step(&self.graph, self.storage.nodes(slot)?, budget);
                    out.extend([used, q.len() as u32]);
                }
                Some(out)
            }
            _ => None,
        }
    }
}

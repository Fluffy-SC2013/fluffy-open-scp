use super::{
    lanes::Traffic,
    route::{Frontier, Graph, Node},
    storage::Storage,
};
use std::collections::HashMap;

pub struct Reader<'a>(pub &'a [u8]);
impl Reader<'_> {
    pub fn word(&mut self) -> Option<u32> {
        let (b, rest) = self.0.split_first_chunk::<4>()?;
        self.0 = rest;
        Some(u32::from_le_bytes(*b))
    }
    pub fn n(&mut self) -> Option<usize> {
        Some(self.word()? as usize)
    }
    pub fn wide(&mut self) -> Option<u64> {
        Some(u64::from(self.word()?) | u64::from(self.word()?) << 32)
    }
    pub fn float(&mut self) -> Option<f32> {
        let x = f32::from_bits(self.word()?);
        x.is_finite().then_some(x)
    }
    pub fn remaining(&self) -> usize {
        self.0.len()
    }
    fn cost(&mut self) -> Option<f32> {
        let x = self.float()?;
        (0.0..=1e15).contains(&x).then_some(x)
    }
    fn demand(&mut self) -> Option<i32> {
        self.word()?.try_into().ok()
    }
    fn end(&self) -> Option<()> {
        self.0.is_empty().then_some(())
    }
}

#[derive(Default)]
pub struct Service {
    epoch: u64,
    seq: u64,
    world: Option<World>,
}
struct Pool {
    generation: u64,
    revision: u64,
    queue: Frontier,
    // A compact index of edges with validated nonempty sink lists. Keys are
    // consumed at import, never dereferenced or returned to the owner.
    sinks: [Vec<u32>; 2],
}
struct World {
    graph: Graph,
    storage: Storage,
    pools: HashMap<usize, Pool>,
    traffic: Traffic,
    lane_epoch: u64,
    vehicles: super::vehicle::Planner,
}
impl World {
    fn load(mut r: Reader) -> Option<Self> {
        let roads = r.n()?;
        let junctions = r.n()?;
        let slots = r.n()?;
        let bytes = r.wide()? as usize;
        if roads == 0
            || roads > 262144
            || junctions > 2 * roads
            || r.remaining() != roads * 20 + junctions * 8
        {
            return None;
        }
        let mut starts = Vec::with_capacity(2 * roads);
        let mut links = Vec::with_capacity(roads);
        let mut penalty = Vec::with_capacity(roads);
        for _ in 0..roads {
            starts.extend([r.word()?, r.word()?]);
            links.push([r.word()?, r.word()?]);
            penalty.push(r.cost()?);
        }
        let mut heads = Vec::with_capacity(junctions);
        for _ in 0..junctions {
            let edge = r.word()?;
            let reverse = match r.word()? {
                0 => false,
                1 => true,
                _ => return None,
            };
            heads.push((edge, reverse));
        }
        let graph = Graph::build(starts, links, penalty, heads)?;
        Some(Self {
            storage: Storage::new(roads * 2, slots, bytes)?,
            graph,
            pools: HashMap::new(),
            traffic: Traffic::default(),
            lane_epoch: 0,
            vehicles: Default::default(),
        })
    }
    fn request(&mut self, op: u32, seq: u64, mut r: Reader) -> Option<Vec<u32>> {
        let count = self.graph.starts.len();
        match op {
            13 => self.vehicles.plan(r, count),
            10..=12 => self.transfer(op, seq, r),
            2 => {
                let slot = r.n()?;
                if r.remaining() != count * 12 || self.pools.contains_key(&slot) {
                    return None;
                }
                let mut data = Vec::with_capacity(count);
                for _ in 0..count {
                    let node = Node::new(r.cost()?, r.demand()?, r.word()?);
                    if node.policy > 3 {
                        return None;
                    }
                    data.push(node);
                }
                let offset = self.storage.insert(slot, &data)?;
                drop(data);
                let mut queue = Frontier::default();
                queue.seed(&self.graph, self.storage.nodes(slot)?);
                let queued = queue.len();
                self.pools.insert(
                    slot,
                    Pool {
                        generation: seq,
                        revision: seq,
                        queue,
                        sinks: Default::default(),
                    },
                );
                Some(vec![offset as u32, (offset >> 32) as u32, queued as u32])
            }
            3 => {
                let slot = r.n()?;
                let generation = r.wide()?;
                let budget = r.word()?;
                let edits = r.n()?;
                let queries = r.n()?;
                if budget > 2_000_000
                    || edits > count
                    || queries > count
                    || r.remaining() != 12 * edits + 4 * queries
                {
                    return None;
                }
                let mut changes = Vec::with_capacity(edits);
                for _ in 0..edits {
                    let id = r.n()?;
                    if id >= count {
                        return None;
                    }
                    changes.push((id, r.cost()?, r.demand()?));
                }
                let mut ids = Vec::with_capacity(queries);
                for _ in 0..queries {
                    let id = r.n()?;
                    if id >= count {
                        return None;
                    }
                    ids.push(id);
                }
                let pool = self.pools.get_mut(&slot)?;
                let queue = &mut pool.queue;
                if generation != pool.generation {
                    return None;
                }
                let nodes = self.storage.nodes(slot)?;
                for (id, time, demand) in changes {
                    queue.update(&self.graph, nodes, id, time, demand)
                }
                let used = queue.step(&self.graph, nodes, budget);
                if edits > 0 || budget > 0 {
                    pool.revision = seq;
                }
                let mut out = vec![used, queue.len() as u32];
                for id in ids {
                    out.extend([nodes[id].g.to_bits(), nodes[id].rhs.to_bits()])
                }
                Some(out)
            }
            4 => {
                let lanes = Traffic::load(&mut r, count)?;
                r.end()?;
                self.traffic = lanes;
                self.lane_epoch = seq;
                Some(vec![])
            }
            5 if self.lane_epoch != 0 && self.lane_epoch == r.wide()? => self.traffic.batch(&mut r),
            6 => {
                let slot = r.n()?;
                if r.remaining() != 8 {
                    return None;
                }
                if self.pools.get(&slot)?.generation != r.wide()? {
                    return None;
                }
                self.storage.remove(slot)?;
                self.pools.remove(&slot);
                Some(vec![])
            }
            8 => {
                let slot = r.n()?;
                let pool = self.pools.get_mut(&slot)?;
                if r.wide()? != pool.generation {
                    return None;
                }
                // Replacing sink membership is atomic. A lookup (mode 0)
                // still tests today's demand and reachability in both directions.
                match r.word()? {
                    0 => r.end()?,
                    1 => {
                        let keys = r.word()?;
                        let rows = r.n()?;
                        if rows > count {
                            return None;
                        }
                        let mut ids: [Vec<u32>; 2] = Default::default();
                        for _ in 0..rows {
                            let edge = r.word()?;
                            let n = r.n()?;
                            if edge as usize >= count || n == 0 || n > 0x200000 {
                                return None;
                            }
                            for _ in 0..n {
                                if r.word()? >= keys {
                                    return None;
                                }
                            }
                            ids[(edge & 1) as usize].push(edge);
                        }
                        r.end()?;
                        for list in &mut ids {
                            list.sort_unstable();
                            if list.windows(2).any(|p| p[0] == p[1]) {
                                return None;
                            }
                        }
                        pool.sinks = ids;
                    }
                    _ => return None,
                }
                let nodes = self.storage.nodes(slot)?;
                Some(
                    pool.sinks
                        .iter()
                        .filter_map(|ids| {
                            ids.iter().copied().find(|&id| {
                                let node = &nodes[id as usize];
                                node.demand > 0 && node.g != f32::MAX && node.policy & 1 != 0
                            })
                        })
                        .collect(),
                )
            }
            9 => {
                // routes18::filter preserves adjacency order. Do not replace
                // the game's next-hop tie breaking or advance its random state.
                let slot = r.n()?;
                if self.pools.get(&slot)?.generation != r.wide()? {
                    return None;
                }
                let n = r.n()?;
                if n > count || r.remaining() != n * 4 {
                    return None;
                }
                let nodes = self.storage.nodes(slot)?;
                let mut out = Vec::with_capacity(n * 9);
                for _ in 0..n {
                    let id = r.n()?;
                    let junction = *self.graph.starts.get(id ^ 1)? as usize;
                    let mut row = [0u32; 9];

                    for edge in self.graph.exits[junction] {
                        if edge == u32::MAX {
                            break;
                        }
                        let node = &nodes[edge as usize];
                        if node.policy & 1 != 0 {
                            let pos = 1 + 2 * row[0] as usize;
                            row[0] += 1;
                            row[pos] = edge;
                            row[pos + 1] = node.g.to_bits();
                        }
                    }
                    out.extend_from_slice(&row[..1 + 2 * row[0] as usize]);
                }
                Some(out)
            }
            _ => None,
        }
    }
}
#[path = "handoff.rs"]
mod handoff;
impl Service {
    pub fn apply(&mut self, op: u32, epoch: u64, seq: u64, data: &[u8]) -> Option<Vec<u32>> {
        // Epoch advances on city or topology replacement. Never allow an old
        // packet to bind a recycled slot, including after an explicit unload.
        if op == 1 {
            if epoch <= self.epoch || seq == 0 {
                return None;
            }
            self.world = Some(World::load(Reader(data))?);
            self.epoch = epoch;
            self.seq = seq;
            return Some(vec![64]);
        }
        if epoch != self.epoch || seq <= self.seq {
            return None;
        }
        let result = if op == 7 && data.is_empty() {
            self.world = None;
            vec![]
        } else {
            self.world.as_mut()?.request(op, seq, Reader(data))?
        };
        self.seq = seq;
        Some(result)
    }
}

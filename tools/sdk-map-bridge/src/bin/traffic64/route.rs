use openscp_sdk::resource::city::{self, Arc, NO_EDGE};
use std::cell::Cell;

pub struct Graph {
    pub starts: Vec<u32>,
    pub penalty: Vec<f32>,
    pub exits: Vec<[u32; 4]>,
    pub reverse: Vec<bool>,
}
impl Graph {
    // Reject broken rings, duplicate ownership and incomplete topology.
    pub fn build(
        starts: Vec<u32>,
        links: Vec<[u32; 2]>,
        penalty: Vec<f32>,
        heads: Vec<(u32, bool)>,
    ) -> Option<Self> {
        if starts.len() != 2 * links.len() || penalty.len() != links.len() || links.is_empty() {
            return None;
        }
        let mut seen = vec![false; starts.len()];
        let mut exits = Vec::with_capacity(heads.len());
        let mut reverse = Vec::with_capacity(heads.len());
        for (j, (head, allow)) in heads.into_iter().enumerate() {
            let ring = city::exits(head, &links);
            let mut last = NO_EDGE;
            for &edge in ring.iter().take_while(|&&e| e != NO_EDGE) {
                let i = edge as usize;
                if starts[i] as usize != j || seen[i] {
                    return None;
                }
                seen[i] = true;
                last = edge;
            }
            if head != NO_EDGE
                && (last == NO_EDGE || links[(last / 2) as usize][(last & 1) as usize] != head)
            {
                return None;
            }
            exits.push(ring);
            reverse.push(allow || ring[1] == NO_EDGE);
        }
        seen.into_iter().all(|s| s).then_some(Self {
            starts,
            penalty,
            exits,
            reverse,
        })
    }
}

pub struct Node {
    pub(super) rank: Cell<u32>,
    pub(super) key: f32,
    pub g: f32,
    pub rhs: f32,
    pub travel: f32,
    pub demand: i32,
    pub policy: u32,
}
impl Node {
    pub fn new(travel: f32, demand: i32, policy: u32) -> Self {
        Self {
            rank: Cell::new(NO_EDGE),
            key: f32::MAX,
            g: f32::MAX,
            rhs: f32::MAX,
            travel,
            demand,
            policy,
        }
    }
    fn enabled(&self) -> bool {
        self.policy & 1 != 0
    }
}
#[derive(Default)]
pub struct Frontier(Vec<Cell<u32>>);
impl Frontier {
    pub fn len(&self) -> usize {
        self.0.len()
    }
    // A warm pool already has a tie order. Insertion/heapify could change the
    // next pop, even with identical g/rhs. Require a dense, bijective rank map.
    pub(super) fn restore(nodes: &[Node], depth: usize) -> Option<Self> {
        Self::restore_mode::<false>(nodes, depth)
    }
    pub(super) fn restore_partial(nodes: &[Node], depth: usize) -> Option<Self> {
        Self::restore_mode::<true>(nodes, depth)
    }
    fn restore_mode<const ALLOW_BARRIER: bool>(nodes: &[Node], depth: usize) -> Option<Self> {
        if depth > nodes.len() {
            return None;
        }
        let ids: Vec<_> = (0..depth).map(|_| Cell::new(NO_EDGE)).collect();
        for (id, node) in nodes.iter().enumerate() {
            let rank = node.rank.get();
            if rank == NO_EDGE {
                continue;
            }
            if (!ALLOW_BARRIER && !node.enabled())
                || ids.get(rank as usize)?.replace(id as u32) != NO_EDGE
            {
                return None;
            }
        }
        for (i, edge) in ids.iter().enumerate() {
            let node = nodes.get(edge.get() as usize)?;
            if i > 0 && nodes[ids[(i - 1) / 2].get() as usize].key > node.key {
                return None;
            }
        }
        Some(Self(ids))
    }
    // The same tie order as sdk_route_sift. Back references are indices.
    fn place(&self, nodes: &[Node], at: usize, id: u32) {
        let slots = &self.0;
        let end = city::sift(
            at,
            slots.len(),
            nodes[id as usize].key,
            |i| nodes[slots[i].get() as usize].key,
            |from, to| {
                let edge = slots[from].get();
                slots[to].set(edge);
                nodes[edge as usize].rank.set(to as u32);
            },
        );
        slots[end].set(id);
        nodes[id as usize].rank.set(end as u32);
    }
    fn remove(&mut self, nodes: &[Node], at: usize) {
        nodes[self.0[at].get() as usize].rank.set(NO_EDGE);
        let last = self.0.pop().unwrap().get();
        if at < self.len() {
            self.place(nodes, at, last)
        }
    }
    fn relax(&mut self, graph: &Graph, nodes: &mut [Node], id: usize) {
        let node = &nodes[id];
        if !node.enabled() {
            return;
        }
        let j = graph.starts[id ^ 1] as usize;
        let mut arcs = [Arc {
            travel: 0.,
            penalty: 0.,
            downstream: f32::MAX,
        }; 4];
        let mut used = 0;
        for edge in graph.exits[j] {
            if edge == NO_EDGE {
                break;
            }
            let k = edge as usize;
            if !nodes[k].enabled() || (k / 2 == id / 2 && !graph.reverse[j]) {
                continue;
            }
            arcs[used] = Arc {
                travel: nodes[k].travel,
                penalty: graph.penalty[k / 2],
                downstream: nodes[k].g,
            };
            used += 1;
        }
        let demand = if node.demand == 0 && node.policy & 2 != 0 {
            nodes[id ^ 1].demand
        } else {
            node.demand
        };
        let result = city::relax(&arcs[..used], node.travel, node.g, demand);
        let rank = node.rank.get();
        nodes[id].rhs = result.rhs;
        if result.dirty == 0 {
            if rank != NO_EDGE {
                self.remove(nodes, rank as usize)
            }
            return;
        }
        if rank != NO_EDGE && nodes[id].key == result.key {
            return;
        }
        nodes[id].key = result.key;
        let at = if rank == NO_EDGE {
            self.0.push(Cell::new(id as u32));
            self.len() - 1
        } else {
            rank as usize
        };
        self.place(nodes, at, id as u32);
    }
    fn junction(&mut self, graph: &Graph, nodes: &mut [Node], j: usize) {
        for edge in graph.exits[j] {
            if edge == NO_EDGE {
                break;
            }
            self.relax(graph, nodes, (edge as usize) ^ 1);
        }
    }
    pub fn seed(&mut self, graph: &Graph, nodes: &mut [Node]) {
        for id in 0..nodes.len() {
            if nodes[id].demand > 0 {
                self.relax(graph, nodes, id);
                if nodes[id ^ 1].policy & 2 != 0 {
                    self.relax(graph, nodes, id ^ 1)
                }
            }
        }
    }
    pub fn update(
        &mut self,
        graph: &Graph,
        nodes: &mut [Node],
        id: usize,
        travel: f32,
        demand: i32,
    ) {
        let changed = nodes[id].travel != travel;
        nodes[id].travel = travel;
        nodes[id].demand = demand;
        self.relax(graph, nodes, id);
        if nodes[id ^ 1].policy & 2 != 0 {
            self.relax(graph, nodes, id ^ 1)
        }
        if changed {
            self.junction(graph, nodes, graph.starts[id] as usize)
        }
    }
    pub fn step(&mut self, graph: &Graph, nodes: &mut [Node], budget: u32) -> u32 {
        self.advance::<false>(graph, nodes, budget)
    }
    pub(super) fn step_covered(&mut self, graph: &Graph, nodes: &mut [Node], budget: u32) -> u32 {
        self.advance::<true>(graph, nodes, budget)
    }
    fn advance<const PARTIAL: bool>(
        &mut self,
        graph: &Graph,
        nodes: &mut [Node],
        budget: u32,
    ) -> u32 {
        let mut used = 0;
        while used < budget && !self.0.is_empty() {
            let id = self.0[0].get() as usize;
            // For an increase, refreshing the root also reads its far end.
            // Stop BEFORE the pop so x86 can take the exact remaining budget.
            if PARTIAL
                && (graph.starts[id] == NO_EDGE
                    || (nodes[id].g <= nodes[id].rhs && graph.starts[id ^ 1] == NO_EDGE))
            {
                break;
            }
            self.remove(nodes, 0);
            // An imported heap may carry an older, lower key. The native
            // dispatch charges this requeue against the same pop budget.
            let lower = nodes[id].g > nodes[id].rhs;
            let key = if lower { nodes[id].rhs } else { nodes[id].g };
            if key > nodes[id].key {
                nodes[id].key = key;
                let at = self.len();
                self.0.push(Cell::new(id as u32));
                self.place(nodes, at, id as u32);
                used += 1;
                continue;
            }
            nodes[id].g = if lower { nodes[id].rhs } else { f32::MAX };
            self.junction(graph, nodes, graph.starts[id] as usize);
            if !lower {
                self.relax(graph, nodes, id)
            }
            used += 1;
        }
        used
    }
}

// A compact, closed star for the supported (two-way) junctions. The
// incoming directions are the only mutable nodes. All outgoing g values
// are boundary conditions. EA keeps the global queue and its tie order.
pub(super) struct PendingPool {
    graph: Graph,
    nodes: [Node; 8],
    frontier: Frontier,
}
impl Default for PendingPool {
    fn default() -> Self {
        Self {
            graph: Graph {
                starts: vec![0; 8],
                penalty: vec![0.; 4],
                exits: vec![[NO_EDGE; 4]],
                reverse: vec![false],
            },
            nodes: std::array::from_fn(|_| Node::new(0., 0, 1)),
            frontier: Frontier::default(),
        }
    }
}
impl PendingPool {
    pub(super) fn solve(&mut self, slot: &mut [u32]) -> bool {
        let n = slot[3] as usize;
        if !(2..=4).contains(&n) {
            return false;
        }
        self.graph.exits[0].fill(NO_EDGE);
        for (i, src) in slot[8..32].as_chunks::<6>().0.iter().take(n).enumerate() {
            let f = |k: usize| f32::from_bits(src[k]);
            if !(0..5).all(|k| f(k).is_finite()) {
                return false;
            }
            self.graph.exits[0][i] = (2 * i) as u32;
            self.graph.penalty[i] = f(1);
            self.nodes[i * 2] = Node::new(f(0), 0, 1);
            self.nodes[i * 2].g = f(2);
            self.nodes[i * 2 + 1] = Node::new(f(3), src[5] as i32, 1);
            self.nodes[i * 2 + 1].g = f(4);
        }
        for reverse in [false, true] {
            self.graph.reverse[0] = reverse;
            self.frontier.0.clear();
            for i in 0..n {
                self.nodes[2 * i + 1].rank.set(NO_EDGE);
            }
            self.frontier.junction(&self.graph, &mut self.nodes, 0);
            let offset = 32 + 12 * usize::from(reverse);
            for i in 0..n {
                let v = &self.nodes[2 * i + 1];
                let key = if v.g > v.rhs { v.rhs } else { v.g };
                let at = offset + 3 * i;
                slot[at..at + 3].copy_from_slice(&[
                    v.rhs.to_bits(),
                    key.to_bits(),
                    u32::from(v.rank.get() != NO_EDGE),
                ]);
            }
        }
        true
    }
}

#[test]
fn pending_pool_matches_exact_junction_after_reuse() {
    let mut pool = PendingPool::default();
    for seed in 0..512 {
        let mut packet = [0; 64];
        let n = 2 + seed % 3;
        packet[3] = n as u32;
        let rows = std::array::from_fn::<_, 4, _>(|i| {
            let travel = (seed % 7 + i) as f32;
            let penalty = (i as f32 - 1.) * 0.25;
            let downstream = if (seed + i) % 9 == 0 {
                f32::MAX
            } else {
                i as f32
            };
            let base = (i + 2) as f32;
            let current = (seed % 13) as f32;
            let demand = (seed % 5) as i32 - 3;
            let a = 8 + 6 * i;
            packet[a..a + 6].copy_from_slice(&[
                travel.to_bits(),
                penalty.to_bits(),
                downstream.to_bits(),
                base.to_bits(),
                current.to_bits(),
                demand as u32,
            ]);
            city::Approach {
                arc: Arc {
                    travel,
                    penalty,
                    downstream,
                },
                base,
                current,
                demand,
            }
        });
        assert!(pool.solve(&mut packet));
        for reverse in [false, true] {
            let mut out = std::array::from_fn::<_, 4, _>(|_| city::Relaxed {
                rhs: 0.,
                key: 0.,
                dirty: 0,
            });
            assert!(city::junction(&rows[..n], reverse, &mut out[..n]));
            for (i, v) in out.iter().take(n).enumerate() {
                let at = 32 + 12 * usize::from(reverse) + i * 3;
                assert_eq!(
                    packet[at..at + 3],
                    [v.rhs.to_bits(), v.key.to_bits(), v.dirty]
                );
            }
        }
        packet[8] = f32::NAN.to_bits();
        assert!(!pool.solve(&mut packet));
    }
}

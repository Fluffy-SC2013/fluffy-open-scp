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
    rank: Cell<u32>,
    key: f32,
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
        let mut used = 0;
        while used < budget && !self.0.is_empty() {
            let id = self.0[0].get() as usize;
            self.remove(nodes, 0);
            let lower = nodes[id].g > nodes[id].rhs;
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

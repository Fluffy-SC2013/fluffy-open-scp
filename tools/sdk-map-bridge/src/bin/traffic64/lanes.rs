// Per-directed-link snapshot. Inputs are owner-filtered in original list order.
// Candidate masks and lifecycle events come from the owner, never a vehicle pointer.
use super::service::Reader;
use std::collections::HashMap;

pub struct Lanes {
    count: usize,
    space: [f32; 4],
    reservations: [u32; 4],
}
#[derive(Default)]
pub struct Traffic {
    lanes: HashMap<u32, Lanes>,
    choices: HashMap<u64, (u32, usize)>,
}
impl Traffic {
    pub fn load(r: &mut Reader, edges: usize) -> Option<Self> {
        let mut traffic = Self::default();
        let rows = r.n()?;
        if rows > edges {
            return None;
        }
        for _ in 0..rows {
            let (edge, row) = Self::row(r, edges)?;
            if traffic.lanes.insert(edge, row).is_some() {
                return None;
            }
        }
        Some(traffic)
    }
    fn row(r: &mut Reader, edges: usize) -> Option<(u32, Lanes)> {
        let edge = r.word()?;
        let count = r.n()?;
        let length = r.float()?;
        if edge as usize >= edges
            || !(1..=4).contains(&count)
            || !(0.1 < length && length <= 50000.)
        {
            return None;
        }
        let mut start = [0.; 4];
        let mut space = [0.; 4];
        for i in 0..count {
            start[i] = r.float()?;
            space[i] = (r.float()? - start[i]).abs() * length;
            if !space[i].is_finite() {
                return None;
            }
        }
        let cars = r.n()?;
        if cars > 4096 {
            return None;
        }
        // Last obstruction in forward order is the first in reverse order,
        // as in vehicles30::spaces. A straddling vehicle occupies both.
        for _ in 0..cars {
            let p = r.float()?;
            let lane = r.float()? - 0.5;
            if lane < -0.5 || lane > count as f32 - 0.5 {
                continue;
            }
            let near = (lane + 0.5).floor();
            let split = (lane - near).abs() > 0.1;
            for i in 0..count {
                if if split {
                    (lane - i as f32).abs() < 1.
                } else {
                    i == (near as usize).min(count - 1)
                } {
                    space[i] = (start[i] - p).abs() * length - 8.;
                    if !space[i].is_finite() {
                        return None;
                    }
                }
            }
        }
        Some((
            edge,
            Lanes {
                count,
                space,
                reservations: [0; 4],
            },
        ))
    }
    // The shared-memory producer always sends one link. Keep old multi-link
    // validation for compatibility without allocating a map for the hot case.
    pub(super) fn scores(r: &mut Reader, edge: u32) -> Option<[f32; 4]> {
        const LIMIT: usize = 524288;
        if r.0.starts_with(&1u32.to_le_bytes()) {
            r.word()?;
            let (key, row) = Self::row(r, LIMIT)?;
            return (edge == key).then_some(row.space);
        }
        Self::load(r, LIMIT)?.spaces(edge)
    }
    pub fn batch(&mut self, r: &mut Reader) -> Option<Vec<u32>> {
        let n = r.n()?;
        if n > 1_000_000 || r.remaining() != n * 24 {
            return None;
        }
        let mut orders = Vec::with_capacity(n);
        for _ in 0..n {
            let vehicle = r.wide()?;
            let edge = r.word()?;
            let stock = r.n()?;
            let mask = r.word()?;
            let op = r.word()?; // plan, consume, cancel
            if op > 2 {
                return None;
            }
            if op != 2 {
                let count = self.lanes.get(&edge)?.count;
                if stock >= count || mask >> count != 0 || mask & (1 << stock) == 0 {
                    return None;
                }
            }
            orders.push((vehicle, edge, stock, mask, op));
        }
        if self.choices.len() + orders.iter().filter(|row| row.4 == 0).count() > 2_000_000 {
            return None;
        }
        let mut out = Vec::with_capacity(n);
        for (vehicle, edge, stock, mask, op) in orders {
            if op == 0
                && let Some(&(previous, lane)) = self.choices.get(&vehicle)
                && previous == edge
                && mask & (1 << lane) != 0
            {
                out.push(lane as u32);
                continue;
            }
            if let Some((previous, lane)) = self.choices.remove(&vehicle) {
                self.lanes.get_mut(&previous).unwrap().reservations[lane] -= 1;
                if previous == edge && op == 1 && mask & (1 << lane) != 0 {
                    out.push(lane as u32);
                    continue;
                }
            }
            if op == 2 {
                out.push(u32::MAX);
                continue;
            }
            let row = self.lanes.get_mut(&edge).unwrap();
            let score = |i: usize| row.space[i] - 8. * row.reservations[i] as f32;
            let mut best = stock;
            for i in 0..row.count {
                if mask & (1 << i) != 0
                    && (op == 0 || score(i) >= 12.)
                    && score(i) > score(best) + 8.
                {
                    best = i
                }
            }
            if op == 0 {
                row.reservations[best] += 1;
                self.choices.insert(vehicle, (edge, best));
            }
            out.push(best as u32);
        }
        Some(out)
    }
}

impl Traffic {
    pub(super) fn spaces(&self, edge: u32) -> Option<[f32; 4]> {
        self.lanes.get(&edge).map(|row| row.space)
    }
}

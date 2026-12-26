//! RT64 offline op 13. Frozen, front-to-back directed links only. Outputs are
//! predictions, never authority to cross a junction, change lanes or deliver.
use super::service::Reader;
use openscp_sdk::display::Tandem;
use std::time::Duration;

const NONE: u32 = u32::MAX;
const MAX_CARS: usize = 262144;
// Explicit opt-in for offline comparisons. Splitting a small batch usually
// costs more than a single scan. Do not infer a live threshold from fixtures.
const REQUEST_PEER: u32 = 1 | (1 << 16);
const LINK_BYTES: usize = 13 * 4;
const CAR_BYTES: usize = 6 * 4;

#[derive(Default)]
pub(super) struct Planner {
    peer: Option<Tandem<Part>>,
    spare: Part,
}

#[derive(Default)]
struct Part {
    data: Vec<u8>,
    dt: f32,
    out: Vec<u32>,
    valid: bool,
}

impl Part {
    fn prepare(&mut self, data: &[u8], dt: f32, cars: usize) {
        self.data.clear();
        self.data.extend_from_slice(data);
        self.dt = dt;
        self.out.clear();
        self.out.reserve(cars * 6);
        self.valid = false;
    }
    fn compute(&mut self) {
        self.valid = solve(&self.data, self.dt, &mut self.out).is_some();
    }
}

fn solve(data: &[u8], dt: f32, out: &mut Vec<u32>) -> Option<()> {
    let mut input = Reader(data);
    let mut cars = [EMPTY; 512];
    let mut rear = [[NONE; 4]; 512];
    while input.remaining() != 0 {
        link(&mut input, dt, out, &mut cars, &mut rear)?;
    }
    Some(())
}

impl Planner {
    pub(super) fn plan(&mut self, mut r: Reader, edges: usize) -> Option<Vec<u32>> {
        let parallel = match r.word()? {
            1 => false,
            REQUEST_PEER => true,
            _ => return None,
        };
        let dt = r.float()?;
        let links = r.n()?;
        let cars = r.n()?;
        if !(dt > 0. && dt <= 0.1)
            || links == 0
            || links > edges
            || links > cars
            || cars > MAX_CARS
            || r.remaining() != links * LINK_BYTES + cars * CAR_BYTES
        {
            return None;
        }
        // Validate framing before dispatch. Never split a link or cut between
        // the two lanes occupied by a vehicle. Indexes in replies are link-local.
        let data = r.0;
        let mut last = None;
        let mut total = 0;
        let mut cut = (data.len(), cars);
        for _ in 0..links {
            let edge = r.n()?;
            let lanes = r.n()?;
            let n = r.n()?;
            if edge >= edges
                || last.is_some_and(|e| edge <= e)
                || !(1..=4).contains(&lanes)
                || !(1..=512).contains(&n)
            {
                return None;
            }
            last = Some(edge);
            total += n;
            r.0 = r.0.get(40 + n * CAR_BYTES..)?;
            if parallel && total.abs_diff(cars / 2) < cut.1.abs_diff(cars / 2) {
                cut = (data.len() - r.remaining(), total);
            }
        }
        if total != cars || r.remaining() != 0 {
            return None;
        }
        let local = |bytes: &[u8]| {
            let mut result = Vec::with_capacity(cars * 6);
            solve(bytes, dt, &mut result)?;
            Some(result)
        };
        if cut.1 == cars {
            return local(data);
        }
        if self.peer.is_none() {
            self.peer = Tandem::start("rt64-vehicle", Part::compute).ok();
        }
        let Some(peer) = self.peer.as_mut() else {
            return local(data);
        };
        let mut b = std::mem::take(&mut self.spare);
        b.prepare(&data[cut.0..], dt, cars - cut.1);
        // Offline watchdog only. No such wait is installed in the game.
        match peer.pair(b, Duration::from_millis(50), || local(&data[..cut.0])) {
            Ok(Some((first, b))) => {
                self.spare = b;
                if !self.spare.valid {
                    return None;
                }
                let mut result = first?;
                result.extend_from_slice(&self.spare.out);
                Some(result)
            }
            Ok(None) => None,
            Err(b) => {
                self.spare = b;
                local(data)
            }
        }
    }
}

// Ten cumulative distances, in geometry order. Increasing s always means
// moving forward, even on the reverse edge. Never extrapolate across a node.
#[derive(Clone, Copy, Default)]
pub(super) struct ArcTable {
    pub(super) metres: [f32; 11],
    pub(super) reverse: bool,
}
impl ArcTable {
    fn distance(&self, t: f32) -> f32 {
        let i = ((10. * t) as usize).min(9);
        let f = if t == 1. {
            1.
        } else {
            ((t - i as f32 * 0.1) * 10.).clamp(0., 1.)
        };
        let a = self.metres[i];
        let b = self.metres[i + 1];
        if self.reverse {
            (b - a) * (1. - f) + (self.metres[10] - b)
        } else {
            a + (b - a) * f
        }
    }
    pub(super) fn advance(&self, s: f32) -> (f32, f32) {
        let end = self.metres[10];
        if s >= end {
            return (if self.reverse { 0. } else { 1. }, s - end);
        }
        let mut start = 0.;
        for k in 0..10 {
            let i = if self.reverse { 9 - k } else { k };
            let stop = if self.reverse {
                end - self.metres[i]
            } else {
                self.metres[i + 1]
            };
            if s < stop {
                let fraction = (s - start) / (self.metres[i + 1] - self.metres[i]);
                let t = if self.reverse {
                    (i + 1) as f32 * 0.1 - fraction * 0.1
                } else {
                    i as f32 * 0.1 + fraction * 0.1
                };
                return (t.clamp(0., 1.), 0.);
            }
            start = stop;
        }
        unreachable!()
    }
}

#[derive(Copy, Clone)]
struct Car {
    t: f32,
    s: f32,
    end: f32,
    clearance: f32,
    lane: usize,
    other: usize,
    allowed: u32,
}
const EMPTY: Car = Car {
    t: 0.,
    s: 0.,
    end: 0.,
    clearance: 0.,
    lane: 0,
    other: 0,
    allowed: 0,
};

fn link(
    r: &mut Reader,
    dt: f32,
    out: &mut Vec<u32>,
    cars: &mut [Car; 512],
    rear: &mut [[u32; 4]; 512],
) -> Option<()> {
    let reverse = r.word()? & 1 != 0;
    let lanes = r.n()?;
    let n = r.n()?;
    let mut arc = ArcTable {
        metres: [0.; 11],
        reverse,
    };
    for i in 1..=10 {
        let s = r.float()?;
        if s <= arc.metres[i - 1] || s > 50000. {
            return None;
        }
        arc.metres[i] = s;
    }
    let length = arc.metres[10];
    if length <= 0.1 {
        return None;
    }

    let mut prev = f32::INFINITY;
    for car in &mut cars[..n] {
        let t = r.float()?;
        let speed = r.float()?;
        let clearance = r.float()?;
        let lane = r.n()?;
        let other = r.n()?;
        let allowed = r.word()?;
        if !(0.0..=1.).contains(&t)
            || !(0.0..=500.).contains(&speed)
            || !(0.0..=500.).contains(&clearance)
            || lane >= lanes
            || other >= lanes
            || allowed >> lanes != 0
        {
            return None;
        }
        let s = arc.distance(t);
        if s > prev {
            return None;
        }
        prev = s;
        *car = Car {
            t,
            s,
            end: s + speed * dt,
            clearance,
            lane,
            other,
            allowed,
        };
    }
    let mut behind = [NONE; 4];
    for i in (0..n).rev() {
        rear[i] = behind;
        behind[cars[i].lane] = i as u32;
        behind[cars[i].other] = i as u32;
    }
    let mut ahead = [NONE; 4];
    for (i, car) in cars[..n].iter().enumerate() {
        let mut blocked = 0;
        // Broad phase only. Check the swept gap at both endpoints under
        // constant speed. Straddlers block both lanes. No reservations here.
        for (j, &front) in ahead[..lanes].iter().enumerate() {
            let back = rear[i][j];
            if (front != NONE && conflict(&cars[front as usize], car))
                || (back != NONE && conflict(car, &cars[back as usize]))
            {
                blocked |= 1 << j;
            }
        }
        let lead = ahead[car.lane];
        let mut target = NONE;
        if lanes == 3 && car.lane == car.other && lead != NONE && n > 1 {
            let bound = if reverse { 0. } else { 1. };
            let free = |j: usize| {
                let t = if ahead[j] == NONE {
                    bound
                } else {
                    cars[ahead[j] as usize].t
                };
                (t - car.t).abs() * length
            };
            let gap = free(car.lane);
            if gap < 85. && (bound - car.t).abs() * length > 25. {
                let mut best = gap + 12.;
                for j in 0..lanes {
                    if j.abs_diff(car.lane) == 1
                        && (car.allowed & !blocked) & (1 << j) != 0
                        && free(j) > best
                    {
                        best = free(j);
                        target = j as u32;
                    }
                }
            }
        }
        let (t, over) = if car.end == car.s {
            (car.t, 0.)
        } else {
            arc.advance(car.end)
        };
        out.extend([
            t.to_bits(),
            over.to_bits(),
            lead,
            rear[i][car.lane],
            target,
            blocked,
        ]);
        ahead[car.lane] = i as u32;
        ahead[car.other] = i as u32;
    }
    Some(())
}
fn conflict(front: &Car, back: &Car) -> bool {
    (front.s - back.s).min(front.end - back.end) < back.clearance
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(links: usize, n: usize) -> Vec<u8> {
        let mut v = vec![1, 0.1f32.to_bits(), links as u32, (links * n) as u32];
        for e in 0..links {
            v.extend([e as u32, 3, n as u32]);
            for i in 1..=10 {
                v.push((i as f32 * 100.).to_bits());
            }
            for i in 0..n {
                let f = (i + 1) as f32 / (n + 1) as f32;
                let t = if e % 2 == 0 { 1. - f } else { f };
                let lane = (i % 3) as u32;
                let other = if i % 9 == 0 { (lane + 1) % 3 } else { lane };
                v.extend([
                    t.to_bits(),
                    ((i % 19) as f32).to_bits(),
                    8f32.to_bits(),
                    lane,
                    other,
                    7,
                ]);
            }
        }
        v.into_iter().flat_map(u32::to_le_bytes).collect()
    }
    #[test]
    fn duplicate_edges_and_unknown_flags_fail_closed() {
        let mut planner = Planner::default();
        let mut data = fixture(2, 1);
        let offset = 16 + LINK_BYTES + CAR_BYTES;
        let expected = planner.plan(Reader(&data), 2).unwrap();
        assert!(planner.peer.is_none());
        data[..4].copy_from_slice(&REQUEST_PEER.to_le_bytes());
        assert_eq!(planner.plan(Reader(&data), 2).unwrap(), expected);
        assert!(planner.peer.is_some());
        data[offset..offset + 4].copy_from_slice(&0u32.to_le_bytes());
        assert!(planner.plan(Reader(&data), 2).is_none());
        data[offset..offset + 4].copy_from_slice(&1u32.to_le_bytes());
        data[..4].copy_from_slice(&(REQUEST_PEER | 2).to_le_bytes());
        assert!(planner.plan(Reader(&data), 2).is_none());
    }
    #[test]
    fn reverse_curve_boundaries_and_overrun() {
        for reverse in [true, false] {
            let table = ArcTable {
                metres: std::array::from_fn(|i| (i * i) as f32),
                reverse,
            };
            for k in 0..=1000 {
                let t = k as f32 / 1000.;
                let (u, d) = table.advance(table.distance(t));
                assert!((t - u).abs() < 0.00001 && d == 0.);
            }
            assert_eq!(table.advance(102.), (if reverse { 0. } else { 1. }, 2.));
        }
    }
    #[test]
    fn parallel_matches_serial_including_straddlers_and_reuse() {
        let mut p = Planner::default();
        for (links, n) in [(5, 3), (1, 1), (33, 512), (50, 32), (128, 2)] {
            let data = fixture(links, n);
            let mut pair = data.clone();
            pair[..4].copy_from_slice(&REQUEST_PEER.to_le_bytes());
            let expected = p.plan(Reader(&data), links).unwrap();
            assert_eq!(expected.len(), 6 * links * n);
            assert_eq!(p.plan(Reader(&pair), links).unwrap(), expected);
            if n > 1 {
                assert_eq!(expected[8], 0);
            }
        }
        assert!(p.peer.is_some());
        let mut data = fixture(8, 512);
        data[..4].copy_from_slice(&REQUEST_PEER.to_le_bytes());
        let len = data.len();
        data[len - 4..].copy_from_slice(&8u32.to_le_bytes());
        assert!(p.plan(Reader(&data), 8).is_none());
    }
    #[test]
    #[ignore = "release microbenchmark"]
    fn batch_cost() {
        use std::time::Instant;
        let mut p = Planner::default();
        for (links, n) in [
            (32, 8),
            (128, 8),
            (256, 16),
            (1024, 8),
            (64, 128),
            (1024, 32),
        ] {
            let data = fixture(links, n);
            let mut pair = data.clone();
            pair[..4].copy_from_slice(&REQUEST_PEER.to_le_bytes());
            let expected = p.plan(Reader(&data), links).unwrap();
            let mut samples = [Vec::new(), Vec::new()];
            for i in 0..220 {
                for k in [i % 2, 1 - i % 2] {
                    let start = Instant::now();
                    let out = p
                        .plan(Reader(if k == 0 { &data } else { &pair }), links)
                        .unwrap();
                    let ns = start.elapsed().as_nanos();
                    assert_eq!(expected, out);
                    if i >= 20 {
                        samples[k].push(ns);
                    }
                }
            }
            assert!(p.peer.is_some());
            let us = samples.map(|mut v| {
                v.sort_unstable();
                [v[99] as f64 / 1000., v[189] as f64 / 1000.]
            });
            println!("{links} x {n} median/p95 us {us:?}");
        }
    }
}

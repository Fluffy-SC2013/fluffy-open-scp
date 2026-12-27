//! EA48 single-flight vehicle mailbox. A failed transaction poisons the
//! delta base until the producer offers another full snapshot.
use super::{audit::clock, live::MxcsrScope, vehicle::ArcTable};
use openscp_sdk::display::Tandem;
use std::{
    sync::atomic::{
        AtomicU32 as Word,
        Ordering::{Acquire, Relaxed, Release},
    },
    time::Duration,
};

const LINKS: usize = 16384;
const CARS: usize = 32768;
const HANDLERS: usize = 4;
const INPUT: usize = 18 * LINKS + 4 * CARS;
pub(super) const WORDS: usize = 16 + INPUT + 8 * CARS + 8;
const NONE: u32 = u32::MAX;

#[derive(Default, Clone, Copy)]
struct Span {
    seq: u32,
    start: usize,
    n: usize,
}
#[derive(Default)]
struct HandlerDelta {
    seq: u32,
    step: [u32; 2],
    spans: Vec<Span>,
    previous: Vec<[u32; 3]>,
}
#[derive(Default)]
pub(super) struct Resident {
    epoch: u32,
    tables_invalid: bool,
    tables: Vec<ArcTable>,
    handlers: [HandlerDelta; HANDLERS],
    current: Vec<[u32; 3]>,
    pair: [Jobs; 2],
    peer: Option<Tandem<Jobs>>,
}
struct Road {
    arc: ArcTable,
    lanes: usize,
    length: f32,
    bounds: [f32; 3],
    n: usize,
}
#[derive(Default)]
struct Jobs {
    roads: Vec<Road>,
    rows: Vec<[u32; 3]>,
    results: Vec<[u32; 8]>,
    neighbours: Vec<[[u32; 4]; 2]>,
    stages: [u64; 4],
    dt: f32,
    ftz: u32,
    valid: bool,
}
struct Input<'a>(&'a [Word]);
impl Input<'_> {
    fn next(&mut self) -> Option<u32> {
        let (v, left) = self.0.split_first()?;
        self.0 = left;
        Some(v.load(Relaxed))
    }
    fn number(&mut self) -> Option<f32> {
        let x = f32::from_bits(self.next()?);
        x.is_finite().then_some(x)
    }
}
fn stamp(mem: &[Word], index: usize) {
    let v = clock();
    mem[index].store(v as u32, Relaxed);
    mem[index + 1].store((v >> 32) as u32, Relaxed);
}
impl Resident {
    // Reserve the fixed road directory and start the one CPU peer before the
    // owner observes ready. Do not charge thread creation to a live substep.
    pub(super) fn prepare(&mut self) {
        self.tables.resize(65536, ArcTable::default());
        // Pre-allocate all four handler span arrays up front so EA's 2nd/3rd
        // 0xD26B84 handlers never stall a live substep allocating 65,536 spans.
        for h in &mut self.handlers {
            h.spans.resize(65536, Span::default());
        }
        self.peer = Tandem::start("traffic48", Jobs::solve).ok();
    }
    pub(super) fn dispatch(&mut self, mem: &[Word]) -> bool {
        if mem.len() < WORDS || mem[0].load(Acquire) != 1 {
            return false;
        }
        stamp(mem, 10);
        // Low byte selects mode (0=delta, 1=reset, 2=speed correct); bits 8..10
        // select handler slot (0..3) so EA's three 0xD26B84 handlers never clobber
        // each other's positional delta baselines.
        let raw_reset = mem[8].load(Relaxed);
        let mode = raw_reset & 0xff;
        let slot = ((raw_reset >> 8) & 0xff) as usize;
        let ok = if (raw_reset & !0x03ff) != 0 || slot >= HANDLERS {
            false
        } else if mode == 2 {
            self.correct(mem, slot).is_some()
        } else {
            self.import(mem, mode, slot).is_some()
        };
        if !ok {
            if slot < HANDLERS {
                self.handlers[slot].seq = 0;
            }
            if mode == 1 {
                self.tables_invalid = true;
            }
        }
        stamp(mem, 14);
        mem[0].store(if ok { 2 } else { 3 }, Release);
        true
    }
    fn correct(&self, m: &[Word], slot: usize) -> Option<()> {
        let val = |i: usize| m[i].load(Relaxed);
        let _fp = MxcsrScope::enter(val(3))?;
        let dt = f32::from_bits(val(4));
        let n = val(6) as usize;
        let h = &self.handlers[slot];
        if h.seq == 0
            || self.tables_invalid
            || val(1) != h.seq
            || val(2) != self.epoch
            || [val(3), val(4)] != h.step
            || !(dt > 0. && dt <= 0.1)
            || !(1..=CARS).contains(&n)
            || val(7) as usize != n * 6
        {
            return None;
        }
        let mut rows = Input(&m[16..16 + n * 6]);
        let mut prior = None;
        stamp(m, 12);
        for result in &m[16 + INPUT..].as_chunks::<8>().0[..n] {
            let edge = rows.next()? as usize;
            let i = rows.next()? as usize;
            let span = h.spans.get(edge)?;
            if span.seq != h.seq
                || i < span.start
                || i >= span.start + span.n
                || prior.is_some_and(|old| i <= old)
            {
                return None;
            }
            prior = Some(i);
            let speed = integrate(
                rows.number()?,
                rows.number()?,
                rows.number()?,
                rows.number()?,
                dt,
            )?;
            let t = f32::from_bits(h.previous.get(i)?[0]);
            let arc = &self.tables[edge];
            let distance = position(arc, t) + speed * dt;
            if !(0.0..=50100.).contains(&distance) {
                return None;
            }
            let (u, over) = arc.advance(distance);
            for (dst, x) in result.iter().zip([speed, distance, u, over]) {
                dst.store(x.to_bits(), Relaxed);
            }
        }
        Some(())
    }

    fn import(&mut self, m: &[Word], mode: u32, slot: usize) -> Option<()> {
        let val = |i: usize| m[i].load(Relaxed);
        let (seq, epoch, ftz) = (val(1), val(2), val(3));
        let _fp = MxcsrScope::enter(ftz)?;
        let dt = f32::from_bits(val(4));
        let (links, cars, words) = (val(5) as usize, val(6) as usize, val(7) as usize);
        if seq == 0
            || !(dt > 0. && dt <= 0.1)
            || !(1..=LINKS).contains(&links)
            || !(links..=CARS).contains(&cars)
            || words > INPUT
        {
            return None;
        }
        match mode {
            1 => {
                if self.tables.len() != 65536 || self.tables_invalid || self.epoch != epoch {
                    self.tables.clear();
                    self.tables.resize(65536, ArcTable::default());
                    for h in &mut self.handlers {
                        h.seq = 0;
                        h.previous.clear();
                        h.spans.clear();
                    }
                    self.epoch = epoch;
                    self.tables_invalid = false;
                }
                let h = &mut self.handlers[slot];
                h.spans.clear();
                h.spans.resize(65536, Span::default());
                h.previous.clear();
                h.seq = 0;
            }
            0 if !self.tables_invalid
                && epoch == self.epoch
                && self.handlers[slot].seq != 0
                && seq == self.handlers[slot].seq.wrapping_add(1) => {}
            _ => return None,
        }
        for job in &mut self.pair {
            job.dt = dt;
            job.ftz = ftz;
            job.roads.clear();
            job.rows.clear();
            job.valid = false;
        }
        self.current.clear();
        let mut data = Input(&m[16..16 + words]);
        let mut last = None;
        let h = &mut self.handlers[slot];
        for _ in 0..links {
            let id = data.next()? as usize;
            let n = data.next()? as usize;
            let lanes = data.next()? as usize;
            let flags = data.next()?;
            let edits = (flags & 0x7fff_ffff) as usize;
            let length = data.number()?;
            let bounds = [data.number()?, data.number()?, data.number()?];
            if last.is_some_and(|v| id <= v)
                || !(1..=512).contains(&n)
                || edits > n
                || !(1..=4).contains(&lanes)
                || !(0.1..=50000.).contains(&length)
                || self.current.len() + n > cars
            {
                return None;
            }
            last = Some(id);
            let arc = self.tables.get_mut(id)?;
            if flags >> 31 != 0 {
                arc.reverse = id & 1 != 0;
                for i in 1..=10 {
                    let value = data.number()?;
                    if value < arc.metres[i - 1] || value > 50000. {
                        return None;
                    }
                    arc.metres[i] = value;
                }
            }
            if arc.metres[10] <= 0.1 {
                return None;
            }
            let start = self.current.len();
            let old = h.spans[id];
            let reused = if h.seq != 0 && old.seq == h.seq {
                old.n.min(n)
            } else {
                0
            };
            if reused > 0 {
                self.current
                    .extend_from_slice(&h.previous[old.start..old.start + reused]);
            }
            self.current.resize(start + n, [0; 3]);
            let mut prior = None;
            let mut filled = reused;
            for _ in 0..edits {
                let tag = data.next()?;
                let i = (tag & 65535) as usize;
                let mask = tag >> 16;
                if !(1..=7).contains(&mask) || i >= n || prior.is_some_and(|j| j >= i) {
                    return None;
                }
                prior = Some(i);
                if i >= reused {
                    if i != filled || mask != 7 {
                        return None;
                    }
                    filled += 1;
                }
                for j in 0usize..3 {
                    if mask & (1 << j) != 0 {
                        self.current[start + i][j] = data.next()?;
                    }
                }
            }
            if filled != n {
                return None;
            }
            h.spans[id] = Span { seq, start, n };
            let part = usize::from(cars >= 4096 && start >= cars / 2);
            self.pair[part].roads.push(Road {
                arc: *arc,
                lanes,
                bounds,
                length,
                n,
            });
        }
        if !data.0.is_empty() || self.current.len() != cars {
            return None;
        }
        let [mut a, mut b] = std::mem::take(&mut self.pair);
        let cut = a.roads.iter().map(|r| r.n).sum::<usize>();
        a.rows.extend_from_slice(&self.current[..cut]);
        b.rows.extend_from_slice(&self.current[cut..]);
        stamp(m, 12);
        let mut parallel = false;
        if !b.rows.is_empty()
            && let Some(peer) = &mut self.peer
        {
            match peer.pair(b, Duration::from_millis(2), || a.solve()) {
                Ok(Some(((), part))) => {
                    b = part;
                    parallel = true;
                }
                Ok(None) => return None,
                Err(part) => b = part,
            }
        }
        if !parallel {
            a.solve();
            b.solve();
        }
        if !a.valid || !b.valid {
            return None;
        }
        m[9].store(u32::from(parallel), Relaxed);
        for (dst, &v) in m[16 + INPUT..]
            .iter()
            .zip(a.results.iter().chain(&b.results).flatten())
        {
            dst.store(v, Relaxed);
        }
        // Sum of elapsed durations on the two workers, not owner wait.
        for i in 0..4 {
            let ticks = a.stages[i] + b.stages[i];
            m[WORDS - 8 + 2 * i].store(ticks as u32, Relaxed);
            m[WORDS - 7 + 2 * i].store((ticks >> 32) as u32, Relaxed);
        }
        self.pair = [a, b];
        let h = &mut self.handlers[slot];
        h.seq = seq;
        h.step = [ftz, dt.to_bits()];
        std::mem::swap(&mut h.previous, &mut self.current);
        Some(())
    }
}

// EA 71DB4A..71DB9F. Keep separate single-precision multiply/add and
// strict comparisons (including ties and signed zeros) as in the owner.
fn integrate(speed: f32, target: f32, accel: f32, brake: f32, dt: f32) -> Option<f32> {
    if ![speed, target, accel, brake]
        .iter()
        .all(|x| (0.0..=500.).contains(x))
    {
        return None;
    }
    Some(if speed > target {
        let next = speed - brake;
        if target > next { target } else { next }
    } else if speed < target {
        let next = accel * dt + speed;
        if next > target { target } else { next }
    } else {
        speed
    })
}

// Match the retail operation order, including the first reverse interval.
// Caller rechecks the actual, rounded post-acceleration distance before reuse.
fn position(arc: &ArcTable, t: f32) -> f32 {
    let end = arc.metres[10];
    if t == 1. {
        return if arc.reverse { 0. } else { end };
    }
    let i = (t * 10.) as usize;
    let f = (t - i as f32 * 0.1) * 10.;
    let a = arc.metres[i];
    let b = arc.metres[i + 1];
    if !arc.reverse {
        (b - a) * f + a
    } else if i == 0 {
        end - b * f
    } else {
        (b - a) * (1. - f) + (end - b)
    }
}
impl Jobs {
    fn solve(&mut self) {
        let Some(_fp) = MxcsrScope::enter(self.ftz) else {
            return;
        };
        self.results.clear();
        if self.rows.is_empty() {
            self.stages = [0; 4];
            self.valid = true;
            return;
        }
        let start = clock();
        let mut at = 0;
        for road in &self.roads {
            let rows = &self.rows[at..at + road.n];
            for &[p, s, _] in rows {
                let t = f32::from_bits(p);
                let speed = f32::from_bits(s);
                if !(0.0..=1.).contains(&t) || !(0.0..=500.).contains(&speed) {
                    return;
                }
                let d = position(&road.arc, t);
                let next = d + speed * self.dt;
                if !d.is_finite() || d < 0. || !next.is_finite() {
                    return;
                }
                let (u, over) = road.arc.advance(next);
                self.results.push([
                    d.to_bits(),
                    next.to_bits(),
                    u.to_bits(),
                    over.to_bits(),
                    NONE,
                    0,
                    NONE,
                    NONE,
                ]);
            }

            at += road.n;
        }
        let moved = clock();
        self.neighbours.resize(at, [[NONE; 4]; 2]);
        at = 0;
        for road in &self.roads {
            let rows = &self.rows[at..at + road.n];
            let scratch = &mut self.neighbours[at..at + road.n];
            let mut rear = [NONE; 4];
            for i in (0..road.n).rev() {
                let pair = rows[i][2];
                let lane = (pair & 255) as usize;
                let other = (pair >> 8) as usize;
                if lane >= road.lanes || other >= road.lanes {
                    return;
                }
                scratch[i][1] = rear;
                rear[lane] = i as u32;
                rear[other] = i as u32;
            }

            let mut front = [NONE; 4];
            for (i, row) in rows.iter().enumerate() {
                let lane = (row[2] & 255) as usize;
                let other = (row[2] >> 8) as usize;
                scratch[i][0] = front;
                self.results[at + i][6] = front[lane];
                self.results[at + i][7] = scratch[i][1][lane];
                front[lane] = i as u32;
                front[other] = i as u32;
            }
            at += road.n;
        }
        let indexed = clock();
        at = 0;
        for road in &self.roads {
            let out = &mut self.results[at..at + road.n];
            for (i, [ahead, back]) in self.neighbours[at..at + road.n].iter().enumerate() {
                let mut blocked = 0;
                // Conservative longitudinal sweep. Junction priority, route
                // obligations and changes to the local list stay owner-side.
                let close = |a: usize, b: usize| {
                    (0..2).any(|k| f32::from_bits(out[a][k]) - f32::from_bits(out[b][k]) < 8.)
                };
                for (j, &front) in ahead[..road.lanes].iter().enumerate() {
                    let rear = back[j];
                    if (front != NONE && close(front as usize, i))
                        || (rear != NONE && close(i, rear as usize))
                    {
                        blocked |= 1 << j;
                    }
                }

                out[i][5] = blocked;
            }
            at += road.n;
        }
        let checked = clock();
        at = 0;
        for road in &self.roads {
            let rows = &self.rows[at..at + road.n];
            for (i, &[p, _, pair]) in rows.iter().enumerate() {
                let ahead = &self.neighbours[at + i][0];
                let lane = (pair & 255) as usize;
                let mut target = NONE;
                if road.lanes == 3 && ahead[lane] != NONE {
                    let gap = |j: usize| {
                        let t = if ahead[j] == NONE {
                            road.bounds[j]
                        } else {
                            f32::from_bits(rows[ahead[j] as usize][0])
                        };
                        (f32::from_bits(p) - t).abs() * road.length
                    };
                    let own = gap(lane);
                    if own < 85. {
                        let mut best = own + 12.;
                        for j in 0usize..3 {
                            if j.abs_diff(lane) == 1 && gap(j) > best {
                                best = gap(j);
                                target = j as u32;
                            }
                        }
                    }
                }

                self.results[at + i][4] = target;
            }
            at += road.n;
        }
        self.stages = [
            moved - start,
            indexed - moved,
            checked - indexed,
            clock() - checked,
        ];
        self.valid = at == self.rows.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn send(
        state: &mut Resident,
        mem: &[Word],
        seq: u32,
        reset: bool,
        rows: &[u32],
        links: u32,
        cars: u32,
    ) -> bool {
        let header = [
            0,
            seq,
            7,
            0x8000,
            0.1f32.to_bits(),
            links,
            cars,
            rows.len() as u32,
            reset as u32,
        ];
        for (w, x) in mem.iter().zip(header) {
            w.store(x, Relaxed)
        }
        for (w, x) in mem[16..].iter().zip(rows) {
            w.store(*x, Relaxed)
        }
        mem[0].store(1, Release);
        assert!(state.dispatch(mem));
        let ok = mem[0].load(Acquire) == 2;
        assert!(!state.dispatch(mem));
        ok
    }
    fn link(id: u32, n: u32) -> Vec<u32> {
        let mut v = vec![id, n, 3, 0x80000000 | n, 100f32.to_bits(), 0, 0, 0];
        for i in 1..=10 {
            v.push((i as f32 * 10.).to_bits())
        }
        for i in 0..n {
            v.extend([i | (7 << 16), 0.5f32.to_bits(), 10f32.to_bits(), 0]);
        }
        v
    }
    #[test]
    fn speed_rebase_matches_limits_and_retains_the_original_delta_base() {
        assert_eq!(integrate(10., 12., 30., 0., 0.1), Some(12.));
        assert_eq!(integrate(10., 0., 0., 3., 0.1), Some(7.));
        assert_eq!(integrate(10., 9., 0., 3., 0.1), Some(9.));
        assert_eq!(integrate(10., 10., 0., 5., 0.1), Some(10.));
        assert_eq!(integrate(10., f32::NAN, 0., 0., 0.1), None);
        let mut state = Resident::default();
        let mem = mailbox();
        assert!(send(&mut state, &mem, 1, true, &link(0, 1), 1, 1));
        let correct = |state: &mut Resident, index: u32| {
            for (j, v) in [
                0,
                index,
                10f32.to_bits(),
                20f32.to_bits(),
                20f32.to_bits(),
                0,
            ]
            .into_iter()
            .enumerate()
            {
                mem[16 + j].store(v, Relaxed);
            }
            mem[7].store(6, Relaxed);
            mem[8].store(2, Relaxed);
            mem[0].store(1, Release);
            assert!(state.dispatch(&mem));
            mem[0].load(Acquire) == 2
        };
        assert!(correct(&mut state, 0));
        let at = 16 + INPUT;
        assert_eq!(mem[at].load(Relaxed), 12f32.to_bits());
        assert_eq!(mem[at + 1].load(Relaxed), 51.2f32.to_bits());
        assert!(send(
            &mut state,
            &mem,
            2,
            false,
            &[0, 1, 3, 0, 100f32.to_bits(), 0, 0, 0],
            1,
            1
        ));
        assert_eq!(mem[at + 1].load(Relaxed), 51f32.to_bits());
        assert!(!correct(&mut state, 1));
        assert!(!correct(&mut state, 0));
    }

    #[test]
    fn reject_shifted_step_or_fp_environment_before_reusing_geometry() {
        let mut state = Resident::default();
        let mem = mailbox();
        for (word, value) in [(1, 2), (2, 8), (3, 0), (4, 0.05f32.to_bits())] {
            assert!(send(&mut state, &mem, 1, true, &link(1, 1), 1, 1));
            for (j, v) in [1, 0, 10f32.to_bits(), 20f32.to_bits(), 20f32.to_bits(), 0]
                .into_iter()
                .enumerate()
            {
                mem[16 + j].store(v, Relaxed);
            }
            mem[7].store(6, Relaxed);
            mem[8].store(2, Relaxed);
            mem[word].store(value, Relaxed);
            mem[0].store(1, Release);
            assert!(state.dispatch(&mem));
            assert_eq!(mem[0].load(Acquire), 3);
            assert_eq!(state.handlers[0].seq, 0);
        }
    }

    #[test]
    fn separate_handlers_keep_independent_delta_baselines() {
        let mut state = Resident::default();
        let mem = mailbox();
        let send_slot = |state: &mut Resident,
                         slot: u32,
                         seq: u32,
                         reset: bool,
                         rows: &[u32],
                         links: u32,
                         cars: u32| {
            let header = [
                0,
                seq,
                7,
                0x8000,
                0.1f32.to_bits(),
                links,
                cars,
                rows.len() as u32,
                (reset as u32) | (slot << 8),
            ];
            for (w, x) in mem.iter().zip(header) {
                w.store(x, Relaxed)
            }
            for (w, x) in mem[16..].iter().zip(rows) {
                w.store(*x, Relaxed)
            }
            mem[0].store(1, Release);
            assert!(state.dispatch(&mem));
            mem[0].load(Acquire) == 2
        };
        // Handler 0 uploads edge 0 with 2 cars at t=0.5, speed=10.
        assert!(send_slot(&mut state, 0, 1, true, &link(0, 2), 1, 2));
        // Handler 1 uploads edge 0 with 1 car at t=0.25, speed=20 (shared geometry).
        let mut h1 = vec![0, 1, 3, 1, 100f32.to_bits(), 0, 0, 0];
        h1.extend([0 | (7 << 16), 0.25f32.to_bits(), 20f32.to_bits(), 1]);
        assert!(send_slot(&mut state, 1, 1, true, &h1, 1, 1));
        // Handler 0 sends a zero-edit delta; its baseline must be intact despite Handler 1.
        let delta_h0 = [0, 2, 3, 0, 100f32.to_bits(), 0, 0, 0];
        assert!(send_slot(&mut state, 0, 2, false, &delta_h0, 1, 2));
        let at = 16 + INPUT;
        assert_eq!(mem[at].load(Relaxed), 50f32.to_bits());
        assert_eq!(mem[at + 1].load(Relaxed), 51f32.to_bits());
        // Handler 1 sends a zero-edit delta; its baseline must also be intact.
        let delta_h1 = [0, 1, 3, 0, 100f32.to_bits(), 0, 0, 0];
        assert!(send_slot(&mut state, 1, 2, false, &delta_h1, 1, 1));
        assert_eq!(mem[at].load(Relaxed), 25f32.to_bits());
        assert_eq!(mem[at + 1].load(Relaxed), 27f32.to_bits());
    }

    fn mailbox() -> Vec<Word> {
        (0..WORDS).map(|_| Word::new(0)).collect()
    }
    #[test]
    fn delta_failure_requires_full_rebase_and_old_rows_cannot_resurface() {
        let mut state = Resident::default();
        let mem = mailbox();
        let full = link(0, 2);
        let delta = [0, 2, 3, 0, 100f32.to_bits(), 0, 0, 0];
        assert!(!send(&mut state, &mem, 1, false, &delta, 1, 2));
        assert!(send(&mut state, &mem, 1, true, &full, 1, 2));
        let at = 16 + INPUT;
        assert_eq!(mem[at].load(Relaxed), 50f32.to_bits());
        assert!(send(&mut state, &mem, 2, false, &delta, 1, 2));
        let mut patch = delta.to_vec();
        patch[3] = 1;
        patch.extend([2 << 16, 20f32.to_bits()]);
        assert!(send(&mut state, &mem, 3, false, &patch, 1, 2));
        assert_eq!(mem[at + 1].load(Relaxed), 52f32.to_bits());
        assert_eq!(mem[at + 9].load(Relaxed), 51f32.to_bits());
        patch[9] = f32::NAN.to_bits();
        assert!(!send(&mut state, &mem, 4, false, &patch, 1, 2));
        assert!(!send(&mut state, &mem, 4, false, &delta, 1, 2));
        assert!(send(&mut state, &mem, 1, true, &full, 1, 2));
        assert!(send(&mut state, &mem, 2, false, &link(1, 1), 1, 1));
        assert!(!send(&mut state, &mem, 3, false, &delta, 1, 2));
        assert!(!send(
            &mut state,
            &mem,
            1,
            true,
            &full[..full.len() - 1],
            1,
            2
        ));
    }
    #[test]
    fn dense_parallel_forward_reverse_order_and_mxcsr() {
        let mut state = Resident::default();
        let mem = mailbox();
        let rows = (0..8).flat_map(|id| link(id, 512)).collect::<Vec<_>>();
        state.prepare();
        // Under scheduler contention an expired pair is a valid rejection,
        // but its delta base must be invalidated and a rebase must succeed.
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            if send(&mut state, &mem, 1, true, &rows, 8, 4096) {
                if mem[9].load(Relaxed) == 1 {
                    break;
                }
            } else {
                assert_eq!(state.handlers[0].seq, 0);
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(mem[9].load(Relaxed), 1);
        for i in 0..8 {
            let at = 16 + INPUT + i * 512 * 8;
            let t = f32::from_bits(mem[at + 2].load(Relaxed));
            let expected = if i % 2 == 0 { 0.51 } else { 0.49 };
            assert!((t - expected).abs() < 1e-6);
            assert_eq!(mem[at + 6].load(Relaxed), NONE);
            assert_eq!(mem[at + 7].load(Relaxed), 1);
        }
    }
}

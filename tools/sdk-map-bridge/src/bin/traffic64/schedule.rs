//! EA45. Consume existing phase snapshots on the normal work event.
//! No timer, game pointers or synchronous round trip. Only optional work.
use std::sync::atomic::{
    AtomicU32,
    Ordering::{Acquire, Relaxed, Release},
    fence,
};

#[derive(Default)]
pub(super) struct Planner {
    sequence: u32,
    epoch: (u32, u32),
    totals: [u32; 4],
    cooldown: bool,
}
impl Planner {
    pub(super) fn update(&mut self, buf: &[AtomicU32]) {
        let seq = buf[0].load(Acquire);
        if seq == self.sequence || seq & 1 != 0 || seq == 0 {
            return;
        }
        // Low words suffice for wrapping deltas between 50 ms publications.
        let read = |i: usize| buf[2 + 2 * i].load(Relaxed);
        let epoch = (read(0), read(9));
        let active = read(8) == 6;
        // Worker RefPack completions, busy primary calls, retries, productive retries.
        let now = [read(212), read(231), read(233), read(234)];
        fence(Acquire);
        if buf[0].load(Relaxed) != seq {
            return;
        }
        self.sequence = seq;
        let prev = std::mem::replace(&mut self.totals, now);
        let fresh = std::mem::replace(&mut self.epoch, epoch) != epoch;
        let delta = |i: usize| now[i].wrapping_sub(prev[i]);
        let limit = if !active || fresh {
            self.cooldown = false;
            0
        } else if delta(3) > 0 && delta(3) >= delta(2).div_ceil(2) {
            self.cooldown = false;
            6
        } else if delta(2) > 0 && delta(3) == 0 {
            // Back off after a complete miss. Require fresh supply to restart.
            self.cooldown = true;
            0
        } else if delta(0) > 0 && delta(1) > 0 {
            self.cooldown = false;
            2
        } else if delta(1) > 0 && !self.cooldown {
            1
        } else {
            0
        };
        // Bind to this publication. A late reply cannot cross a phase edge.
        buf[1].store((seq << 3) | limit, Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closed_loop() {
        let buf = [const { AtomicU32::new(0) }; 482];
        let mut plan = Planner::default();
        let tick = |p: &mut Planner, seq, phase, epoch, totals: [u32; 4]| {
            for (idx, v) in [212, 231, 233, 234].into_iter().zip(totals) {
                buf[2 + idx * 2].store(v, Relaxed);
            }
            buf[18].store(phase, Relaxed);
            buf[20].store(epoch, Relaxed);
            buf[0].store(seq, Release);
            p.update(&buf);
            buf[1].load(Acquire)
        };
        assert_eq!(tick(&mut plan, 2, 6, 1, [0; 4]), 16);
        assert_eq!(tick(&mut plan, 3, 6, 1, [1, 1, 0, 0]), 16);
        assert_eq!(tick(&mut plan, 4, 6, 1, [1, 1, 0, 0]), 34);
        assert_eq!(tick(&mut plan, 6, 6, 1, [3, 2, 2, 2]), 54);
        assert_eq!(tick(&mut plan, 8, 6, 1, [6, 4, 5, 2]), 64);
        assert_eq!(tick(&mut plan, 10, 6, 1, [6, 5, 5, 2]), 80);
        assert_eq!(tick(&mut plan, 12, 6, 1, [8, 6, 5, 2]), 98);
        assert_eq!(tick(&mut plan, 14, 4, 2, [9, 8, 6, 3]), 112);
        assert_eq!(tick(&mut plan, 16, 6, 3, [10, 9, 6, 3]), 128);
    }
}

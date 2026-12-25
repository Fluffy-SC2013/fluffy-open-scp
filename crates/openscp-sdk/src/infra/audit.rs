//! Single-owner cumulative task ledger. The consumer owns all I/O.
use std::{
    num::NonZeroUsize,
    sync::{
        Arc, OnceLock,
        mpsc::{SyncSender, sync_channel},
    },
};

/// All timings use one monotonic frequency per session, with no per-task conversion.
#[derive(Clone, Copy, Debug, Default)]
pub struct TaskTotals {
    pub completed: u64,
    pub rejected: u64,
    pub units: u64,
    pub timed: u64,
    pub wait_ticks: u64,
    pub work_ticks: u64,
    pub max_wait_ticks: u64,
    pub max_work_ticks: u64,
    pub overflow: bool,
}
impl TaskTotals {
    /// Some(0) is a valid empty result. None means rejected.
    #[inline]
    pub fn record(&mut self, result: Option<u64>, timing: Option<(u64, u64)>) {
        let mut add = |dst: &mut u64, n| match dst.checked_add(n) {
            Some(v) => *dst = v,
            None => {
                *dst = u64::MAX;
                self.overflow = true;
            }
        };
        match result {
            Some(units) => {
                add(&mut self.completed, 1);
                add(&mut self.units, units);
            }
            None => add(&mut self.rejected, 1),
        }
        if let Some((wait, work)) = timing {
            add(&mut self.timed, 1);
            add(&mut self.wait_ticks, wait);
            add(&mut self.work_ticks, work);
            self.max_wait_ticks = self.max_wait_ticks.max(wait);
            self.max_work_ticks = self.max_work_ticks.max(work);
        }
    }
}

/// Queue only cumulative snapshots. A stalled writer can cost temporal detail,
/// never the counts in a later snapshot. The last slot is reserved for shutdown.
pub struct AuditPipe<T> {
    tx: SyncSender<(u64, T)>,
    last: Arc<OnceLock<(u64, T)>>,
    skipped: u64,
}
impl<T: Send + Sync + Copy + 'static> AuditPipe<T> {
    pub fn bounded(capacity: NonZeroUsize) -> (Self, impl Iterator<Item = (u64, T)> + Send) {
        let (tx, rx) = sync_channel(capacity.get());
        let last = Arc::new(OnceLock::new());
        let reader = Arc::clone(&last);
        (
            Self {
                tx,
                last,
                skipped: 0,
            },
            rx.into_iter()
                .chain(std::iter::once_with(move || reader.get().copied()).flatten()),
        )
    }
    /// Called at a window boundary only. No waiting for consumer capacity.
    pub fn publish(&mut self, snapshot: T) {
        if self.tx.try_send((self.skipped, snapshot)).is_err() {
            self.skipped = self.skipped.saturating_add(1);
        }
    }
    pub fn finish(self, snapshot: T) {
        let _ = self.last.set((self.skipped, snapshot));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stalled_writer_and_ten_million_tasks() {
        let (mut q, reader) = AuditPipe::bounded(2.try_into().unwrap());
        let mut t = TaskTotals::default();
        let start = std::time::Instant::now();
        for i in 0..10_000_000u64 {
            t.record(
                std::hint::black_box((i % 4 != 0).then_some(5)),
                Some((2, 4)),
            );
            if i % 1000 == 999 {
                q.publish(t);
            }
        }
        eprintln!("10M mixed tasks, stalled consumer: {:?}", start.elapsed());
        q.finish(t);
        let rows: Vec<_> = reader.collect();
        assert_eq!(rows.len(), 3);
        let (lost, end) = rows[2];
        assert_eq!(lost, 9998);
        assert_eq!(
            (end.completed, end.rejected, end.units),
            (7500000, 2500000, 37500000)
        );
        assert_eq!((end.wait_ticks, end.work_ticks), (20000000, 40000000));
        assert!(!end.overflow);
    }
    #[test]
    fn overflow_and_missing_clock_are_explicit() {
        let mut t = TaskTotals::default();
        t.record(Some(u64::MAX), None);
        t.record(Some(1), Some((0, 0)));
        assert!(t.overflow);
        assert_eq!((t.timed, t.completed, t.units), (1, 2, u64::MAX));
    }
}

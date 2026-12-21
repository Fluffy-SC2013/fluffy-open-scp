//! Cooperative loading on the caller's update thread. No background worker.
use crate::CooperativeRuntime;
use std::time::{Duration, Instant};

/// State belongs to the host. A changed generation must include changes to
/// in-flight slots, even if the number of pending jobs stays the same.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LoadState {
    pub phase: u32,
    pub pending: bool,
    pub generation: u64,
}

/// Implement on the owner of the asset queue. Errors stop the update immediately.
/// The host retains its readiness checks and the original resource lifetime.
pub trait LoadQueue {
    type Error;
    fn state(&self) -> LoadState;
    fn update(&mut self, budget: Duration) -> Result<(), Self::Error>;
    fn pump(&mut self, budget: Duration) -> Result<(), Self::Error>;
    fn drain(&mut self) -> Result<(), Self::Error>;
}

/// Capability negotiated by hosts implementing the bounded load loop.
pub const LOAD_BURST: &str = "city.load.burst";
const PUMP: Duration = Duration::from_millis(250);

impl<K: Eq, V: Clone> CooperativeRuntime<K, V> {
    /// Call instead of one ordinary completion pump. Never shorten a larger budget.
    pub fn pump_load<Q: LoadQueue>(
        &mut self,
        queue: &mut Q,
        budget: Duration,
    ) -> Result<(), Q::Error> {
        let boost = self.active(LOAD_BURST) && matches!(queue.state().phase, 2 | 6);
        queue.pump(if boost { budget.max(PUMP) } else { budget })
    }

    /// Perform one graphics update, then opportunistically publish completed
    /// resources. The 160 ms deadline is checked between callbacks. It cannot
    /// preempt a callback. Never retry a partially completed update.
    pub fn update_load<Q: LoadQueue>(
        &mut self,
        queue: &mut Q,
        budget: Duration,
    ) -> Result<(), Q::Error> {
        if !self.active(LOAD_BURST) {
            return queue.update(budget);
        }
        let phase = queue.state().phase;
        if !matches!(phase, 2 | 4 | 6) {
            return queue.update(budget);
        }
        queue.update(Duration::from_millis(50))?;
        let start = Instant::now();
        let allowed = |runtime: &mut Self| {
            start.elapsed() < Duration::from_millis(160) && runtime.active(LOAD_BURST)
        };
        let mut stalled = 0;
        for _ in 0..512 {
            let state = queue.state();
            if !state.pending || state.phase != phase || !allowed(self) {
                break;
            }
            if stalled % 16 == 0 {
                queue.pump(PUMP)?;
            }
            let before = queue.state();
            if !before.pending || before.phase != phase || !allowed(self) {
                break;
            }
            queue.drain()?;
            let after = queue.state();
            if !after.pending || after.phase != phase {
                break;
            }
            if after.generation != state.generation {
                stalled = 0;
            } else {
                stalled += 1;
                if stalled >= 160 {
                    std::thread::sleep(Duration::from_millis(1));
                } else {
                    std::thread::yield_now();
                }
            }
        }
        Ok(())
    }
}

/// Native hosts supply the current loading phase and retain their ordinary
/// pump outside resource publication, including control and shutdown phases.
pub fn completion_budget_ms(phase: u32, original: u32) -> u32 {
    if matches!(phase, 2 | 6) {
        original.max(PUMP.as_millis() as u32)
    } else {
        original
    }
}

/// Bound the next native completion slice by the previous call's actual cost.
/// One call per host update. Do not extend polling (zero) or shorten a
/// caller-specified timeout. Reset history when leaving a load phase.
#[derive(Default)]
pub struct CompletionSlices {
    phase: u32,
    target: u32,
}
impl CompletionSlices {
    pub fn next(&mut self, phase: u32, original: u32) -> u32 {
        if self.phase != phase {
            self.phase = phase;
            self.target = 16;
        }
        if original == 0 || !matches!(phase, 2 | 6) {
            return original;
        }
        original.max(self.target)
    }
    pub fn finish(&mut self, elapsed: Duration) {
        if !matches!(self.phase, 2 | 6) {
            return;
        }
        let ms = elapsed.as_millis();
        self.target = if ms > 64 {
            8
        } else if ms >= self.target as u128 {
            (self.target + 8).min(48)
        } else if ms < 4 {
            16
        } else {
            self.target
        };
    }
}
#[test]
fn native_slices_preserve_poll_and_bound_backlog() {
    let mut s = CompletionSlices::default();
    assert_eq!(s.next(2, 0), 0);
    assert_eq!(s.next(2, 1), 16);
    for _ in 0..10 {
        s.finish(Duration::from_millis(50));
    }
    assert_eq!(s.next(2, 1), 48);
    s.finish(Duration::from_millis(90));
    assert_eq!(s.next(2, 1), 8);
    assert_eq!(s.next(6, 1), 16);
    assert_eq!(s.next(6, 90), 90);
    assert_eq!(s.next(3, 1), 1);
}

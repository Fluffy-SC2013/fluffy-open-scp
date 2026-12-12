//! Two immutable visual samples for one city session. Start a new timeline
//! after a load, restart or tick counter reset. All times use one monotonic clock.
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Snapshot<T> {
    pub at: Duration,
    pub tick: u64,
    pub value: T,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("visual.time_order")]
    TimeOrder,
    #[error("visual.tick_reset")]
    TickReset,
}

/// The host owns the publication mechanism. Use Arc<T> for shared scene data.
pub struct Timeline<T> {
    previous: Option<Snapshot<T>>,
    latest: Snapshot<T>,
    start: Duration,
    first_tick: u64,
}

pub struct Pair<'a, T> {
    pub previous: &'a Snapshot<T>,
    pub latest: &'a Snapshot<T>,
    pub alpha: f64,
}

impl<T> Timeline<T> {
    pub fn new(first: Snapshot<T>) -> Self {
        Self {
            start: first.at,
            first_tick: first.tick,
            previous: None,
            latest: first,
        }
    }
    /// Repeated ticks are valid while paused. Signed or wrapped counters must
    /// be normalized by the producer. Rejections preserve the prior pair.
    pub fn publish(&mut self, next: Snapshot<T>) -> Result<(), Error> {
        if next.at <= self.latest.at {
            return Err(Error::TimeOrder);
        }
        if next.tick < self.latest.tick {
            return Err(Error::TickReset);
        }
        self.previous = Some(std::mem::replace(&mut self.latest, next));
        Ok(())
    }
    /// Caller supplies presentation time, including any desired latency.
    /// Hold the nearest endpoint outside the interval. Never extrapolate.
    pub fn pair(&self, at: Duration) -> Pair<'_, T> {
        let latest = &self.latest;
        let previous = self.previous.as_ref().unwrap_or(latest);
        let alpha = if self.previous.is_none() || at >= latest.at {
            1.0
        } else {
            at.saturating_sub(previous.at).as_secs_f64() / (latest.at - previous.at).as_secs_f64()
        };
        Pair {
            previous,
            latest,
            alpha,
        }
    }
    /// Mean simulation throughput across the full observation window, including pauses.
    pub fn ticks_per_second(&self) -> Option<f64> {
        self.previous.as_ref()?;
        Some(
            (self.latest.tick - self.first_tick) as f64
                / (self.latest.at - self.start).as_secs_f64(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(ms: u64, tick: u64) -> Snapshot<()> {
        Snapshot {
            at: Duration::from_millis(ms),
            tick,
            value: (),
        }
    }
    #[test]
    fn no_extrapolation_or_reset() {
        let mut t = Timeline::new(sample(100, 9));
        assert_eq!(t.ticks_per_second(), None);
        assert_eq!(t.pair(Duration::ZERO).alpha, 1.);
        t.publish(sample(300, 11)).unwrap();
        for (ms, want) in [(0, 0.), (200, 0.5), (400, 1.)] {
            assert_eq!(t.pair(Duration::from_millis(ms)).alpha, want);
        }
        assert_eq!(t.publish(sample(300, 12)), Err(Error::TimeOrder));
        assert_eq!(t.publish(sample(400, 1)), Err(Error::TickReset));
        assert_eq!(t.ticks_per_second(), Some(10.));
        t.publish(sample(500, 11)).unwrap();
        assert_eq!(t.ticks_per_second(), Some(5.));
        assert_eq!(t.pair(Duration::ZERO).previous.tick, 11);
    }
}

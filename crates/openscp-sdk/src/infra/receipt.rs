//! Read-side accounting for cumulative receipts on one monotonic clock.
//! No polling, producer changes or allocations. Bind one instance to one
//! validated source, session and frequency, never to filesystem timestamps.

/// A cumulative sample. A missing channel stays unknown, never zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiptPoint<const N: usize> {
    pub tick: u64,
    pub counters: [Option<u64>; N],
}

/// Neighbouring receipts bounding a requested time. Equal bounds identify an
/// exact observation. Only use for monotone counters, not queue depths or gauges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiptBounds<const N: usize> {
    pub before: ReceiptPoint<N>,
    pub after: ReceiptPoint<N>,
}

/// Fold cumulative samples into the smallest observed interval containing a
/// time of interest. The two endpoints use absolute ticks on the same clock.
#[derive(Debug)]
pub struct ReceiptWindow<const N: usize> {
    target: u64,
    last: Option<ReceiptPoint<N>>,
    high: [Option<u64>; N],
    bounds: Option<ReceiptBounds<N>>,
}

impl<const N: usize> ReceiptWindow<N> {
    pub fn new(target: u64) -> Self {
        Self {
            target,
            last: None,
            high: [None; N],
            bounds: None,
        }
    }

    /// Reject clock reversals and counter resets, including after missing data.
    /// The caller must discard the report on error.
    pub fn push(&mut self, point: ReceiptPoint<N>) -> Result<(), &'static str> {
        if self.last.is_some_and(|prev| prev.tick >= point.tick) {
            return Err("non-increasing receipt clock");
        }
        for (old, new) in self.high.iter().zip(point.counters) {
            if matches!((*old,new), (Some(a),Some(b)) if a>b) {
                return Err("cumulative counter regressed");
            }
        }
        for (old, new) in self.high.iter_mut().zip(point.counters) {
            if new.is_some() {
                *old = new;
            }
        }
        if point.tick == self.target {
            self.bounds = Some(ReceiptBounds {
                before: point,
                after: point,
            });
        } else if let Some(prev) = self.last
            && prev.tick < self.target
            && self.target < point.tick
        {
            self.bounds = Some(ReceiptBounds {
                before: prev,
                after: point,
            });
        }
        self.last = Some(point);
        Ok(())
    }

    /// No extrapolation before the first sample or beyond the last sample.
    pub fn bounds(&self) -> Option<ReceiptBounds<N>> {
        self.bounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn point(tick: u64, n: Option<u64>) -> ReceiptPoint<1> {
        ReceiptPoint {
            tick,
            counters: [n],
        }
    }
    #[test]
    fn brackets_without_interpolation() {
        let mut w = ReceiptWindow::new(10);
        w.push(point(9, Some(17))).unwrap();
        assert_eq!(w.bounds(), None);
        w.push(point(11, Some(24))).unwrap();
        w.push(point(12, Some(25))).unwrap();
        let b = w.bounds().unwrap();
        assert_eq!(
            (b.before, b.after),
            (point(9, Some(17)), point(11, Some(24)))
        );
    }
    #[test]
    fn unknown_and_invalid_receipts() {
        let mut w = ReceiptWindow::new(2);
        w.push(point(1, Some(1))).unwrap();
        w.push(point(2, None)).unwrap();
        let b = w.bounds().unwrap();
        assert_eq!(b.before, point(2, None));
        assert_eq!(b.before, b.after);
        assert!(w.push(point(3, Some(0))).is_err());
        assert!(w.push(point(2, Some(4))).is_err());
    }
}

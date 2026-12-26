//! Host-reported display routes for frame diagnostics. An output adapter is
//! not necessarily the adapter rendering the scene.
pub use crate::infra::{
    AuditPipe, Evidence, MetricLog, MetricWindow, ReceiptBounds, ReceiptPoint, ReceiptWindow,
    Stage, Tandem, TaskTotals, WorkBatch, WorkCounters,
};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Output {
    /// OS source name, shared by mirrored displays.
    pub source: String,
    /// Adapter and target identifiers are scoped to the current boot.
    pub adapter: u64,
    pub target: u32,
    pub desktop: Option<[u32; 2]>,
    pub signal: Option<[u32; 2]>,
    /// Refresh numerator and denominator. Unknown is never replaced with 60.
    pub refresh: Option<[u32; 2]>,
}
impl Output {
    pub fn hz(&self) -> Option<f64> {
        let [n, d] = self.refresh?;
        if n == 0 || d == 0 {
            return None;
        }
        Some(n as f64 / d as f64)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    outputs: Vec<Output>,
    source: Option<String>,
    pub foreground: bool,
    pub minimized: bool,
}
impl Snapshot {
    pub fn new(
        mut outputs: Vec<Output>,
        source: Option<String>,
        foreground: bool,
        minimized: bool,
    ) -> Self {
        outputs.sort_unstable();
        Self {
            outputs,
            source,
            foreground,
            minimized,
        }
    }
    pub fn outputs(&self) -> &[Output] {
        &self.outputs
    }
    /// Only an unambiguous window route can supply a cadence. A mirrored
    /// source may drive several targets with unrelated refresh rates.
    pub fn window_output(&self) -> Option<&Output> {
        if self.minimized {
            return None;
        }
        let name = self.source.as_ref()?;
        let mut found = self.outputs.iter().filter(|o| &o.source == name);
        let one = found.next()?;
        found.next().is_none().then_some(one)
    }
    pub fn multiple_adapters(&self) -> bool {
        self.outputs
            .windows(2)
            .any(|p| p[0].adapter != p[1].adapter)
    }
    /// Ignore small fractional differences such as 59.94 vs 60 Hz.
    pub fn mixed_refresh(&self) -> Option<bool> {
        let mut low = f64::INFINITY;
        let mut high = 0f64;
        if self.outputs.is_empty() {
            return None;
        }
        for output in &self.outputs {
            let hz = output.hz()?;
            low = low.min(hz);
            high = high.max(hz);
        }
        Some(high - low > 0.5)
    }
}

/// Feed monotonic Present timestamps, one tracker per swap chain. Discard
/// intervals spanning a route/focus change or an invalid observation.
#[derive(Default)]
pub struct FrameTracker {
    last: Option<(Snapshot, Duration)>,
}
impl FrameTracker {
    pub fn present(&mut self, state: &Snapshot, now: Duration) -> Option<Duration> {
        if state.window_output().is_none() || !state.foreground {
            self.last = None;
            return None;
        }
        if let Some((prev, t)) = &mut self.last
            && prev == state
        {
            if now <= *t {
                self.last = None;
                return None;
            }
            let elapsed = now - *t;
            *t = now;
            return Some(elapsed);
        }
        self.last = Some((state.clone(), now));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn display(source: &str, adapter: u64, hz: u32) -> Output {
        Output {
            source: source.into(),
            adapter,
            target: 0,
            desktop: Some([1280, 720]),
            signal: Some([1920, 1080]),
            refresh: Some([hz, 1]),
        }
    }
    fn state(outputs: Vec<Output>, name: &str) -> Snapshot {
        Snapshot::new(outputs, Some(name.into()), true, false)
    }
    #[test]
    fn hybrid_does_not_use_first_adapter_or_stitch_samples() {
        let a = display("internal", 1, 165);
        let b = display("external", 2, 60);
        let both = state(vec![a.clone(), b.clone()], "internal");
        assert_eq!(both, state(vec![b.clone(), a.clone()], "internal"));
        assert!(both.multiple_adapters());
        assert_eq!(both.mixed_refresh(), Some(true));
        assert_eq!(both.window_output().unwrap().hz(), Some(165.));
        let moved = state(vec![a.clone(), b], "external");
        assert_eq!(moved.window_output().unwrap().hz(), Some(60.));
        let mut t = FrameTracker::default();
        let ms = Duration::from_millis;
        assert_eq!(t.present(&both, ms(0)), None);
        assert_eq!(t.present(&both, ms(90)), Some(ms(90)));
        assert_eq!(t.present(&moved, ms(180)), None);
        let mut single = state(vec![a], "internal");
        assert_eq!(t.present(&single, ms(200)), None);
        assert_eq!(t.present(&single, ms(225)), Some(ms(25)));
        single.foreground = false;
        assert_eq!(t.present(&single, ms(400)), None);
        single.foreground = true;
        assert_eq!(t.present(&single, ms(500)), None);
        assert_eq!(t.present(&single, ms(490)), None);
    }
    #[test]
    fn mirror_and_unknown_are_not_guessed() {
        let a = display("clone", 1, 60);
        let mut b = display("clone", 2, 60);
        b.refresh = Some([60000, 1001]);
        let mirror = state(vec![a.clone(), b.clone()], "clone");
        assert!(mirror.window_output().is_none());
        assert_eq!(mirror.mixed_refresh(), Some(false));
        b.refresh = Some([60, 0]);
        assert_eq!(state(vec![a, b], "clone").mixed_refresh(), None);
        assert!(state(vec![], "none").window_output().is_none());
    }
}

pub mod present;

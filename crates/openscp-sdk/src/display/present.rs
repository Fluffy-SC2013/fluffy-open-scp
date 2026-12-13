//! CPU wall-clock partition at the graphics API boundary. Time outside
//! Present includes simulation, drawing, scheduling and other waits.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Window {
    pub outside_ticks: u64,
    pub present_ticks: u64,
    pub max_outside_ticks: u64,
    pub max_present_ticks: u64,
    pub frames: u32,
    pub slow_frames: u32,
    pub slow_in_present: u32,
    pub slow_outside: u32,
}

impl Window {
    /// A failed call, device switch or scene switch must break the host's
    /// chain. Pass timestamps in one monotonic clock domain.
    pub fn record(&mut self, previous_end: u64, begin: u64, end: u64, hz: u64) -> bool {
        if hz == 0
            || previous_end > begin
            || begin > end
            || previous_end == end
            || end - previous_end > hz
            || self.frames == u32::MAX
        {
            return false;
        }
        let outside = begin - previous_end;
        let present = end - begin;
        let Some(a) = self.outside_ticks.checked_add(outside) else {
            return false;
        };
        let Some(b) = self.present_ticks.checked_add(present) else {
            return false;
        };
        self.outside_ticks = a;
        self.present_ticks = b;
        self.max_outside_ticks = self.max_outside_ticks.max(outside);
        self.max_present_ticks = self.max_present_ticks.max(present);
        self.frames += 1;
        let threshold = hz / 20;
        if end - previous_end > threshold {
            self.slow_frames = self.slow_frames.saturating_add(1);
            if present > threshold {
                self.slow_in_present = self.slow_in_present.saturating_add(1);
            }
            if outside > threshold {
                self.slow_outside = self.slow_outside.saturating_add(1);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partition() {
        let mut w = Window::default();
        for (a, b, c) in [(0, 45, 50), (50, 60, 120), (120, 180, 181), (181, 210, 240)] {
            assert!(w.record(a, b, c, 1000));
        }
        assert_eq!((w.frames, w.outside_ticks, w.present_ticks), (4, 144, 96));
        assert_eq!(
            (w.slow_frames, w.slow_in_present, w.slow_outside),
            (3, 1, 1)
        );
        assert_eq!((w.max_present_ticks, w.max_outside_ticks), (60, 60));
    }
    #[test]
    fn reject_discontinuity() {
        let mut w = Window::default();
        for (a, b, c, hz) in [
            (3, 2, 4, 10),
            (1, 3, 2, 10),
            (1, 2, 3, 0),
            (1, 2, 12, 10),
            (0, 0, 0, 10),
        ] {
            assert!(!w.record(a, b, c, hz));
            assert_eq!(w, Window::default());
        }
    }
}

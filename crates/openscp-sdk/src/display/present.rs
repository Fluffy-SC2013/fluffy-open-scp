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

/// Optional per-window attribution. CPU samples use kernel + user time in
/// 100 ns units. Compare aggregates only, since thread accounting is coarse.
#[derive(Clone, Copy, Default, Debug)]
#[repr(C)]
pub struct Breakdown {
    pub before_scene: u64,
    pub after_scene: u64,
    pub outside_cpu_100ns: u64,
    pub cpu_wall_ticks: u64,
    pub scene_samples: u32,
    pub cpu_samples: u32,
}

impl Breakdown {
    /// Only use adjacent successful Presents on the same thread and device.
    /// Missing scene markers and CPU counters are independent.
    pub fn record(
        &mut self,
        previous: u64,
        begin: u64,
        scene: Option<u64>,
        cpu: Option<(u64, u64)>,
    ) {
        if previous > begin {
            return;
        }
        if let Some(at) = scene.filter(|v| (previous..=begin).contains(v)) {
            self.before_scene = self.before_scene.saturating_add(at - previous);
            self.after_scene = self.after_scene.saturating_add(begin - at);
            self.scene_samples = self.scene_samples.saturating_add(1);
        }
        if let Some((a, b)) = cpu.filter(|(a, b)| b >= a) {
            self.outside_cpu_100ns = self.outside_cpu_100ns.saturating_add(b - a);
            self.cpu_wall_ticks = self.cpu_wall_ticks.saturating_add(begin - previous);
            self.cpu_samples = self.cpu_samples.saturating_add(1);
        }
    }
}

#[test]
fn independent_coverage_and_counter_reset() {
    let mut w = Breakdown::default();
    w.record(10, 40, Some(19), Some((50, 60)));
    w.record(40, 50, None, Some((60, 60)));
    w.record(50, 80, Some(70), Some((60, 10)));
    w.record(80, 90, Some(10), None);
    w.record(90, 85, Some(90), Some((10, 30)));
    assert_eq!(
        (w.scene_samples, w.before_scene, w.after_scene),
        (2, 29, 31)
    );
    assert_eq!(
        (w.cpu_samples, w.outside_cpu_100ns, w.cpu_wall_ticks),
        (2, 10, 40)
    );
}

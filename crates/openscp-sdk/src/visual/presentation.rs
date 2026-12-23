//! Optional presentation work for a retained scene. The host owns object
//! lifetimes and supplies classification. Never defer simulation or deletion.
use super::playback::{Frame, Instance};
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub enum Layer {
    Pedestrian,
    Vehicle,
    Light,
    Swarm,
}

/// One clock per scene. Pass elapsed simulation time, frozen during pause.
/// A late frame samples the latest pose once and preserves the original phase.
pub struct Clocks {
    period: [Duration; 4],
    previous: Option<Duration>,
}
impl Clocks {
    /// Periods follow Layer order. Zero samples every advancing frame.
    pub fn new(period: [Duration; 4]) -> Self {
        Self {
            period,
            previous: None,
        }
    }

    /// Update retained poses only. Return true from force for newly visible,
    /// replaced or selected instances. Camera sampling is independent.
    pub fn update(
        &mut self,
        at: Duration,
        frame: &Frame,
        mut classify: impl FnMut(&Instance) -> Layer,
        mut force: impl FnMut(&Instance) -> bool,
        update: impl FnMut(Instance),
    ) -> [usize; 4] {
        let mut counts = [0; 4];
        if self.previous.is_some_and(|t| t > at) {
            return counts;
        }
        let due = self.period.map(|period| {
            self.previous.is_none_or(|t| {
                t < at
                    && (period.is_zero()
                        || t.as_nanos() / period.as_nanos() != at.as_nanos() / period.as_nanos())
            })
        });
        frame.visit_if(
            |item| {
                let i = classify(item) as usize;
                if !due[i] && !force(item) {
                    return false;
                }
                counts[i] += 1;
                true
            },
            update,
        );
        self.previous = Some(at);
        counts
    }
}

/// Thresholds use projected pixel area and world distance. Configure per
/// pass and viewport. Keep separate state per instance generation or tile.
#[derive(Clone, Copy)]
pub struct Limits {
    pub near: f32,
    pub far: f32,
    pub enter_area: f32,
    pub exit_area: f32,
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Detail {
    pub coarse: bool,
    pub skip_ao: bool,
    pub skip_outline: bool,
}
impl Limits {
    /// Coarser geometry must be available and material-compatible. Never
    /// discard the base draw. An unknown outline count is potentially visible.
    pub fn plan(
        self,
        previous: Detail,
        distance: f32,
        area: f32,
        selected: bool,
        compatible_lod: bool,
        outline_indices: Option<u32>,
    ) -> Detail {
        if selected
            || ![
                self.near,
                self.far,
                self.enter_area,
                self.exit_area,
                distance,
                area,
            ]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.)
            || self.near >= self.far
            || self.enter_area >= self.exit_area
            || distance <= self.near
        {
            return Detail::default();
        }
        let tiny = if previous.skip_ao {
            area < self.exit_area
        } else {
            distance >= self.far && area <= self.enter_area
        };
        Detail {
            coarse: tiny && compatible_lod,
            skip_ao: tiny,
            skip_outline: outline_indices == Some(0),
        }
    }
}

#[test]
fn presentation_zoom() {
    let limits = Limits {
        near: 50.,
        far: 80.,
        enter_area: 4.,
        exit_area: 9.,
    };
    for width in [2048, 8192] {
        let mut state = Detail::default();
        let mut skipped = 0;
        for (distance, area) in [
            (100., 3.),
            (79., 5.),
            (81., 4.),
            (90., 9.),
            (60., 2.),
            (40., 1.),
        ] {
            state = limits.plan(state, distance, area, false, true, Some(0));
            skipped += usize::from(state.skip_ao);
            assert_eq!(state.coarse, state.skip_ao);
        }
        assert_eq!(skipped, 3);
        assert_eq!(state, Detail::default());
        // Synthetic 16 m tiles viewed from the centre of a 2/8 km region.
        let mut tiles = vec![Detail::default(); width / 16];
        let mut submitted = Vec::new();
        for focal in [100., 300., 100.] {
            let mut ao = 0;
            for (i, tile) in tiles.iter_mut().enumerate() {
                let distance = (16. * i as f32 - width as f32 / 2.).hypot(20.);
                let area = (16. * focal / distance).powi(2);
                let selected = i % 8 == 0;
                *tile = limits.plan(*tile, distance, area, selected, false, None);
                assert!(!tile.coarse && !tile.skip_outline);
                if selected || distance <= limits.near {
                    assert_eq!(*tile, Detail::default());
                }
                ao += usize::from(!tile.skip_ao);
            }
            submitted.push(ao);
        }
        assert!(submitted[0] < submitted[1] && submitted[0] == submitted[2]);
        println!("{width} m AO submissions: {submitted:?} of {}", tiles.len());
        assert_eq!(
            limits.plan(state, 100., f32::NAN, false, true, Some(0)),
            Detail::default()
        );
    }
}

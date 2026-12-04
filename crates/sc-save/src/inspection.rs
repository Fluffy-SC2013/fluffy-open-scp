//! Derived read-only observations. Resource totals are raw grid units, not tonnes.
use crate::{Error, Snapshot};
use serde::Serialize;

/// Retail day period 12952639, as already captured and checked by the runtime
/// log analyzer. Values preserve the engine's single-precision configuration.
/// Custom scripts can supply their own inverse length and phase to DayClock.
pub const RETAIL_DAY_CLOCK: DayClock = DayClock {
    inverse_length: (1.0_f32 / 1440.0_f32) as f64,
    phase: (7.0_f32 / 24.0_f32) as f64,
};

#[derive(Debug, Clone, Copy)]
pub struct DayClock {
    pub inverse_length: f64,
    pub phase: f64,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct GameClock {
    pub seconds: f64,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl DayClock {
    /// Existing analyze_school_timed_watch contract:
    /// `fraction = (tick * inverseLengths[day] + phases[day]) mod 1`.
    /// Day fraction to seconds matches BridgeTime and asset_watch::day_clock.
    pub fn at_tick(self, tick: u32) -> Result<GameClock, Error> {
        if !self.inverse_length.is_finite() || self.inverse_length <= 0.0 || !self.phase.is_finite()
        {
            return Err(Error::Invalid("invalid day clock configuration"));
        }
        let cycles = f64::from(tick) * self.inverse_length + self.phase;
        if !cycles.is_finite() {
            return Err(Error::Invalid("day clock range"));
        }
        let seconds = cycles.rem_euclid(1.0) * 86_400.0;
        // Nearest second, like the existing offline log analyzer; do not
        // truncate 07:58:59.999 to 07:58 when presenting minute boundaries.
        let total = seconds.round() as u32 % 86_400;
        Ok(GameClock {
            seconds,
            hour: total / 3600,
            minute: total / 60 % 60,
            second: total % 60,
        })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ResourceGrid {
    pub map_id: u32,
    pub kind: &'static str,
    pub side: usize,
    pub cells: usize,
    pub positive_cells: usize,
    pub negative_cells: usize,
    pub minimum: i32,
    pub maximum: i32,
    pub signed_total: i64,
    pub positive_total: u64,
}
impl Snapshot<'_> {
    /// Known resource maps in this selected snapshot only. Missing layers are
    /// omitted, never represented as empty deposits. Use maps for exact cells.
    pub fn resource_grids(&self) -> Vec<ResourceGrid> {
        self.maps
            .iter()
            .filter_map(|map| {
                let kind = match map.id {
                    0xD779C976 => "coal",
                    0xD74AF22B => "rawOre",
                    0x76D10FF2 => "crudeOil",
                    0x0F92DC56 => "water",
                    0xF69DF1C6 => "groundPollution",
                    0x1D716F2E => "radiation",
                    _ => return None,
                };
                let mut result = ResourceGrid {
                    map_id: map.id,
                    kind,
                    side: map.side,
                    cells: map.values().len(),
                    positive_cells: 0,
                    negative_cells: 0,
                    minimum: i32::MAX,
                    maximum: i32::MIN,
                    signed_total: 0,
                    positive_total: 0,
                };
                for value in map.values() {
                    result.minimum = result.minimum.min(value);
                    result.maximum = result.maximum.max(value);
                    result.signed_total += i64::from(value);
                    result.positive_total += u64::try_from(value).unwrap_or(0);
                    result.positive_cells += usize::from(value > 0);
                    result.negative_cells += usize::from(value < 0);
                }
                Some(result)
            })
            .collect()
    }
}

/// Clock values resolved by the caller from the matching game/scripts properties:
/// 07E0AC04 tick rate, 083950BC period IDs, 083950BD lengths, 083950BE phases.
/// No default is assumed for arbitrary installations or script versions.
#[derive(Debug, Clone, Copy)]
pub struct ClockPeriod {
    pub ticks_per_second: f64,
    pub period_seconds: f64,
    pub phase: f64,
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct SimulationTime {
    /// Simulated seconds since tick zero, not real play duration.
    pub elapsed_seconds: f64,
    /// Whole cycles since tick zero, excluding initial phase.
    pub elapsed_periods: u64,
    pub fraction_of_period: f64,
}
impl ClockPeriod {
    pub fn at_tick(self, ticks: u32) -> Result<SimulationTime, Error> {
        if !self.ticks_per_second.is_finite()
            || self.ticks_per_second <= 0.0
            || !self.period_seconds.is_finite()
            || self.period_seconds <= 0.0
            || !self.phase.is_finite()
        {
            return Err(Error::Invalid("invalid clock configuration"));
        }
        let elapsed_seconds = f64::from(ticks) / self.ticks_per_second;
        let cycles = elapsed_seconds / self.period_seconds;
        if !elapsed_seconds.is_finite() || !cycles.is_finite() || cycles >= u64::MAX as f64 {
            return Err(Error::Invalid("clock range"));
        }
        Ok(SimulationTime {
            elapsed_seconds,
            elapsed_periods: cycles.floor() as u64,
            fraction_of_period: (cycles + self.phase.rem_euclid(1.0)).rem_euclid(1.0),
        })
    }
}

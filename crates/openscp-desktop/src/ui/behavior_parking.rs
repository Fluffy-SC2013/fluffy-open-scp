//! Auto ground uses a metre grid. Only the solver knows which white lines
//! delimit bays and which belong to the paving. Never park on a driveway.
use super::{DVec2, Ground, PI, ParkingRow, Placement};
use crate::ui::shell::studio_tools::raster::plan::is_asphalt;
use serde_json::Value;

pub(super) struct Layout {
    grid: [usize; 2],
    rows: Option<Vec<ParkingRow>>,
}

impl Layout {
    pub fn read(settings: &Value, size: [f64; 2]) -> Option<Self> {
        let grid = size.map(|v| v.round() as usize);
        if !settings.is_object() || grid.iter().any(|n| !(1..=512).contains(n)) {
            return None;
        }
        // Older drawings lack row data. A padded or resized drawing can also
        // carry stale grid coordinates. Recover these from the selectors.
        let rows = settings["parkingRows"]
            .as_array()
            .filter(|rows| {
                rows.len() <= 20.max(2 * (grid[0].max(grid[1]) / 12 + 1))
                    && settings["parkingGrid"] == serde_json::json!(grid)
            })
            .and_then(|_| {
                serde_json::from_value::<Vec<ParkingRow>>(settings["parkingRows"].clone()).ok()
            })
            .filter(|rows| {
                rows.iter().all(|row| {
                    row.direction < 4
                        && (1..=170).contains(&row.count)
                        && row.origin.iter().zip(grid).all(|(&v, n)| v < n)
                })
            });
        Some(Self { grid, rows })
    }

    pub fn parking(&self, m: &Ground) -> Vec<Placement> {
        let mut out = Vec::new();
        if !m.patterns.iter().copied().any(is_asphalt) || !m.patterns.contains(&9) {
            return out;
        }
        // A coarse drawing can have more than one matching grid origin
        // for the same pair of stripes. Claim the entire bay exactly once.
        let [cols, rows] = self.grid;
        let mut used = vec![false; cols * rows];
        let mut add = |x, y, direction: usize| {
            let [dx, dy] = if direction % 2 == 1 { [6, 3] } else { [3, 6] };
            if x + dx > cols || y + dy > rows || used[y * cols + x] {
                return;
            }
            let spans = (y..y + dy).map(|j| j * cols + x..j * cols + x + dx);
            if let Some(bay) = self.bay(m, [x, y], [dx, dy], direction)
                && !spans.clone().any(|span| used[span].contains(&true))
            {
                for span in spans {
                    used[span].fill(true);
                }
                out.push(bay);
            }
        };
        if let Some(rows) = &self.rows {
            for row in rows {
                let [mut x, mut y] = row.origin;
                for _ in 0..row.count {
                    add(x, y, row.direction);
                    if row.direction % 2 == 0 {
                        x += 3
                    } else {
                        y += 3
                    }
                }
            }
        } else {
            for y in 0..self.grid[1] {
                for x in 0..self.grid[0] {
                    for direction in 0..4 {
                        add(x, y, direction);
                    }
                }
            }
        }
        out
    }

    fn bay(
        &self,
        m: &Ground,
        [x, y]: [usize; 2],
        [dx, dy]: [usize; 2],
        direction: usize,
    ) -> Option<Placement> {
        let vertical = direction % 2 == 1;
        let [cols, rows] = self.grid;
        let center = DVec2::new(x as f64 + dx as f64 / 2., y as f64 + dy as f64 / 2.);
        let (u, v, across, along, width, height) = if vertical {
            (y, x, rows, cols, m.h, m.w)
        } else {
            (x, y, cols, rows, m.w, m.h)
        };
        let at = |u: usize, v: usize| if vertical { u * m.w + v } else { v * m.w + u };
        // A half-pixel tie can belong to either adjacent cell after a
        // rotation. Only check pixel centres strictly inside the bay.
        let bounds = |start, length, pixels, cells| {
            let lo = (2 * start * pixels + cells) / (2 * cells);
            let hi = (2 * (start + length) * pixels + cells - 1) / (2 * cells);
            (lo, hi)
        };
        let (left, right) = bounds(u, 3, width, across);
        let (bottom, top) = bounds(v, 6, height, along);
        let mid_u = (2 * u + 3) * width / (2 * across);
        let mid_v = (v + 3) * height / along;
        let curb = if direction < 2 {
            bottom
        } else {
            top.saturating_sub(1)
        };
        let line = |a, b| a < width && b < height && m.tile(at(a, b)) == 9;
        // At a tie a single-pixel line can be clipped to the outside of
        // the bank. Only a recorded row can disambiguate a missing edge.
        let tie = |edge, pixels, cells| self.rows.is_some() && 2 * (edge * pixels % cells) == cells;
        let divider = |a: usize| (a.saturating_sub(2)..=a + 1).any(|i| line(i, mid_v));
        let edge = if direction < 2 { v } else { v + 6 };
        if !(line(mid_u, curb) || tie(edge, height, along))
            || !(divider(left) || tie(u, width, across))
            || !(divider(right) || tie(u + 3, width, across))
        {
            return None;
        }
        // Check the live drawing and model too. A painted-over or obstructed
        // space must not survive just because its row is still in the metadata.
        let pitch = width as f64 / across as f64;
        let depth = height as f64 / along as f64;
        let margin = (0.15 * pitch).round().max(1.) as usize + 1;
        let back = (0.2 * depth).ceil() as usize;
        let (lo, hi) = if direction < 2 {
            (bottom + back, top)
        } else {
            (bottom, top.saturating_sub(back))
        };
        if !is_asphalt(m.tile(at(mid_u, mid_v))) && (self.rows.is_none() || pitch >= 2.) {
            return None;
        }
        let mut asphalt = false;
        for b in lo..hi {
            for a in left..right {
                let i = at(a, b);
                let tile = m.tile(i);
                asphalt |= is_asphalt(tile);
                if m.mask[i]
                    || (!is_asphalt(tile)
                        && (tile != 9 || (a >= left + margin && a + margin < right)))
                {
                    return None;
                }
            }
        }
        asphalt.then_some(Placement {
            p: m.center + (center / DVec2::new(cols as f64, rows as f64) - 0.5) * m.size,
            angle: direction as f64 * PI / 2.,
            resource: 0,
            scale: None,
        })
    }
}

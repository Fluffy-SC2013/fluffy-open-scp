//! Ornaments use the solver's street-relative metres. The grid reserves
//! clear space, then curves and inlays are sampled at the authored resolution.
use super::{Input, Prefix, Site, frame::Frame};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driveway {
    Auto,
    Left,
    Center,
    Right,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tuning {
    pub driveway: Driveway,
    pub court: Option<usize>,
    pub paving: Option<usize>,
    pub court_percent: u32,
    pub spacing_percent: u32,
    pub clearance: u32,
}
impl Default for Tuning {
    fn default() -> Self {
        Self {
            driveway: Driveway::Auto,
            court: None,
            paving: None,
            court_percent: 100,
            spacing_percent: 100,
            clearance: 1,
        }
    }
}
impl From<Driveway> for Tuning {
    fn from(driveway: Driveway) -> Self {
        Self {
            driveway,
            ..Self::default()
        }
    }
}

// Independent deterministic draws. Adding a new planting detail never
// advances a shared random stream or changes the other layout choices.
fn draw(seed: usize, stream: u32) -> u32 {
    let state = (seed as u32).wrapping_add(stream.wrapping_mul(0x9e3779b9));
    let state = state.wrapping_mul(747796405).wrapping_add(2891336453);
    let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277803737);
    word ^ (word >> 22)
}

impl Driveway {
    pub(super) fn resolve(self, seed: usize) -> Self {
        match self {
            Self::Auto => [Self::Left, Self::Right, Self::Center][seed % 3],
            other => other,
        }
    }
    pub(super) fn offset(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
    pub(super) fn gate(self, x: usize, width: usize) -> usize {
        x + match self {
            Self::Left => 0,
            Self::Right => width - 6,
            _ => (width - 6) / 2,
        }
    }
}

impl Site {
    // Replace only the last nine metres of a proven route. Both the turn
    // and the exit stay six metres wide and must clear the entire footprint.
    pub(super) fn turn_in(&mut self, from: usize, gate: usize) -> bool {
        let (x, y) = (from.min(gate), self.height - 9);
        let width = from.abs_diff(gate) + 6;
        let clear = |u: usize, v: usize, w: usize| {
            let i = v * self.width + u;
            (i..i + w).all(|k| !self.reserved[k] && matches!(self.land[k], 0 | 4))
        };
        if from == gate
            || width > 18
            || !(y..y + 6).all(|v| clear(x, v, width))
            || !(y + 6..self.height).all(|v| clear(gate, v, 6))
        {
            return false;
        }
        self.paint(x, y, width, 6, 4);
        self.paint(gate, y + 6, 6, 3, 4);
        true
    }
}

#[derive(Clone, Copy)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}
impl Rect {
    fn centered(self, w: usize, h: usize) -> Self {
        Self {
            x: self.x + (self.w - w) / 2,
            y: self.y + (self.h - h) / 2,
            w,
            h,
        }
    }
}

#[derive(Clone, Copy)]
enum Area {
    Recess,
    Open,
    Forecourt,
    Strip,
}

// Largest clear panel, with ties biased towards the entrance for paving.
// The histogram includes only complete cells, even at a diagonal facade.
fn panel(site: &Site, area: Area, frame: Option<Frame>) -> Option<Rect> {
    let [w, h] = frame.map_or([site.width, site.height], |f| f.size);
    let eligible = |i: usize| {
        let (x, y) = (i % site.width, i / site.width);
        if site.land[i] != 0 {
            return false;
        }
        if matches!(area, Area::Forecourt) {
            return !site.reserved[i] || site.walk[i] == 3;
        }
        x > 0
            && y > 0
            && x + 1 < site.width
            && y + 2 < site.height
            && !site.reserved[i]
            && site.dist[i] >= 3.
            && match area {
                Area::Recess => site.recess[i],
                Area::Strip => site.dist[i] <= 13.,
                _ => true,
            }
    };
    let blocked = frame.map(|_| Prefix::new(site.width, site.height, |i| !eligible(i)));
    let mut heights = vec![0; w + 1];
    let mut stack = Vec::<usize>::new();
    let mut best = None;
    let mut score = (0., 0);
    for y in 0..h {
        stack.clear();
        for x in 0..=w {
            heights[x] = if x < w
                && match (frame, &blocked) {
                    (Some(f), Some(mask)) => f.clear(mask, site, x, y),
                    _ => eligible(y * w + x),
                } {
                heights[x] + 1
            } else {
                0
            };
            while stack.last().is_some_and(|&j| heights[j] > heights[x]) {
                let height = heights[stack.pop().unwrap()];
                let left = stack.last().map_or(0, |&k| k + 1);
                let width = x - left;
                let short = width.min(height);
                let long = width.max(height);
                let rank = if matches!(area, Area::Strip) {
                    if short < 3 || long < 9 {
                        continue;
                    }
                    (short.min(6) * long) as f64
                } else if !matches!(area, Area::Forecourt) {
                    if short < 5 {
                        continue;
                    }
                    (short.min(30) * long.min(2 * short).min(48)) as f64
                } else {
                    if short < 3 || long < 7 {
                        continue;
                    }
                    let entry = site.axis >= left as f64 && site.axis <= x as f64;
                    (short.min(14) * long.min(36)) as f64
                        * if entry { 1.7 } else { 1. }
                        * (0.5 + (y + 1) as f64 / h as f64)
                };
                let rank = (rank, width * height);
                if rank > score {
                    score = rank;
                    best = Some(Rect {
                        x: left,
                        y: y + 1 - height,
                        w: width,
                        h: height,
                    });
                }
            }
            stack.push(x);
        }
    }
    best
}

const STONE: u8 = 0;
const GREEN: u8 = 2;
const WATER: u8 = 5;
const TRIM: u8 = 6;

enum Motif {
    Court { pool: bool },
    Bed,
    Paving,
}
struct Patch {
    rect: Rect,
    motif: Motif,
    frame: Option<Frame>,
}

pub(super) struct Design {
    patches: Vec<Patch>,
    scale: [f64; 2],
    frame: Option<Frame>,
    court_style: usize,
    paving: usize,
    spacing: f64,
    court_scale: f64,
    strip_length: f64,
    flip_corners: bool,
    pub(super) bed_side: usize,
    pool: bool,
    line: f64,
}
impl Design {
    pub(super) fn new(
        input: Input,
        grid: [usize; 2],
        size: [usize; 2],
        frame: Option<Frame>,
        tuning: Tuning,
    ) -> Self {
        // The caller passes the dimensions after rotating into street space.
        let scale = std::array::from_fn(|i| grid[i] as f64 / size[i] as f64);
        let seed = input.seed;
        let court_style = tuning.court.unwrap_or(seed % 4);
        let unit = |stream| draw(seed, stream) as f64 / u32::MAX as f64;
        Self {
            patches: vec![],
            scale,
            frame,
            court_style,
            paving: tuning.paving.unwrap_or((seed ^ (seed >> 3)) % 4),
            spacing: (0.8 + 0.4 * unit(2)) * tuning.spacing_percent.clamp(50, 200) as f64 / 100.,
            court_scale: (0.90 + 0.1 * unit(3)) * tuning.court_percent.clamp(50, 100) as f64 / 100.,
            strip_length: 12. + unit(4) * 10.,
            flip_corners: draw(seed, 5) % 2 == 1,
            bed_side: draw(seed, 6) as usize % 4,
            pool: court_style % 2 == 1 && (input.parking == 0 || matches!(input.base, 8 | 12..=15)),
            line: (scale[0].max(scale[1]) * 0.9).clamp(0.23, 0.8),
        }
    }

    fn place(&mut self, site: &mut Site, rect: Rect, motif: Motif, frame: Option<Frame>) -> usize {
        // Grid codes 0..=5 are the original solver's cells. Each additional
        // code owns a disjoint patch and is resolved before channel packing.
        let code = 6 + self.patches.len() as u8;
        if let Some(frame) = frame {
            let radius = frame.radius();
            for i in 0..site.land.len() {
                let [u, v] =
                    frame.local((i % site.width) as f64 + 0.5, (i / site.width) as f64 + 0.5);
                let dx = (u - rect.x as f64 - rect.w as f64 / 2.).abs() - rect.w as f64 / 2.;
                let dy = (v - rect.y as f64 - rect.h as f64 / 2.).abs() - rect.h as f64 / 2.;
                if dx.max(dy) < radius + 1. {
                    if dx.max(dy) < radius && !site.reserved[i] && site.land[i] == 0 {
                        site.land[i] = code;
                    }
                    site.reserved[i] = true;
                }
            }
        } else {
            site.paint(rect.x, rect.y, rect.w, rect.h, code);
        }
        let patch = Patch { rect, motif, frame };
        if matches!(patch.motif, Motif::Paving) {
            self.patches.push(patch);
            return 0;
        }
        let mut green = 0;
        for y in 0..rect.h {
            for x in 0..rect.w {
                green += usize::from(self.at(&patch, x as f64 + 0.5, y as f64 + 0.5) == GREEN);
            }
        }
        self.patches.push(patch);
        green
    }

    pub(super) fn court(&mut self, site: &mut Site, goal: usize, recess: bool) -> usize {
        if goal < 24 || !self.patches.is_empty() {
            return 0;
        }
        let area = if recess { Area::Recess } else { Area::Open };
        let (space, frame) = match panel(site, area, self.frame) {
            Some(space) => (space, self.frame),
            None if self.frame.is_some() => {
                let Some(space) = panel(site, area, None) else {
                    return 0;
                };
                (space, None)
            }
            None => return 0,
        };
        // Use the pocket before parking. Only use an exterior court after
        // parking, and leave a paved path between it and the next bed.
        let limit = (goal as f64).sqrt().floor() as usize;
        let short = space.w.min(space.h).min(limit).min(30);
        if short < 5 {
            return 0;
        }
        let long = space
            .w
            .max(space.h)
            .min(2 * short)
            .min(48)
            .min(goal * 3 / 2 / short);
        let rect = if space.w >= space.h {
            space.centered(long, short)
        } else {
            space.centered(short, long)
        };
        if frame.is_none() {
            for y in rect.y.saturating_sub(1)..(rect.y + rect.h + 1).min(site.height) {
                for x in rect.x.saturating_sub(1)..(rect.x + rect.w + 1).min(site.width) {
                    let i = y * site.width + x;
                    site.reserved[i] = true;
                }
            }
        }
        self.place(
            site,
            rect,
            Motif::Court {
                pool: self.pool && rect.w.min(rect.h) as f64 * self.court_scale >= 7.,
            },
            frame,
        )
    }

    pub(super) fn wall_beds(&mut self, site: &mut Site, mut goal: usize) -> usize {
        let Some(frame) = self.frame else { return goal };
        for _ in 0..4 {
            if goal < 27 {
                break;
            }
            let Some(space) = panel(site, Area::Strip, Some(frame)) else {
                break;
            };
            let short = space.w.min(space.h).min(7).min(goal / 9);
            let long = space.w.max(space.h).min(goal / short);
            let rect = if space.w > space.h {
                space.centered(long, short)
            } else {
                space.centered(short, long)
            };
            goal = goal.saturating_sub(self.place(site, rect, Motif::Bed, Some(frame)));
        }
        goal
    }

    pub(super) fn bed(&mut self, site: &mut Site, x: usize, y: usize, w: usize, h: usize) -> usize {
        self.place(site, Rect { x, y, w, h }, Motif::Bed, None)
    }

    pub(super) fn pave(&mut self, site: &mut Site) {
        let Some(space) = panel(site, Area::Forecourt, None) else {
            return;
        };
        // Narrow threshold strips read better as a centred runner than
        // as a lattice touching the kerb from one side of the lot to the other.
        let mut rect = space.centered(
            space.w.min(36).min(space.h * 4),
            space.h.min(22).min(space.w * 4),
        );
        if space.x as f64 <= site.axis && site.axis < (space.x + space.w) as f64 {
            rect.x = ((site.axis - rect.w as f64 / 2.).round() as usize)
                .clamp(space.x, space.x + space.w - rect.w);
        }
        if space.y + space.h == site.height {
            rect.y = site.height - rect.h;
        }
        self.place(site, rect, Motif::Paving, None);
    }
    pub(super) fn sample(&self, code: u8, x: usize, y: usize) -> u8 {
        let patch = &self.patches[(code - 6) as usize];
        let (u, v) = (
            (x as f64 + 0.5) * self.scale[0],
            (y as f64 + 0.5) * self.scale[1],
        );
        let [u, v] = patch.frame.map_or([u, v], |f| f.local(u, v));
        let (x, y) = (u - patch.rect.x as f64, v - patch.rect.y as f64);
        if x < 0. || y < 0. || x >= patch.rect.w as f64 || y >= patch.rect.h as f64 {
            return STONE;
        }
        self.at(patch, x, y)
    }

    fn at(&self, patch: &Patch, x: f64, y: f64) -> u8 {
        let (w, h) = (patch.rect.w as f64, patch.rect.h as f64);
        let (u, v) = ((x - w * 0.5).abs(), (y - h * 0.5).abs());
        let (a, b, s, t) = if w >= h {
            (u, v, w / 2., h / 2.)
        } else {
            (v, u, h / 2., w / 2.)
        };
        let edge = (s - a).min(t - b);
        let line = self.line;
        match patch.motif {
            Motif::Paving => {
                let margin = (t * 0.18).clamp(0.35, 1.2);
                if edge < margin {
                    return STONE;
                }
                if edge < margin + line {
                    return TRIM;
                }
                let step = ((t * 0.75).clamp(2.2, 4.5) * self.spacing).max(2.5 * line);
                let seam = |x: f64| ((x / step).round() * step - x).abs() < line * 0.5;
                let inlay = match self.paving {
                    0 => seam(a + b) || seam(a - b),
                    1 => seam(a) || seam(b),
                    2 => {
                        (a + b - step * 0.7).abs() < line
                            || (edge - margin - 2. * line).abs() < line / 2.
                    }
                    _ => seam(a) && seam(b) || (a + b) % step < line,
                };
                if inlay { TRIM } else { STONE }
            }
            Motif::Bed => {
                // Long planting strips are broken up by paths. Alternate
                // clipped corners with rounded kerbs on larger islands.
                let sections = (s / self.strip_length).ceil();
                let period = s * 2. / sections;
                let local = (s - a) % period;
                let end = local.min(period - local);
                let gap = if s - a > period * 0.5 { 0.9 } else { 0. };
                let radius = (t * 0.55).min(3.);
                let dx = (radius - end + gap).max(0.);
                let dy = (radius - t + b).max(0.);
                let cut = if !self.flip_corners {
                    dx * dx + dy * dy > radius * radius
                } else {
                    dx + dy > radius
                };
                if cut { STONE } else { GREEN }
            }
            Motif::Court { pool } => {
                // Keep the reserved panel fixed so sizing the ornament cannot
                // move the driveway or stalls. Leave at least a 5 m motif.
                let scale = self.court_scale.max(2.5 / t);
                let (s, t) = (s * scale, t * scale);
                let edge = (s - a).min(t - b);
                if edge < 0. {
                    return STONE;
                }
                // A formal garden has paired lawns with a round planting
                // island between them, aligned to the long axis of the site.
                if self.court_style == 2 && t >= 4. {
                    let radius = t * 0.45;
                    let d = a.hypot(b) - radius;
                    if d < 0. {
                        return GREEN;
                    }
                    if d < line * 1.35 {
                        return TRIM;
                    }
                    if d > 1.6 && a > 1. && edge > 0.5 && s - a + t - b > 0.45 * t {
                        return GREEN;
                    }
                    return STONE;
                }
                let r = t * 0.63;
                // A long court gets matching planted roundels at its ends.
                let pair = s >= 1.52 * t;
                let ring = if pair {
                    (a - (s - t * 0.45)).hypot(b) - t * 0.33
                } else {
                    f64::INFINITY
                };
                let d = if self.court_style == 1 && pool {
                    // A reflecting pool with chamfered corners and a coping.
                    let dx = a - (s - if pair { 1.13 * t } else { 0.48 * t });
                    let dy = b - t * 0.48;
                    dx.max(dy)
                        .max((dx + dy + t * 0.19) * std::f64::consts::FRAC_1_SQRT_2)
                } else {
                    a.hypot(b) - r
                };
                if d < 0. {
                    return if pool { WATER } else { GREEN };
                }
                if ring < 0. {
                    return GREEN;
                }
                if d.min(ring) < line * 1.35 {
                    return TRIM;
                }
                if self.court_style != 1 && (d - t * 0.18).abs() < line * 0.5 {
                    return TRIM;
                }
                if t >= 4. && a > 1. && b > 1. && d > t * 0.3 && ring > t * 0.16 && edge > 0.35 {
                    return GREEN;
                }
                STONE
            }
        }
    }
}

//! One street entrance serves the entire parking court. Work backwards
//! from the street, reserving a transverse aisle before laying out stalls.
use super::{Bank, Driveway, Site};

const APRON: usize = 4;
const AISLE: usize = 6;

#[derive(Default)]
struct Court {
    rows: Vec<Bank>,
    score: usize,
}
impl Court {
    fn consider(&mut self, rows: &[Bank], area: usize, stalls: usize) {
        // Prefer usable capacity and compact shapes. Never use scattered
        // parking strips to absorb a remainder of the requested area.
        let width: usize = rows.iter().map(|b| b.w).sum();
        let depth = rows.iter().map(|b| b.h).max().unwrap_or_default();
        let score = area * 10 + stalls * 90 + width.min(depth) * 12;
        if score > self.score {
            self.rows.clear();
            self.rows.extend_from_slice(rows);
            self.score = score;
        }
    }
}

impl Site {
    pub(super) fn parking_court(&mut self, target: usize, drive: Driveway) -> Vec<Bank> {
        let (w, h) = (self.width, self.height);
        if target < 72 || w < 6 || h < APRON + 12 {
            return vec![];
        }
        let end = h - APRON;
        let limit = end - AISLE;
        let clear: Vec<_> = (0..w)
            .map(|x| {
                let depth = (0..h)
                    .rev()
                    .take_while(|&y| {
                        let i = y * w + x;
                        self.land[i] == 0 && !self.reserved[i] && !self.enclosed[i]
                    })
                    .count();
                depth.saturating_sub(APRON + AISLE) / 3 * 3
            })
            .collect();
        let mut best = Court::default();
        let mut rows = Vec::new();
        for left in 0..=w - 6 {
            // A shallow frontage can still accommodate a single transverse
            // row whose driving aisle is already on the entrance side.
            let len = clear[left..]
                .iter()
                .take_while(|&&d| d >= 6)
                .count()
                .min(target / 12)
                / 3
                * 3;
            if len >= 9 {
                let row = Bank {
                    x: left,
                    y: end - 12,
                    w: len,
                    h: 12,
                    vertical: false,
                    double: false,
                    far: false,
                    len,
                    door: 0,
                    score: 0.,
                };
                best.consider(&[row], len * 12, len / 3);
            }
            // Parallel banks touch along their backs, open into the same
            // six-metre aisle and can step down under an angled facade.
            // Try different depth caps so a wide site can fit several rows.
            if left + 12 > w {
                continue;
            }
            let max = clear[left..left + 12]
                .iter()
                .copied()
                .min()
                .unwrap()
                .min(target / 12);
            for cap in (9..=max).step_by(3) {
                let (mut x, mut area, mut stalls) = (left, 0, 0);
                rows.clear();
                while x + 12 <= w {
                    let mut grew = false;
                    for width in [12, 18] {
                        if x + width > w {
                            break;
                        }
                        let available = clear[x..x + width].iter().copied().min().unwrap();
                        let depth = cap
                            .min(available)
                            .min(((target - area) / width).saturating_sub(AISLE))
                            / 3
                            * 3;
                        if depth < 9 {
                            break;
                        }
                        let double = width == 18;
                        let count = depth / 3 * if double { 2 } else { 1 };
                        rows.push(Bank {
                            x,
                            y: limit - depth,
                            w: width,
                            h: depth,
                            vertical: true,
                            double,
                            far: x > left,
                            len: depth,
                            door: 0,
                            score: 0.,
                        });
                        let next = area + width * (depth + AISLE);
                        best.consider(&rows, next, stalls + count);
                        if double {
                            x += width;
                            area = next;
                            stalls += count;
                            grew = true;
                        } else {
                            rows.pop();
                        }
                    }
                    if !grew {
                        break;
                    }
                }
            }
        }
        let Some(first) = best.rows.first() else {
            // A blocked frontage may require a route around the building.
            // In this case retain only one accessible bank.
            return self.banks(target, Some(drive));
        };
        let width = best.rows.iter().map(|b| b.w).sum();
        for bank in &best.rows {
            self.paint(bank.x, bank.y, bank.w, bank.h, 3);
        }
        if first.vertical {
            self.paint(first.x, limit, width, AISLE, 3);
        }
        self.paint(drive.gate(first.x, width), end, AISLE, APRON, 4);
        best.rows
    }
}

//! Numeric portion of the EA model instance update. One owner snapshots
//! translations and scales. The result has one byte per input, in order.
pub const HIDDEN: u8 = 255;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Policy {
    pub eye: [f32; 3],
    pub cull_sq: f32,
    pub lod_sq: f32,
    pub cuts_sq: [f32; 4],
    pub splits: u32,
    pub levels: u32,
}

impl Policy {
    // C14F71 and C152A0 use different addition orders. Retain single
    // precision at each step and the strict comparison at the far plane.
    fn select(&self, p: &[f32; 4]) -> u8 {
        let [x, y, z] = std::array::from_fn(|i| {
            let v = self.eye[i] - p[i];
            v * v
        });
        let d = if self.splits == 0 {
            (x + z) + y
        } else {
            (y + z) + x
        };
        if !(d < self.cull_sq) {
            return HIDDEN;
        }
        let scaled = d * self.lod_sq;
        let level = self.cuts_sq[..self.splits as usize]
            .iter()
            .rposition(|cut| scaled >= *cut)
            .map_or(0, |i| (i + 1) as u32);
        if level < self.levels {
            level as u8
        } else {
            HIDDEN
        }
    }

    pub fn classify(&self, points: &[[f32; 4]], out: &mut [u8]) -> bool {
        if self.splits > 4 || !(1..=4).contains(&self.levels) || out.len() != points.len() {
            return false;
        }
        for (p, slot) in points.iter().zip(out) {
            *slot = self.select(p);
        }
        true
    }
}

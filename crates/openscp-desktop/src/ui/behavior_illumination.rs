//! Lighting for exposed facades. Dimensions are metres in the building frame.
//! Native LotUnit light tables (Game, Graphics, DLC0 and EP1) have very
//! different interquartile ranges for spots, strips and spherical lights.
use super::{Tree, Vec3};

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(in super::super) enum Look {
    #[default]
    Adaptive,
    Amber,
    Glass,
    Accent,
    Classic,
}
impl Look {
    pub const ALL: [Self; 5] = [
        Self::Adaptive,
        Self::Amber,
        Self::Glass,
        Self::Accent,
        Self::Classic,
    ];

    pub fn color(self, kind: usize, height: f32) -> [f64; 3] {
        let warm = [[1., 0.8, 0.5], [1., 0.87, 0.48], [1., 0.7, 0.4]];
        let cool = [[0.84, 0.93, 1.], [0.53, 0.81, 1.], [1., 1., 1.]];
        match self {
            Self::Classic if kind == 0 => [0.9862, 0.8955, 0.6838],
            Self::Classic => [0.9483, 0.8583, 0.7453],
            Self::Amber => warm[kind],
            Self::Glass => cool[kind],
            Self::Accent if height > 0.6 => {
                [[0.6, 0.78, 1.], [0.28, 0.76, 1.], [1., 0.5, 0.3]][kind]
            }
            Self::Accent => [[1., 0.75, 0.3], [0.96, 0.52, 0.32], [0.64, 0.92, 1.]][kind],
            Self::Adaptive if height < 0.35 => warm[kind],
            Self::Adaptive if height > 0.72 => cool[kind],
            Self::Adaptive => [1., 1., 1.],
        }
    }

    // Spot reach comes from the first illuminated surface, line length
    // from its endpoints and point radius from the nearest wall.
    pub fn profile(self, kind: usize, length: f64, gap: f64, height: f32) -> [f64; 4] {
        let strength = match self {
            Self::Amber => 0.88,
            Self::Glass => 1.05,
            Self::Accent => 1.2,
            _ => 1.,
        };
        let high = f64::from(height.clamp(0., 1.));
        let (radius, core, power, specular) = match kind {
            0 => (
                (length * (0.64 - high * 0.22)).clamp(2., 15.),
                0.26,
                (3. + length / 7.).clamp(3., 8.),
                1.,
            ),
            1 => (
                (gap * 1.7 + length * 0.13).clamp(5., 18.),
                0.14,
                (1.65 - length / 85.).clamp(0.65, 1.5),
                0.8,
            ),
            _ => (
                (gap * 2. + 3. + 5. * high).clamp(4., 20.),
                0.16,
                1.1 + high * 0.6,
                0.65,
            ),
        };
        [radius, radius * core, power * strength, specular]
    }
}

pub(super) fn height(tree: &Tree, p: Vec3) -> f32 {
    ((p.z - tree.lo.z) / (tree.hi.z - tree.lo.z).max(1.)).clamp(0., 1.)
}

/// Use continuous strips of actual facade hits. Split at setbacks rather
/// than bridging a courtyard with a light through empty space.
pub(super) fn exposed(
    tree: &Tree,
    inward: Vec3,
    look: Look,
    skin: impl Fn(f32) -> Vec<Option<Vec3>>,
    inside: impl Fn(Vec3) -> bool,
    mut emit: impl FnMut(Vec3, Option<Vec3>, [f64; 4], Option<Vec3>),
) {
    let height = tree.hi.z - tree.lo.z;
    if height < 1.5 {
        return;
    }
    let mut levels = vec![(height * 0.32).clamp(1., 4.)];
    if height >= 14. {
        levels.push(height - (height * 0.09).clamp(1.5, 5.));
    }
    if height >= 42. {
        levels.push(height * 0.46);
    }
    for (level, z) in levels.into_iter().enumerate() {
        let samples = skin(tree.lo.z + z);
        let mut start = 0;
        while start < samples.len() {
            let Some(first) = samples[start] else {
                start += 1;
                continue;
            };
            let mut end = start + 1;
            while end < samples.len()
                && samples[end].is_some_and(|p| (p - first).dot(inward).abs() < 0.9)
            {
                end += 1;
            }
            let wall = &samples[start..end];
            start = end;
            let width = wall.len() as f32 * 0.5;
            if width < 3. {
                continue;
            }
            let hit = |t: f32| wall[((wall.len() - 1) as f32 * t).round() as usize].unwrap();
            let Some(gap) = [3.6, 2.4, 1.4, 0.7]
                .into_iter()
                .find(|&gap| inside(hit(0.5) - inward * gap))
            else {
                continue;
            };
            let at = |t: f32| hit(t) - inward * gap;
            if level == 2 {
                // Mid-rise accents are reserved for tall uninterrupted bays.
                if width >= 9. && matches!(look, Look::Glass | Look::Accent) {
                    let a = at(0.5);
                    let half = Vec3::Z * (height * 0.16).min(20.);
                    emit(a - half, Some(a + half), super::FILL, None);
                }
            } else if width < 9. {
                emit(at(0.5), None, super::FILL, None);
            } else if level == 1 || (look == Look::Glass && width >= 18.) {
                let pieces = (width / 48.).ceil() as usize;
                for n in 0..pieces {
                    let t = |f: f32| (n as f32 + f) / pieces as f32;
                    // Break up a continuous skyline with a point on short returns.
                    if width < 15. || look == Look::Amber {
                        emit(at(t(0.5)), None, super::FILL, None);
                    } else {
                        emit(at(t(0.1)), Some(at(t(0.9))), super::BASE, None);
                    }
                }
            } else {
                let count = (width / if look == Look::Accent { 12. } else { 18. }).ceil() as usize;
                for n in 0..count {
                    let t = (n as f32 + 0.5) / count as f32;
                    let p = at(t);
                    if height < 7. || (n % 2 == 1 && look != Look::Accent) {
                        emit(p, None, super::FILL, None);
                    } else {
                        // Grazing beams hit the wall, not an arbitrary point in the sky.
                        let rise = (height * 0.36).clamp(2., 20.);
                        let dir = (inward * gap + Vec3::Z * rise).normalize();
                        if tree.cast(p, dir, (gap.hypot(rise) + 1.5) * 1.3).is_some() {
                            emit(p, None, super::DOWN, Some(dir));
                        }
                    }
                }
            }
        }
    }
}

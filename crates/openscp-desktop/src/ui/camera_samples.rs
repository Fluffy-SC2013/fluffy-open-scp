//! Controller sampling follows cityCamera.ts and cameraCurveEditing.ts.
//! A non-distance curve is sampled at zoomIndex / zoomCount, including the last stop.
use super::*;
pub(super) const MAIN: u32 = 0x9e5a6813;
pub(super) const DISTANCE: u32 = 0xfc5228;
const FOV: u32 = 0xfc6857;
const NEAR: u32 = 0xfc7047;
const FAR: u32 = 0xfc704c;
pub(super) const MIN: u32 = 0xfc71fc;
pub(super) const MAX: u32 = 0xfc7205;
pub(super) const HEADING: u32 = 0xfc78e7;
pub(super) const MODE: u32 = 0xd2d0452;
pub(super) const FOCUS: [u32; 5] = [MODE, 0xe9ffe89, 0xe9ffe8a, 0xe9ffe8b, 0xe9ffe8c];

pub(super) fn valid(hash: u32, v: &[f32]) -> bool {
    if v.is_empty() || v.len() > 1024 || !v.iter().all(|x| x.is_finite()) {
        return false;
    }
    match hash {
        DISTANCE => v[0] > 0. && v.windows(2).all(|x| x[0] <= x[1]),
        FOV => v.iter().all(|x| *x > 0. && *x < 180.),
        MIN | MAX => v.iter().all(|x| x.abs() < 90.),
        NEAR | FAR => v.iter().all(|x| *x > 0.),
        HEADING => true,
        MODE => v.len() == 1 && [0., 1., 2.].contains(&v[0]),
        0xe9ffe8a => v.len() == 1 && v[0] >= 0.,
        _ => FOCUS.contains(&hash) && v.len() == 1 && v[0] > 0.,
    }
}
impl Curve {
    pub(super) fn overridden(&self, cx: &App) -> bool {
        self.override_value || val(&self.value, cx) != self.reflected
    }
    pub(super) fn dirty(&self, cx: &App) -> bool {
        if !self.inherited {
            return val(&self.value, cx) != self.saved;
        }
        let edited = self.overridden(cx);
        edited != self.was_override || (edited && val(&self.value, cx) != self.saved)
    }
    pub(super) fn data(&self, cx: &App) -> Vec<f32> {
        parse(&val(&self.value, cx))
            .filter(|v| valid(self.hash, v))
            .unwrap_or_else(|| self.source.clone())
    }
}
fn interp(values: &[f32], ratio: f32) -> f32 {
    let pos = ratio * (values.len() - 1) as f32;
    let n = pos as usize;
    let x = values[n];
    x + (values.get(n + 1).copied().unwrap_or(x) - x) * (pos - n as f32)
}
pub(super) fn limits(
    hash: u32,
    index: usize,
    v: &[f32],
    other: &[f32],
    count: usize,
) -> (f32, f32) {
    let positive = f32::from_bits(1);
    match hash {
        DISTANCE => {
            return (
                if index > 0 { v[index - 1] } else { positive },
                v.get(index + 1).copied().unwrap_or(f32::MAX),
            );
        }
        FOV => return (positive, 179.99998),
        HEADING => return (f32::MIN, f32::MAX),
        _ => {}
    }
    let pitch = matches!(hash, MIN | MAX);
    let (mut low, mut high) = if pitch {
        (-89.99999, 89.99999)
    } else {
        (positive, f32::MAX)
    };
    if !other.is_empty() {
        for level in 0..count {
            let ratio = level as f32 / count as f32;
            let weight = 1. - ((v.len() - 1) as f32 * ratio - index as f32).abs();
            if weight <= 0. {
                continue;
            }
            let partner = interp(other, ratio);
            let fixed = interp(v, ratio) - v[index] * weight;
            let gap = if pitch {
                0.
            } else {
                positive.max(partner.abs() * 1e-7)
            };
            if matches!(hash, MIN | NEAR) {
                high = high.min((partner - fixed - gap) / weight);
            } else {
                low = low.max((partner - fixed + gap) / weight);
            }
        }
    }
    (low.min(v[index]), high.max(v[index]))
}
impl EditorForm {
    pub(super) fn curve(&self, hash: u32) -> Option<&Curve> {
        self.curves
            .iter()
            .find(|c| c.instance == self.instance && c.hash == hash)
    }
    pub(super) fn values(&self, hash: u32, original: bool, cx: &App) -> Vec<f32> {
        let Some(c) = self.curve(hash) else {
            return vec![];
        };
        if original {
            return c.source.clone();
        }
        if c.inherited
            && !c.overridden(cx)
            && let Some(parent) = self
                .curves
                .iter()
                .find(|item| item.instance == MAIN && item.hash == hash)
        {
            return parent.data(cx);
        }
        c.data(cx)
    }
    pub(super) fn reflect_point(&mut self, w: &mut Window, cx: &mut Context<Studio>) {
        let values = self.values(self.selected, false, cx);
        let index = self.index(values.len(), cx);
        let Some(value) = values.get(index) else {
            return;
        };
        let state = Some((self.instance, self.selected, index, value.to_bits()));
        if self.precise_value != state {
            self.precise_value = state;
            self.precise
                .update(cx, |v, cx| v.set_value(value.to_string(), w, cx));
        }
    }
    pub(super) fn sync(&mut self, w: &mut Window, cx: &mut Context<Studio>) {
        for i in 0..self.curves.len() {
            let c = &self.curves[i];
            if c.instance != self.instance || !c.inherited || c.overridden(cx) {
                continue;
            }
            let reflected = samples_text(&self.values(c.hash, false, cx));
            if reflected != c.reflected {
                let c = &mut self.curves[i];
                c.reflected = reflected.clone();
                c.value.update(cx, |v, cx| v.set_value(reflected, w, cx));
            }
        }
        if self.curve(self.selected).is_none()
            && let Some(c) = self
                .curves
                .iter()
                .find(|c| c.instance == self.instance && c.hash < MODE)
        {
            self.selected = c.hash;
        }
        self.sample = None;
        self.drag = None;
    }
    pub(super) fn reset(&mut self, focus: bool, w: &mut Window, cx: &mut Context<Studio>) {
        for c in &mut self.curves {
            if c.instance == self.instance
                && (if focus {
                    FOCUS.contains(&c.hash)
                } else {
                    c.hash == self.selected
                })
            {
                c.override_value = false;
                c.reflected = samples_text(&c.source);
                c.value
                    .update(cx, |v, cx| v.set_value(c.reflected.clone(), w, cx));
            }
        }
        self.sync(w, cx);
        self.pose.original = false;
    }
    pub(super) fn index(&self, n: usize, cx: &App) -> usize {
        let count = self.values(DISTANCE, false, cx).len().max(1);
        let zoom = self.pose.zoom(count, cx);
        self.sample
            .unwrap_or_else(|| match self.selected {
                HEADING => self.pose.heading,
                DISTANCE => zoom,
                _ => ((zoom as f32 / count as f32) * (n.saturating_sub(1) as f32)).round() as usize,
            })
            .min(n.saturating_sub(1))
    }
    pub(super) fn select(&mut self, i: usize, w: &mut Window, cx: &mut Context<Studio>) {
        let n = self.values(self.selected, false, cx).len();
        let i = i.min(n.saturating_sub(1));
        let count = self.values(DISTANCE, false, cx).len().max(1);
        self.sample = Some(i);
        self.pose.original = false;
        if self.selected == HEADING {
            self.pose.heading = i;
        } else if n > 1 || self.selected == DISTANCE {
            let zoom = if self.selected == DISTANCE {
                i
            } else {
                (i as f32 * count as f32 / (n - 1) as f32).round() as usize
            };
            self.pose.set_zoom(zoom, count, w, cx);
        }
        if matches!(self.selected, MIN | MAX) {
            let value = if self.selected == MIN { 0. } else { 1. };
            self.pose.tilt.update(cx, |v, cx| v.set_value(value, w, cx));
        }
        self.reflect_point(w, cx);
        cx.notify()
    }
    pub(super) fn edit_point(&mut self, x: f32, w: &mut Window, cx: &mut Context<Studio>) {
        let mut values = self.values(self.selected, false, cx);
        if values.is_empty() || !x.is_finite() {
            return;
        }
        let i = self.index(values.len(), cx);
        let other = self.values(
            match self.selected {
                MIN => MAX,
                MAX => MIN,
                NEAR => FAR,
                FAR => NEAR,
                _ => 0,
            },
            false,
            cx,
        );
        let (lo, hi) = limits(
            self.selected,
            i,
            &values,
            &other,
            self.values(DISTANCE, false, cx).len(),
        );
        let next = x.clamp(lo, hi);
        self.select(i, w, cx);
        if next == values[i] {
            return;
        }
        values[i] = next;
        if let Some(c) = self
            .curves
            .iter_mut()
            .find(|c| c.instance == self.instance && c.hash == self.selected)
        {
            c.override_value = c.inherited;
            c.value
                .update(cx, |v, cx| v.set_value(samples_text(&values), w, cx))
        }
    }

    pub(super) fn frame(&self, cx: &App) -> Option<View> {
        let v = |hash| self.values(hash, self.pose.original, cx);
        let zoom = v(DISTANCE);
        let index = self.pose.zoom(zoom.len(), cx);
        let distance = *zoom.get(index)?;
        let ratio = index as f32 / zoom.len() as f32;
        let read = |hash| {
            let a = v(hash);
            (!a.is_empty()).then(|| interp(&a, ratio))
        };
        let (near, far, fov, low, high) =
            (read(NEAR)?, read(FAR)?, read(FOV)?, read(MIN)?, read(MAX)?);
        if near <= 0. || near >= far || low > high || !(0.0 < fov && fov < 180.) || distance <= 0. {
            return None;
        }
        let pitch = low + self.pose.tilt.read(cx).value().start() * (high - low);
        if pitch.abs() >= 90. {
            return None;
        }
        let headings = v(HEADING);
        let heading = headings
            .get(self.pose.heading)
            .or_else(|| headings.last())?
            .to_radians();
        let yaw = heading + self.pose.yaw;
        let turn = |t: f32| (t * std::f32::consts::PI / 1.2).sin() * std::f32::consts::PI / 9.;
        let t = self.pose.playing.map(|t| t.elapsed().as_secs_f32());
        let lens = Lens {
            distance,
            near,
            far,
            fov,
            previous_yaw: t.map(|t| yaw + turn(t - 1. / 30.)),
            motion: if t.is_none() && self.pose.drag.is_none() {
                0.
            } else if self.pose.original {
                self.base_strength
            } else {
                self.strength.read(cx).value().start()
            },
            focus: FOCUS.map(|hash| v(hash).first().copied().unwrap_or_default()),
            auto: self.autos.get(&self.instance).copied(),
        };
        Some(View {
            pan: self.pose.pan,
            pitch,
            yaw: yaw + t.map_or(0., turn),
            lens: Some(lens),
            ..Default::default()
        })
    }
}
#[cfg(test)]
mod tests {
    use super::{DISTANCE, FOCUS, FOV, MIN, MODE, NEAR, interp, limits, parse, valid};
    #[test]
    fn studio_camera_curve_order_and_linked_limits() {
        assert!(valid(DISTANCE, &parse("8 12,13， 27").unwrap()));
        assert!(!valid(DISTANCE, &[20., 19.]));
        assert!(!valid(MODE, &[2., 0.]));
        assert!(!valid(FOCUS[2], &[-1.]));
        assert!(valid(FOCUS[2], &[0.]));
        assert!(!valid(FOV, &[180.]));
        assert_eq!(limits(DISTANCE, 1, &[1., 3., 5.], &[], 3), (1., 5.));
        assert_eq!(limits(MIN, 1, &[10., 20.], &[30.], 2).1, 50.);
        assert!(limits(NEAR, 0, &[1.], &[2.], 2).1 < 2.);
        assert_eq!(interp(&[0., 100.], 0.75), 75.);
    }
}

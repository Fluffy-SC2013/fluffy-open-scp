//! SC5 Asset Editor 1.35.9: native_controls.py:7–23 and
//! native_asset.py:412–419, 636–639. Keep projection and UV compensation paired.

pub fn relief_gain(strength: f64, rect: [f64; 4], window: bool) -> f64 {
    let scale = (rect[0].abs() * 0.5).min(rect[1].abs()) / 0.16;
    let domain = if window {
        (4.0 * scale).clamp(1.8, 5.5)
    } else {
        scale
    };
    let gain = strength.max(0.0) * domain;
    if window { gain.min(1.0) } else { gain }
}

pub fn relief_pixel(mut pixel: [f32; 4], gain: f32) -> [f32; 4] {
    const FLAT: f32 = 23.0 / 255.0;
    pixel[0] = (FLAT + (pixel[0] - FLAT) * gain).clamp(0.0, 1.0);
    pixel[1] = (pixel[1] / gain.max(1e-6)).clamp(0.0, 1.0);
    pixel
}

pub fn room_aspect(width: f64, height: f64) -> Result<f64, String> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err("native projection: window dimensions must be finite and positive".into());
    }
    Ok(2.0_f64.powf(((width / height).log2() * 8.0).round_ties_even() / 8.0))
}

pub fn apply_room_aspect(params: &mut [f32; 16], aspect: f64) -> Result<f64, String> {
    let old = params[15];
    params[15] = params[14] * aspect as f32;
    if !params[15].is_finite() || params[15] <= 0.0 {
        return Err("native projection: invalid room projection gain".into());
    }
    // NumPy divides the stored Float32 gains before converting to Python float.
    Ok(f64::from(old / params[15]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_relief_preserves_narrow_crops_and_caps_wide_windows() {
        assert_eq!(relief_gain(0.15, [0.01, 0.2, 0.0, 0.0], true), 0.27);
        assert_eq!(relief_gain(1.0, [1.0; 4], true), 1.0);
        assert_eq!(relief_gain(0.15, [0.01, 0.2, 0.0, 0.0], false), 0.0046875);
        assert_eq!(relief_gain(0.0, [1.0; 4], true), 0.0);
    }

    #[test]
    fn physical_aspect_changes_ray_without_changing_room_entry() {
        let mut params = [0.0; 16];
        params[14] = 8.0;
        params[15] = 4.0;
        let scale = apply_room_aspect(&mut params, room_aspect(4.0, 2.0).unwrap()).unwrap();
        assert_eq!(params[15], 16.0);
        assert_eq!(scale, 0.25);
        assert_eq!(0.75 * scale * f64::from(params[15]), 0.75 * 4.0);
        assert!(room_aspect(1.0, 0.0).is_err());
    }

    #[test]
    fn relief_pixels_match_editor_1359_numpy_float32_oracle() {
        // Actual native_controls.relief_field output, Blender 5.1.1 / NumPy,
        // strength=.15, rect=[.01,.2,0,0], window=True.
        let gain = relief_gain(0.15, [0.01, 0.2, 0.0, 0.0], true) as f32;
        assert_eq!(
            relief_pixel([0.0, 0.25, 0.8, 1.0], gain),
            [0.0658431351184845, 0.9259259104728699, 0.8, 1.0]
        );
        assert_eq!(
            relief_pixel([1.0, 0.5, 0.4, 1.0], gain),
            [0.33584314584732056, 1.0, 0.4, 1.0]
        );
        assert_eq!(
            relief_pixel([23.0 / 255.0, 1.0, 0.6, 0.0], gain),
            [23.0 / 255.0, 1.0, 0.6, 0.0]
        );
    }
}

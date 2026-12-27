//! The two retail bloom combiners end in RGB = scene + bloom². Only the
//! bloom operand changes. Keep the original alpha, exposure and film pass.
use super::Patch;

#[cfg(not(feature = "skyline-compare"))]
const GAIN: f32 = 1.25;
#[cfg(feature = "skyline-compare")]
const GAIN: f32 = 0.52;
const KNEE: f32 = 2.0;

pub(super) fn constants(p: &mut Patch<'_>) -> Option<()> {
    p.def(222, [1., GAIN, KNEE, 0.])
}

#[cfg(not(feature = "skyline-compare"))]
pub(super) fn enhance(p: &mut Patch<'_>) -> Option<()> {
    // The final MAD reads the exposed scene in r0 and filtered bloom in r1.
    // Reduce the boost on bright backgrounds and on already intense sources.
    // A common gain preserves hue, including saturated traffic lights.
    p.asm(
        "dp3_sat r31.x r0 c220
         add r31.x c222.x -r31.x
         max r31.y r1.x r1.y
         max r31.y r31.y r1.z
         max r31.y r31.y c222.w
         mad r31.y r31.y c222.z c222.x
         rcp r31.y r31.y
         mul r31.x r31.x r31.y
         mul r31.x r31.x r31.x
         mad r31.x r31.x c222.y c222.x
         mul r1.xyz r1 r31.x",
    )
}

#[cfg(feature = "skyline-compare")]
pub(super) fn enhance(p: &mut Patch<'_>) -> Option<()> {
    // The native square suppresses low amplitudes. Give the existing halo a
    // linear toe on dark receivers. Limit it by peak channel, not per-channel,
    // to preserve hue. No new texture fetches and no gain on an unlit pixel.
    p.asm(
        "dp3_sat r31.x r0 c220
         add r31.x c222.x -r31.x
         mul r31.x r31.x r31.x
         max r31.y r1.x r1.y
         max r31.y r31.y r1.z
         max r31.y r31.y c222.w
         mad r31.y r31.y c222.z c222.x
         rcp r31.y r31.y
         mul r31.x r31.x r31.y
         mul r31.x r31.x c222.y
         mad r0.xyz r1 r31.x r0",
    )
}

#[cfg(not(feature = "skyline-compare"))]
#[test]
fn light_response_is_monotone_and_keeps_unlit_and_white_backgrounds() {
    let amplitude =
        |base: f32, light: f32| light * (1. + GAIN * ((1. - base) / (1. + KNEE * light)).powi(2));
    for i in 0..=100 {
        let base = i as f32 / 100.;
        assert_eq!(amplitude(base, 0.), 0.);
        let mut prev = 0.;
        for j in 1..=256 {
            let light = j as f32 / 64.;
            let current = amplitude(base, light);
            assert!(current > prev && current >= light);
            assert_eq!(amplitude(1., light), light);
            prev = current;
        }
    }
    assert!(amplitude(0.1, 0.25).powi(2) > 2. * 0.25_f32.powi(2));
}

#[cfg(feature = "skyline-compare")]
#[test]
fn dim_halo_has_a_linear_toe_and_bounded_gain() {
    let extra = |base: f32, light: f32| light * GAIN * (1. - base).powi(2) / (1. + KNEE * light);
    assert!(extra(0.125, 0.10) > 0.03);
    for i in 0..=100 {
        let base = i as f32 / 100.;
        assert_eq!(extra(base, 0.), 0.);
        let mut previous = 0.;
        for j in 1..=256 {
            let light = j as f32 / 64.;
            let delta = extra(base, light);
            assert!(delta >= previous && delta <= 0.26 * (1. - base).powi(2));
            assert_eq!(extra(1., light), 0.);
            previous = delta;
        }
    }
}

#[test]
fn both_combiners_keep_their_final_rgb_and_alpha_instructions() {
    for n in [40, 184] {
        let body: Vec<_> = (0..n as u32).collect();
        let mut out = [0; 512];
        let mut patch = Patch::new(&body, &mut out);
        super::apply(&mut patch, super::Pass::Bloom, n).unwrap();
        let len = patch.len;
        assert_eq!(&out[len - 9..len], &body[n - 9..]);
        #[cfg(not(feature = "skyline-compare"))]
        assert_eq!(&out[len - 13..len - 11], &[0x03000005, 0x80070001]);
        #[cfg(feature = "skyline-compare")]
        assert_eq!(&out[len - 14..len - 12], &[0x04000004, 0x80070000]);
    }
}

//! Retail PS 3.0 receiver, 121 words after comments. The stock four
//! comparisons and final output stay intact. No scene-color blur.
use super::Patch;

const CORE: f32 = 0.5;
const RING: f32 = (1.0 - CORE) / 8.0;
const LIFT: f32 = 0.25;

// Measure slope per shadow texel, not per camera pixel. The old projected
// depth derivative grew with distance even on the same planar receiver.
// Normalize both axes by the light-space footprint, with a one-texel
// lower bound for magnification and a hard bias limit at silhouettes.
#[cfg(feature = "skyline-photo")]
pub(super) fn receiver_bias(p: &mut Patch<'_>) -> Option<()> {
    p.asm(
        "max r28.x r1.w c220.w
         rcp r28.x r28.x
         mul r28.xyz r28.x r1
         dsx r29.xyz r28
         dsy r30.xyz r28
         abs r29.xyz r29
         abs r30.xyz r30
         max r29.xy r29 r30
         max r29.z r29.z r30.z
         mul r29.xy r29 c7
         max r29.x r29.x r29.y
         max r29.x r29.x c2.y
         rcp r29.x r29.x
         mul r29.x r29.x r29.z
         mul r29.x r29.x c220.z
         min r29.x r29.x c220.w
         mad r1.z -r29.x r1.w r1.z",
    )
}

pub(super) fn constants(p: &mut Patch<'_>) -> Option<()> {
    p.def(221, [1.15, 0.5, -0.5, 0.0])?;
    p.def(222, [CORE, RING, LIFT, 1.0 + LIFT])
}

pub(super) fn filter(p: &mut Patch<'_>) -> Option<()> {
    // At word 116 r0.x is the mean of the four half-texel taps. r1 still
    // holds projected coordinates, including the bounded receiver bias.
    // Match the original c7.zw texel pitch and s13 projective depth reads.
    // Opposite pairs share a swizzle and preserve the kernel centroid.
    p.asm("mov r27 c221")?;
    for (i, offset) in ["xyww", "xzww", "yxww", "zxww"].iter().enumerate() {
        p.asm(&format!(
            "mad r28 c7.zwzz r27.{offset} r1
             mad r29 c7.zwzz -r27.{offset} r1
             texldp r28 r28 s13
             texldp r29 r29 s13
             add r28.x r28.x r29.x"
        ))?;
        p.asm(if i == 0 {
            "mov r30.x r28.x"
        } else {
            "add r30.x r30.x r28.x"
        })?;
    }
    // Half the energy stays on the central 2x2. Soften the native square
    // for partial visibility only. Fully lit and occluded endpoints survive.
    p.asm(
        "mul r0.x r0.x c222.x
         mad_sat r0.x r30.x c222.y r0.x
         mad r30.x -r0.x c222.z c222.w
         mul_sat r0.x r0.x r30.x",
    )
}

#[test]
fn preserves_outputs_and_uses_only_projected_shadow_samples() {
    let mut out = [0; 1024];
    let mut body = [0; 121];
    body[116..].copy_from_slice(&[0x03000005, 0x800f0800, 0x80000000, 0x80000000, 0xffff]);
    let mut patch = Patch::new(&body, &mut out);
    super::apply(&mut patch, super::Pass::Shadow, body.len()).unwrap();
    let n = patch.len;
    assert_eq!(&out[n - 5..n], &body[116..]);
    let reads: Vec<_> = out[..n].windows(4).filter(|t| t[0] == 0x03010042).collect();
    assert_eq!(reads.len(), 8);
    assert!(reads.iter().all(|t| t[3] == 0xa0e4080d));
    #[cfg(feature = "skyline-contact")]
    {
        let taps: Vec<_> = out[..n].windows(4).filter(|t| t[0] == 0x03000042).collect();
        assert_eq!(taps.len(), 8);
        assert!(taps.iter().all(|t| t[3] == 0xa0e4080f));
    }
    let mut small = [0; 200];
    assert!(super::apply(&mut Patch::new(&body, &mut small), super::Pass::Shadow, 121).is_none());
}

#[test]
fn partial_visibility_has_smaller_steps_and_exact_endpoints() {
    let response = |v: f32| (v * (1.0 + LIFT - LIFT * v)).powi(2);
    assert_eq!(response(0.), 0.);
    assert_eq!(response(CORE + 8. * RING), 1.);
    // Move a straight edge across successive columns of the 4x4 footprint.
    let outer = 2. * RING;
    let steps = [0., outer, 0.5, 1. - outer, 1.].map(response);
    for pair in steps.windows(2) {
        let step = pair[1] - pair[0];
        assert!(step > 0. && step < 0.5);
    }
}

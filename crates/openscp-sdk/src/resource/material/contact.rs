//! EA58, only the profiled city receiver and reflective facade layouts.
//! At word 32 the retail receiver has the depth UV in r0.xy. At 40
//! it reconstructs position as camera + v0 * r0.x. Use that same linear
//! distance and the same RGB unpack coefficients for the eight neighbours.
use super::Patch;

const GAIN: f32 = 100.;
const BIAS: f32 = 0.10;
const REJECT: f32 = 4.;
const STRENGTH: f32 = 0.18;

pub(super) fn depth_pairs(p: &mut Patch<'_>) -> Option<()> {
    p.def(218, [2., 0., 4., -4.])?;
    p.def(219, [1e-6, GAIN, BIAS, REJECT])?;
    p.def(223, [STRENGTH / 4., 1., 3., -2.])?;
    p.at(32)?;
    p.asm("mov r26.xy r0")?;
    p.at(40)?;
    // A depth ramp cancels between opposite taps. Fade to zero within
    // four pixels of the screen edge even if the sampler wraps.
    p.asm(
        "max r26.z r0.x c219.x
         rcp r26.z r26.z
         add r27.xy c223.y -r26
         min r27.xy r27 r26
         mul r27.xy r27 c0
         min r26.w r27.x r27.y
         add_sat r26.w r26.w c218.w
         mov r31.w c218.y",
    )?;
    // Two axial pairs and two longer diagonals, measured in receiver
    // pixels. No random rotation, extra texture binding or previous frame.
    for offset in ["xy", "yx", "zz", "zw"] {
        p.asm(&format!(
            "mov r27.xy c218.{offset}
             mul r27.xy r27 c0.zw
             add r28.xy r26 r27
             add r29.xy r26 -r27
             texld r28 r28 s15
             texld r29 r29 s15
             dp3 r30.x r28 c2.yzww
             dp3 r30.y r29 c2.yzww
             add r30.xy r0.x -r30
             mul r30.xy r30 r26.z
             add r31.x r30.x r30.y
             mad_sat r31.x r31.x c219.y -c219.z
             abs r30.xy r30
             max r31.y r30.x r30.y
             mul_sat r31.y r31.y c219.w"
        ))?;
        // Smoothstep the rejection, not the depth. Near contacts keep
        // their weight while distant silhouettes fade with zero slope.
        #[cfg(feature = "skyline-photo")]
        p.asm(
            // Ease both the onset of contact and the silhouette rejection.
            // The old linear contact term amplified quantized depth at the
            // toe during small camera moves. Pack both curves together.
            "mad r30.xy r31 c223.w c223.z
             mul r31.xy r31 r31
             mul r31.xy r31 r30",
        )?;
        p.asm(
            "mad r31.x -r31.x r31.y r31.x
             add r31.w r31.w r31.x",
        )?;
    }
    // r26.w survives the original projective comparisons and PCF loop.
    p.asm("mul r26.w r26.w r31.w")
}

pub(super) fn combine(p: &mut Patch<'_>) -> Option<()> {
    // The original last instruction squares visibility. Keep that output,
    // and never lift a fully shadowed receiver.
    p.asm(
        "mad r26.w -r26.w c223.x c223.y
           mul r0.x r0.x r26.w",
    )
}

pub(super) fn sky_fill(p: &mut Patch<'_>, light: &str) -> Option<()> {
    // Bound the building's indirect response only. Keep the separate
    // direct visibility (x), deferred lamps and global shadow pass intact.
    #[cfg(feature = "skyline-photo")]
    {
        super::building::soften(p, &format!("{light}.y"))
    }
    #[cfg(not(feature = "skyline-photo"))]
    {
        p.asm(&format!("mov_sat r31.xy {light}"))?;
        p.asm("mul r29.y r31.y r31.y")?;
        p.asm(&format!(
            "mad r31.y r29.y c221.w c221.z
             lrp r29.x r31.x c220.x r31.y
             mul {light}.y {light}.y r29.x"
        ))
    }
}

#[test]
fn receiver_rejects_planes_and_disconnected_silhouettes() {
    let pair = |a: f32, b: f32| {
        let t = (a.abs().max(b.abs()) * REJECT).min(1.);
        let falloff = if cfg!(feature = "skyline-photo") {
            t * t * (3. - 2. * t)
        } else {
            t
        };
        let x = ((a + b) * GAIN - BIAS).clamp(0., 1.);
        let contact = if cfg!(feature = "skyline-photo") {
            x * x * (3. - 2. * x)
        } else {
            x
        };
        contact * (1. - falloff)
    };
    for slope in [0., 0.001, 0.01, 0.1] {
        assert_eq!(pair(slope, -slope), 0.);
    }
    assert_eq!(pair(0.3, 0.), 0.);
    assert_eq!(pair(0., -0.02), 0.);
    assert!(pair(0., 0.02) > 0.9);
    assert_eq!(pair(0.02, 0.), pair(0., 0.02));
    assert!(pair(0., 0.005) < pair(0., 0.01));
    // Close-range recessed balcony (1.5 m at 10 m -> dZ/Z = 0.15) retains contact shade
    // instead of dropping abruptly to 0 at 15 m, while distant silhouettes (>= 0.25) reject.
    assert!(pair(0.15, 0.) > 0.30);
    #[cfg(feature = "skyline-photo")]
    {
        assert!(pair(0.02, 0.) > 0.95 && pair(0.24, 0.) < 0.03);
        assert!(pair(0., 0.002) < 0.03);
    }
}

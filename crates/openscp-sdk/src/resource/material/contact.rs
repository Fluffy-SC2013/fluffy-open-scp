//! EA58, only the profiled city receiver and reflective facade layouts.
//! At word 32 the retail receiver has the depth UV in r0.xy. At 40
//! it reconstructs position as camera + v0 * r0.x. Use that same linear
//! distance and the same RGB unpack coefficients for the eight neighbours.
use super::Patch;

const GAIN: f32 = 100.;
const BIAS: f32 = 0.10;
const REJECT: f32 = 10.;
const STRENGTH: f32 = 0.24;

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
    // Shadowed walls facing open sky retain their actual diffuse SH fill.
    // Preserve the old floor in sheltered corners. The direct, lamp,
    // emissive, reflection and interior terms have not been composed yet.
    #[cfg(not(feature = "skyline-photo"))]
    p.asm(&format!("mov_sat r31.xy {light}"))?;
    #[cfg(not(feature = "skyline-photo"))]
    p.asm("mul r29.y r31.y r31.y")?;
    // An indirect path needs both visible sky and an illuminated neighbour.
    // Weight the bounce v*(1-v) by v again so deep recesses stay sheltered.
    #[cfg(feature = "skyline-photo")]
    {
        p.asm(&format!(
            "mad_sat r29.y -{light}.y {light}.y {light}.y
         mad_sat r29.y r29.y {light}.y {light}.y
         mad r31.y r29.y c221.w c221.z
         lrp_sat r29.x {light}.x c220.x r31.y
         mul {light}.y {light}.y r29.x"
        ))
    }
    #[cfg(not(feature = "skyline-photo"))]
    p.asm(&format!(
        "mad r31.y r29.y c221.w c221.z
         lrp r29.x r31.x c220.x r31.y
         mul {light}.y {light}.y r29.x"
    ))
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
    assert_eq!(pair(0.2, 0.), 0.);
    assert_eq!(pair(0., -0.02), 0.);
    assert!(pair(0., 0.02) > 0.7);
    assert_eq!(pair(0.02, 0.), pair(0., 0.02));
    assert!(pair(0., 0.005) < pair(0., 0.01));
    #[cfg(feature = "skyline-photo")]
    {
        assert!(pair(0.02, 0.) > 0.89 && pair(0.09, 0.) < 0.03);
        let fill = |v: f32| v + v * v * (1. - v);
        assert!(fill(0.1) < 0.11 && fill(0.5) > 0.6);
        assert!(pair(0., 0.002) < 0.03);
        assert_eq!((fill(0.), fill(1.)), (0., 1.));
        assert!((1..=100).all(|i| fill((i - 1) as f32 / 100.) < fill(i as f32 / 100.)));
    }
}

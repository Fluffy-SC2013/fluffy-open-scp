//! AO receivers in the hash-matched building4CombinePS permutations.
//! c220.x is 1 in the building profile. Leave the normal and shader maps
//! intact: normal alpha also drives future glow, shader alpha mixes rooms.
use super::{Patch, contact};

pub(super) const AO_STRENGTH: f32 = 0.4;

// Visibility = lerp(1, visibility, strength). A fully occluded point
// retains 60% of its incident light, while darkness stays dark at night.
pub(super) fn soften(p: &mut Patch<'_>, channel: &str) -> Option<()> {
    p.asm(&format!(
        "mov r31.x c220.x
         lrp {channel} c222.w {channel} r31.x"
    ))
}

// Medium detail reads s13 later than reflective facades. Use the same
// y-only override just after texld. Low detail has no lightScalarSampler.
pub(super) fn ambient(p: &mut Patch<'_>, n: usize) -> Option<()> {
    let (sample, light) = match n {
        939 => (635, "r5"),
        973 => (847, "r7"),
        904 => (791, "r5"),
        942 => (829, "r5"),
        _ => return None,
    };
    p.at(sample + 4)?;
    contact::sky_fill(p, light)
}

// Replace only the scalar artistAO at the exterior multiply, after any
// abandoned-building exponent and wire calculation. Neither artistOpacity
// nor the direct/specular term is a visibility mask.
pub(super) fn exterior(p: &mut Patch<'_>, n: usize, gloss: usize) -> Option<()> {
    let (tail, channel) = match (n, gloss) {
        (906, 622) | (944, 549) => (61, "r0.x"),
        (875, 604) => (61, "r1.x"),
        (913, 531) => (61, "r2.w"),
        (939, 458) | (973, 555) => (57, "r0.x"),
        (904, 610) => (57, "r1.x"),
        (942, 537) => (57, "r2.w"),
        // The two 1268-word layouts use different AO registers.
        (1268, 839) | (1303, 877) => (52, "r3.w"),
        (1268, 842) | (1233, 804) => (52, "r1.w"),
        // The existing glass pass starts at n-38. The intervening
        // interior RGB multiply does not read or write r1.w.
        (1107, 790) | (1145, 828) | (1148, 831) | (1151, 834) | (1186, 869) => (38, "r1.w"),
        _ => return None,
    };
    p.at(n.checked_sub(tail)?)?;
    // Only the four low-detail variants lack s13. Use their baked AO
    // as the single shading layer. Never multiply the two masks together.
    if tail == 61 {
        soften(p, channel)
    } else {
        p.asm(&format!("mov {channel} c220.x"))
    }
}

// Reflective building4CombinePS. The retail body hash selects these sites,
// including the two distinct 1268-word layouts. Capture unwrapped atlas
// coordinates before the relief loops. Keep them in r18 (the ray uses
// r20..r28). Reuse the original top coverage after the outside-tile test.
pub(super) fn surface(p: &mut Patch<'_>, gloss: usize, palette: usize, tint: &str) -> Option<()> {
    let (uv, coord, blend, base, ctrl) = match gloss {
        839 => (234, "r3", 654, "r7", "r10"),
        831 => (222, "r3", 642, "r7", "r10"),
        877 => (275, "r4", 692, "r7", "r11"),
        869 => (263, "r7", 680, "r6", "r11"),
        804 => (228, "r3", 648, "r7", "r10"),
        790 => (210, "r3", 630, "r7", "r10"),
        842 => (269, "r4", 686, "r7", "r11"),
        828 => (251, "r7", 668, "r6", "r11"),
        834 => (257, "r7", 674, "r6", "r11"),
        _ => return None,
    };
    p.def(213, [420., 56., 1.7, 0.5])?;
    p.def(214, [0.0, 0.7548777, 0.5698403, 1.324718])?;
    p.def(215, [71.0, 0.35, 0.18, 0.76])?;
    p.def(216, [1.55, -2.15, 0.45, 0.16])?;
    p.def(217, [0.59, 0.55, 20., 0.30])?;
    p.def(209, [0.46, 0.09, 0.28, 0.13])?;
    p.at(uv)?;
    p.asm(&format!("mov r18.xy {coord}"))?;
    // Immediately after endif, before the atlas transform, y is the
    // normalized height in the opening. Preserve it for the sky gradient.
    p.at(uv + 204)?;
    p.asm(if ctrl == "r10" {
        "mov_sat r17.w r5.y"
    } else {
        "mov_sat r17.w r9.y"
    })?;
    p.at(blend)?;
    p.asm(&format!(
        "lrp r17.xyz r0.w r9 {base}
         lrp r16.xy r0.w r3.xw {ctrl}.xw
         mov r16.z r0.w"
    ))?;
    // At the palette site r16.x = recess depth and r16.y = opaque
    // fraction. Never write the mixed alpha, room opacity or glow masks.
    // Use the footprint of the continuous coordinate, not frac(uv) or
    // the displaced address: distant wall detail must converge under zoom.
    p.at(palette)?;
    p.asm(
        "dsx r15.xy r18
         dsy r15.zw r18.xyxy
         dp4 r15.x r15 r15
         mul r15.x r15.x c213.x
         mad_sat r15.y -r15.x c213.x c213.z
         mad_sat r15.z -r15.x c213.y c213.z",
    )?;
    // Two scales of bilinear value noise. Adjacent cells share edge
    // values, so the surface stays attached during camera motion.
    for (channel, scale) in [("x", "x"), ("y", "y")] {
        p.asm(&format!(
            "mul r28.xy r18 c213.{scale}
             frc r28.zw r28.xyxy
             add r28.xy r28 -r28.zw
             mul r28.xy r28 c214.yz
             add r28.x r28.x r28.y
             add r29 r28.x c214
             frc r29 r29
             mad r29 r29 r29 r29
             mul r29 r29 c215.x
             frc r29 r29
             lrp r26.xy r28.z r29.yw r29.xz
             lrp r19.{channel} r28.w r26.y r26.x"
        ))?;
    }
    // Lift one edge and shade the other using the decoded tangent normal.
    // The original texture defines the masonry, trim and panel positions.
    // Remove the granular finish on overlays using the true coverage in r16.z.
    // Darken recesses in albedo before sun, emissives and room compositing.
    p.asm(&format!(
        "add r19.xy r19 -c213.w
         mul r19.x r19.x r15.y
         mul r19.y r19.y r15.z
         mul r28.x r19.x c215.y
         mad r28.x r19.y c215.z r28.x
         mad r28.x -r16.z r28.x r28.x
         add r17.xy r17 -c213.w
         mul r17.xy r17 c216
         add r17.x r17.x r17.y
         max r17.x r17.x -c216.z
         min r17.x r17.x c216.z
         mad r28.x r17.x r15.z r28.x
         mad_sat r28.y r16.x c216.x -c216.w
         mad r28.x r28.y -c209.z r28.x
         add r28.x r28.x -c209.w
         mul r28.x r28.x r16.y
         max r28.x r28.x -c215.w
         dp3 r28.y {tint} c223
         mul r28.z r16.y c209.w
         lrp r26.xyz r28.z r28.y {tint}
         mad {tint}.xyz r26 r28.x r26"
    ))
}

// r2 is the real s6 environment sample. Broaden its response at grazing
// angles without inventing light at night: zero input weight remains zero.
// Keep bright interior pixels and avoid adding blue to neutral reflections.
pub(super) fn glazing(p: &mut Patch<'_>) -> Option<()> {
    p.asm(
        "mul r0.w r0.w r30.z
         min r0.w r0.w c218.z
         mad_sat r30.w r30.y c219.w c219.z
         mul r30.w r30.w r27.x
         mad r0.xyz r0 -r30.w r0
         mul_sat r28.x r0.w c217.z
         mul r28.x r28.x r27.x
         dp3_sat r28.y r0 c223
         add r28.y c220.x -r28.y
         mul r28.x r28.x r28.y
         mad r28.z r30.y c217.y c217.x
         mad r28.z -r17.w c209.x r28.z
         mad r28.z r19.y c209.y r28.z
         mul_sat r28.z r28.z r28.x
         add_sat r28.w c220.x -r0.w
         mad r0.w r28.w r28.z r0.w
         mul r28.z r28.z c217.w
         mad r0.xyz r0 -r28.z r0",
    )
}

#[test]
fn visibility_overrides_are_single_channel_and_bounded() {
    let body = [0u32; 1303];
    let mut out = [0u32; 1400];
    for (n, gloss, at, dst) in [
        (904, 610, 847, 0x80010001),
        (1268, 839, 1216, 0x80080003),
        (1268, 842, 1216, 0x80080001),
        (1107, 790, 1069, 0x80080001),
    ] {
        exterior(&mut Patch::new(&body[..n], &mut out), n, gloss).unwrap();
        assert_eq!(&out[at..at + 3], &[0x02000001, dst, 0xa00000dc]);
    }
    for (n, gloss, at, dst, src) in [
        (906, 622, 845, 0x80010000, 0x80000000),
        (944, 549, 883, 0x80010000, 0x80000000),
        (875, 604, 814, 0x80010001, 0x80000001),
        (913, 531, 852, 0x80080002, 0x80ff0002),
        (973, 0, 851, 0x80020007, 0x80550007),
    ] {
        let mut p = Patch::new(&body[..n], &mut out);
        if gloss == 0 {
            ambient(&mut p, n).unwrap();
        } else {
            exterior(&mut p, n, gloss).unwrap();
        }
        assert_eq!(&out[at..at + 3], &[0x02000001, 0x8001001f, 0xa00000dc]);
        assert_eq!(
            &out[at + 3..at + 8],
            &[0x04000012, dst, 0xa0ff00de, src, 0x8000001f]
        );
    }
    let mut p = Patch::new(&body, &mut out[..853]);
    assert!(ambient(&mut p, 973).is_none());
    assert!(exterior(&mut p, 1268, 0).is_none());
}

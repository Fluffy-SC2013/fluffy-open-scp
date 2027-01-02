//! AO receivers in the hash-matched building4CombinePS permutations.
//! c220.x is 1 in the building profile. Leave the normal and shader maps
//! intact: normal alpha also drives future glow, shader alpha mixes rooms.
use super::{Finish, Patch, contact};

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
pub(super) fn surface(
    p: &mut Patch<'_>,
    gloss: usize,
    palette: usize,
    tint: &str,
    finish: Finish,
) -> Option<()> {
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
    let mineral = finish == Finish::Mineral;
    let weathered = finish == Finish::Weathered;
    // Squared footprint limits for the two independent material scales.
    if mineral {
        p.def(213, [235., 1.4, 1.45, 0.5])?;
    } else {
        p.def(213, [420., 56., 1.7, 0.5])?;
    }
    p.def(214, [0.0, 0.7548777, 0.5698403, 1.324718])?;
    if mineral {
        p.def(215, [235., 235., 18., 9.])?;
        p.def(208, [0.57, 0.22, -0.17, 0.075])?;
        p.def(207, [-0.49, -0.16, 0.38, 0.65])?;
        // Diffuse backing attenuation, native specular gains and grain seed.
        p.def(206, [0.58, 0.51, 1.01, 71.])?;
        p.def(205, [0.024, 0.041, 0.064, 0.30])?;
    } else if weathered {
        p.def(215, [420., 420., 97., 9.])?;
        p.def(208, [0.68, 0.23, -0.22, 0.081])?;
        p.def(207, [-0.49, -0.16, 0.38, 0.76])?;
        p.def(206, [0.32, 0.10, -0.25, 71.0])?;
    } else {
        p.def(215, [71.0, 0.35, 0.18, 0.76])?;
    }
    if mineral {
        p.def(216, [2.25, -3.1, 0.47, 0.16])?;
    } else {
        p.def(216, [1.55, -2.15, 0.45, 0.16])?;
    }
    if mineral {
        // Facing reflection, Schlick gain, opening gradient, broad wall sheen.
        p.def(217, [0.34, 0.64, 0.18, 0.078])?;
        p.def(209, [0.41, 0.38, 0.48, 0.12])?;
    } else if weathered {
        p.def(217, [0.83, 0.61, 20., 0.32])?;
        p.def(209, [0.76, 0.42, 0.33, 0.13])?;
    } else {
        p.def(217, [0.59, 0.55, 20., 0.30])?;
        p.def(209, [0.46, 0.09, 0.28, 0.13])?;
    }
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
         lrp r16.xyw r0.w r3.xwwz {ctrl}.xwwz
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
    if mineral || weathered {
        return runoff(p, tint, mineral);
    }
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

// Hash grain and a vertical runoff grid together. Interpolate all four
// corners of the long streaks, fade both fields with the footprint, then
// use recess and opening height to vary the wash on exposed masonry.
// The top layer protects trim. Keep r19.xy alive for the window film.
fn runoff(p: &mut Patch<'_>, tint: &str, mineral: bool) -> Option<()> {
    p.asm(
        "mul r28 r18.xyxy c215
         frc r29 r28
         add r28 r28 -r29
         mul r28 r28 c214.yzyz
         add r28.xy r28.xz r28.yw
         add r26 r28.y c214
         frc r26 r26
         mad r26 r26 r26 r26
         mul r26 r26 c206.w
         frc r26 r26
         lrp r28.zw r29.z r26.xxyw r26.xxxz
         lrp r19.y r29.w r28.w r28.z",
    )?;
    if mineral {
        // Filter the fine octave too. Nearest-cell hashes turn into
        // conspicuous squares on close views of large atlas tiles.
        p.asm(
            "add r26 r28.x c214
             frc r26 r26
             mad r26 r26 r26 r26
             mul r26 r26 c206.w
             frc r26 r26
             lrp r28.zw r29.x r26.xxyw r26.xxxz
             lrp r19.x r29.y r28.w r28.z",
        )?;
    } else {
        p.asm(
            "frc r28.x r28.x
             mad r28.x r28.x r28.x r28.x
             mul r19.x r28.x c206.w
             frc r19.x r19.x",
        )?;
    }
    p.asm(
        "add r19.xy r19 -c213.w
         mul r19.xy r19 r15.yz",
    )?;
    if mineral {
        // The retail shader map stores specular strength in B and opacity
        // in A. Smoothly suppress the masonry finish on glossy opaque
        // panels. This is a finish estimate, not a material ID. Preserve
        // the palette RGB instead of uniformly mixing in gray.
        return p.asm(&format!(
            "mul_sat r16.w r16.w c215.w
             mul r16.w r16.w r16.w
             mul r16.w r16.w r16.y
             mul r28.x r19.y c209.x
             mad r28.x r19.x c209.y r28.x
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
             max r28.x r28.x -c207.w
             mad r28.x -r16.w r28.x r28.x
             mad {tint}.xyz {tint} r28.x {tint}"
        ));
    }
    p.asm(&format!(
        "mad_sat r28.y r16.x c216.x -c216.w
         mad r28.w r17.w c209.z c209.w
         mul r28.x r19.x c209.z
         mad r28.x -r19.y r28.w r28.x
         mad r28.x -r16.z r28.x r28.x
         add r17.xy r17 -c213.w
         mul r17.xy r17 c216
         add r17.x r17.x r17.y
         max r17.x r17.x -c216.z
         min r17.x r17.x c216.z
         mad r28.x r17.x r15.z r28.x
         mad r28.x r28.y -c209.z r28.x
         add r28.x r28.x -c209.w
         mul r28.x r28.x r16.y
         max r28.x r28.x -c207.w
         mad {tint}.xyz {tint} r28.x {tint}"
    ))
}

// At the direct-light multiply the diffuse sky is still separate. The
// direct RGB is already visibility * N.L * sunlight. Scale both lobes by
// the incident light level before s12 lamps, interiors or glow are added.
// sky_fill's soften() sets r31.x to 1 for every reflective layout. Both
// daylight and film reuse this value without another constant read.
pub(super) fn daylight(p: &mut Patch<'_>, gloss: usize, mineral: bool) -> Option<()> {
    // World normal from s14 at the native N.L instruction. It already
    // faces the visible side of a single-surface balcony or eave.
    let (light, normal) = match gloss {
        839 | 831 | 804 | 790 => ("c13", "r7"),
        877 | 869 | 842 => ("c14", "r6"),
        828 | 834 => ("c14", "r5"),
        _ => return None,
    };
    let (direct, sky) = match gloss {
        831 | 869 | 828 | 834 => ("mul r10.xyz r10 r28", "r8"),
        _ => ("mul r8.xzw r8 r28.xxyz", "r9"),
    };
    p.asm(&format!(
        "mov_sat r15.w {light}.y
         mad r28.xyz r15.w c208 r31.x
         {direct}
         mad r28.xyz r15.w c207 r31.x
         mul {sky}.xyz {sky} r28"
    ))?;
    if mineral {
        // The sky lookup can be black below the horizon. Approximate the
        // ground hemisphere before sky visibility and the exterior albedo
        // multiply. No floor on vertical walls, at night or on room lights.
        p.asm(&format!(
            "mul_sat r28.x -{normal}.z r15.w
             mad {sky}.xyz r28.x c222 {sky}"
        ))?;
    }
    Some(())
}

// The retail shader bends downward views upwards before the s6 fetch.
// Scale only that offset by opacity, leaving the real view ray on glass.
pub(super) fn pane_view(p: &mut Patch<'_>, gloss: usize) -> Option<()> {
    let (site, bend) = match gloss {
        839 | 877 => (gloss - 53, "r3.x"),
        790 | 828 | 834 => (gloss - 20, "r3.x"),
        831 | 869 => (gloss - 53, "r1.x"),
        804 | 842 => (gloss - 20, "r3.y"),
        _ => return None,
    };
    p.at(site)?;
    p.asm(&format!("mul {bend} {bend} r16.y"))
}

// Keep the retail sharp sun lobe, with higher gain on coated glass.
pub(super) fn clear_coat(p: &mut Patch<'_>, mask: &str, spec: &str) -> Option<()> {
    p.asm(&format!(
        "add_sat r27.x c220.x -{mask}
         mad r27.y r27.x c206.z c206.y
         mul {spec} {spec} r27.y"
    ))
}

// The final s6 coordinate is the reflected view vector. At n-14 the
// visibility-weighted N.L * sun RGB used by the retail specular MAD is
// still live. Use it for a broad rough-surface lobe on opaque texels only.
// Read the vector before the cube fetch overwrites r2 in two layouts.
pub(super) fn reflection(p: &mut Patch<'_>, n: usize, gloss: usize) -> Option<()> {
    let (ray, sun, direct) = match gloss {
        790 | 839 => ("r1.xzw", "c11", "r8.xzw"),
        804 => ("r2", "c11", "r8.xzw"),
        831 => ("r1.xzw", "c11", "r10"),
        842 => ("r2", "c12", "r8.xzw"),
        877 => ("r1.xzw", "c12", "r8.xzw"),
        828 | 834 | 869 => ("r1.xzw", "c12", "r10"),
        _ => return None,
    };
    p.at(n - 14)?;
    p.asm(&format!(
        "dp3_sat r26.x {ray} {sun}
         mul r26.x r26.x r26.x
         mul r26.x r26.x r26.x
         mul r26.y r26.x r26.x
         mul r26.y r26.y r26.y
         lrp r28.x r16.w r26.y r26.x
         mul r26.x r28.x r16.y
         mul r26.x r26.x c217.w
         mad r0.xyz {direct} r26.x r0
         mov r29.xyz {ray}
         mul r28.xy r19 r27.x
         mad r29.xy r28.yx c208.w r29
         mov r29.w r16.y
         texldl r2 r29 s6"
    ))?;
    // Replace the single implicit cube read. Discontinuous window normals
    // would otherwise select coarse mips even with negative sampler bias.
    // Mip 0 on glass with footprint-filtered pane waviness (zero on opaque
    // masonry/roofs), mip 1 on opaque surfaces. Keep linear cubemap response
    // (avoid squaring s6 which crushes midtone reflections into black blobs
    // and exaggerates cyan slabs) and preserve stock night/emissive compositing.
    p.skip(4)?;
    p.at(n - 6)?;
    p.asm(
        "mul r0.w r0.w r30.z
         min r0.w r0.w c218.z
         mul r28.y r27.x r15.w
         mad r28.x r30.y c217.y c217.x
         mad_sat r28.x -r17.w c217.z r28.x
         mad r28.x r30.x c218.x r28.x
         mad_sat r28.x r19.y c205.w r28.x
         lrp r26.z r28.y r28.x r0.w
         mov r0.w r26.z
         mul r28.z r28.y c206.x
         mad r0.xyz r0 -r28.z r0
         mad r0.xyz r28.y c205 r0",
    )
}

// Keep the native cube fetch, its derivatives and the other components of
// r1 (notably the environment strength). Only glass perturbs the direction.
pub(super) fn film(
    p: &mut Patch<'_>,
    n: usize,
    gloss: usize,
    mask: &str,
    spec: &str,
) -> Option<()> {
    p.asm(&format!(
        "add_sat r27.x c220.x -{mask}
         mad r27.y r30.y c219.y c219.x
         mad r27.y r27.x r27.y c220.x
         mul r30.z r30.z r27.y
         mad r27.z r27.x c218.x r31.x
         mul {spec} {spec} r27.z
         mul r19.xy r19 r27.x"
    ))?;
    p.at(n - 14)?;
    p.asm(match gloss {
        804 | 842 => "mad r2.xy r19.yx c208.w r2",
        _ => "mad r1.xz r19.yxx c208.w r1",
    })?;
    p.at(n - 6)?;
    p.asm(
        "mul r28.xyz r2 c206
           mad r2.xyz r28 r19.y r2",
    )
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

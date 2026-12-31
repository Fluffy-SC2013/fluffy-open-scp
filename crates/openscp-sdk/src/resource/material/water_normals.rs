//! WaterNormalMap is a live combination of four slope bands. Both retail
//! water paths used the same two s1 reads at 120*UV and 28*UV. Sample the
//! existing map in overlapping, independently oriented neighbourhoods.
//! Never jitter the height, foam, screen-space or shoreline coordinates.
use super::Patch;

pub(super) enum Path {
    Screen,
    Direct,
}

pub(super) fn sample(p: &mut Patch, path: Path) -> Option<()> {
    // (start, native tiling register, decoded normal destinations). Resume
    // at the original 0.8 * fine + coarse instruction in both programs.
    let (at, scale, fine, coarse) = match path {
        Path::Screen => (137, "c2", "r4", "r2"),
        Path::Direct => (60, "c0", "r1", "r0"),
    };
    p.def(218, [1., 0., -2., 3.])?;
    p.def(219, [0.1031, 0.11369, 0.13787, 0.09987])?;
    p.def(221, [19.19, -1., 2., 0.70])?;
    // The water vertex path supplies world.xy / 16384. Blend over a
    // wave packet (~25 m and ~32 m), not a whole 137 m or 585 m tile.
    // Counter-rotate the two lattices so their blend axes do not align.
    p.def(
        222,
        [16384. / (120. * 25.), 16384. / (28. * 32.), 5.17, -2.31],
    )?;
    p.def(223, [0.9238795, -0.38268343, 0.38268343, 0.])?;
    p.at(at)?;
    p.skip(22)?;
    band(p, scale, "x", "yy", fine)?;
    band(p, scale, "y", "zw", coarse)
}

fn band(p: &mut Patch, scale: &str, axis: &str, origin: &str, out: &str) -> Option<()> {
    // r6 = unwrapped UV. r7 = cubic weights along each axis. Hash the
    // integer vertex, never the pixel or frame. Adjacent cells share their
    // two edge samples, with zero derivative of the blend at both ends.
    let rotation = if axis == "x" { "yz" } else { "zy" };
    p.asm(&format!(
        "mul r6.xy v0 {scale}.{axis}
         mul r7.xy r6 c222.{axis}
         mul r8.xy r7.yx c223.{rotation}
         mad r7.xy r7 c223.x r8
         add r7.xy r7 c222.{origin}
         frc r8.xy r7
         add r7.xy r7 -r8
         add r9 r7.x c218.yxyx
         add r10 r7.y c218.yyxx
         mad r7.xy r8 c218.z c218.w
         mul r8.xy r8 r8
         mul r7.zw r8.xyxy r7.xyxy
         add r7.xy c218.x -r7.zwzw
         mul r7 r7.xzxz r7.yyww
         mul r11 r9 c219.x
         mad r11 r10 c219.y r11
         mul r12 r9 c219.z
         mad r12 r10 c219.w r12
         frc r11 r11
         frc r12 r12
         add r9 r11 c221.x
         add r10 r12 c221.x
         mul r9 r9 r10
         mul r13 r11 r9
         mul r14 r12 r9
         frc r13 r13
         frc r14 r14
         add r15 r11 r12
         mul r15 r15 r9
         frc r15 r15
         mad r15 r15 c221.z c221.y
         mul r15 r15 c221.w
         mad r16 r15 r15 c218.x
         rsq r16.x r16.x
         rsq r16.y r16.y
         rsq r16.z r16.z
         rsq r16.w r16.w
         mul r15 r15 r16
         mul r11 r6.x r16
         mad r11 -r6.y r15 r11
         add r11 r11 r13
         mul r12 r6.y r16
         mad r12 r6.x r15 r12
         add r12 r12 r14
         dsx r17.xy r6
         dsy r17.zw r6.xyxy
         mov r18 r17.yxwz
         mov r18.xz -r18
         mov r22.xyz c218.y"
    ))?;
    // Rotate the gradients as well as the UVs for a stable mip footprint.
    // Inverse-rotate the signed tangent normal before blending. The same
    // four transforms serve all pixels around a vertex, even across a seam.
    for i in ["x", "y", "z", "w"] {
        p.asm(&format!(
            "mov r19.x r11.{i}
             mov r19.y r12.{i}
             mul r21 r17 r16.{i}
             mad r21 r18 r15.{i} r21
             texldd r20 r19 s1 r21 r21.zwzw
             mad r20.xyz r20 c221.z c221.y
             mov r19.x r20.y
             mov r19.y -r20.x
             mul r20.xy r20 r16.{i}
             mad r20.xy r19 r15.{i} r20
             mad r22.xyz r20 r7.{i} r22"
        ))?;
    }
    // Independent slope samples lose variance under a weighted sum.
    // Compensate only the tangent components; leave the mean Z intact.
    // Fade the extra slope when a pixel spans a whole neighbourhood.
    p.asm(&format!(
        "dp4 r22.w r7 r7
         rsq r22.w r22.w
         abs r8 r17
         add r8.xy r8 r8.zwzw
         max r8.x r8.x r8.y
         mul r8.x r8.x c222.{axis}
         add_sat r8.x c218.x -r8.x
         mul r22.w r22.w r8.x
         mul {out}.xy r22 r22.w
         mov {out}.z r22.z"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_paths_replace_only_the_fixed_uv_reads() {
        for (path, n, at) in [(Path::Screen, 190, 137), (Path::Direct, 353, 60)] {
            let body: Vec<_> = (0..n).map(|i| 0xdead0000 + i as u32).collect();
            let mut buf = [0; 1400];
            let mut p = Patch::new(&body, &mut buf);
            sample(&mut p, path).unwrap();
            p.at(n).unwrap();
            let count = p.len;
            let code = &buf[..count];
            assert_eq!(&code[30..30 + at], &body[..at]);
            assert!(code.ends_with(&body[at + 22..]));
            assert!(!code.contains(&body[at]));
            assert_eq!(code.iter().filter(|&&w| w == 0x0500005d).count(), 8);
            assert_eq!(code.iter().filter(|&&w| w == 0xa0e40801).count(), 8);
        }
    }
}

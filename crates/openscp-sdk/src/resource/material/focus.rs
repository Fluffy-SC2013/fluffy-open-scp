//! City-only alternatives. The stock camera can disable its depth passes,
//! so the scene-color filter must also work without a bound depth texture.
use super::{Pass, Patch, bloom_constants, bloom_finish, body_hash, identify};

const INNER: f32 = 0.32;
const OUTER: f32 = 0.89;
const HORIZONTAL: f32 = 0.72;
const RADIUS: f32 = 6.0 / 1080.;
// Four rotated samples per vector pair. Stagger the three rings so
// bright window grids do not form rows of repeated highlights.
#[cfg(not(feature = "skyline-optics"))]
const DISK: [[f32; 4]; 6] = [
    [0.25, 0.12, -0.12, 0.25],
    [0.59, 0.06, -0.06, 0.59],
    [0.38, 0.46, -0.46, 0.38],
    [0.88, 0.23, -0.23, 0.88],
    [0.64, 0.64, -0.64, 0.64],
    [0.23, 0.88, -0.88, 0.23],
];

// Four quarter-turn orbits at different angles. With the center tap the
// mean squared radius stays within 1% of the previous 25-point disk.
#[cfg(feature = "skyline-optics")]
const DISK: [[f32; 4]; 4] = [
    [0.42, 0.05, -0.05, 0.42],
    [0.305, 0.59, -0.59, 0.305],
    [0.708, 0.40, -0.40, 0.708],
    [0.12, 0.96, -0.96, 0.12],
];

/// Match the complete retail programs after comments, using the same input
/// convention as material_profile. The reference flag only affects bloom.
pub fn focus_variant(body: &[u32], out: &mut [u32], reference: bool) -> usize {
    let mut p = Patch::new(body, out);
    match assemble(body, &mut p, reference, false) {
        Some(()) => p.len,
        None => 0,
    }
}

fn assemble(body: &[u32], p: &mut Patch<'_>, reference: bool, city: bool) -> Option<()> {
    let n = body.len();
    let scene = match n {
        40 | 184 if matches!(identify(body), Some(Pass::Bloom)) => true,
        84 if !reference && body_hash(body) == 0x0656ec41fe063575 => false,
        257 if !reference && body_hash(body) == 0xc3b80fc8a92f69c6 => false,
        _ => return None,
    };
    p.put(&[0xffff0300])?;
    p.def(217, [-2., 3., 0.72, 0.99996])?;
    p.def(218, [2., -1., HORIZONTAL, INNER])?;
    // Use alternating quarter-turn orbits for the city variant to keep
    // both scene programs within the existing 896-word device cache.
    let stride = if city { 2 } else { 1 };
    let taps = (1 + 4 * DISK.len().div_ceil(stride)) as f32;
    let norm = if scene && cfg!(feature = "skyline-optics") {
        taps
    } else {
        1. / taps
    };
    // Preserve the central focus zone, but keep city facades legible in
    // the outer field. Photo mode retains its full tilt-shift radius.
    let radius = if city { RADIUS * 0.25 } else { RADIUS };
    p.def(219, [1. / (OUTER - INNER), radius, norm, 0.000001])?;
    if scene {
        bloom_constants(p, !reference)?;
        for (i, vectors) in DISK.iter().enumerate() {
            p.def(211 + i as u32, *vectors)?;
        }
        // Both combiners have just fetched s0 into r0. Leave s1, the sun
        // exposure clamp, lens flare and the original alpha writes alone.
        p.at(if n == 40 { 19 } else { 43 })?;
        mask(p)?;
        disk(p, stride)?;
        bloom_finish(p, n, !reference)?;
    } else if n == 257 {
        // Maximum of miniColor near CoC and the decoded depth's far CoC,
        // immediately before the game's four level weights.
        p.at(219)?;
        mask(p)?;
        p.asm(
            "mad r27.y r2.w c217.x c217.y
             mul r2.w r2.w r2.w
             mul r2.w r2.w r27.y
             mul r2.w r2.w r26.x
             mul r2.w r2.w c217.z",
        )?;
    } else {
        // Adaptive composition. Keep the depth-derived CoC in r1.x before
        // the stock 3.03x alpha ramp and before r1 is reused as a texture.
        p.at(49)?;
        mask(p)?;
        p.asm(
            "mad r27.y r1.x c217.x c217.y
             mul r27.x r1.x r1.x
             mul r27.x r27.x r27.y
             mul r27.x r27.x r26.x",
        )?;
        // Use the same coverage for the premultiplied RGB and alpha.
        p.at(71)?;
        p.asm(
            "mul r0.x r27.x c217.z
             mad r27.y r0.y c217.x c217.y
             mul r0.y r0.y r0.y
             mul r0.y r0.y r27.y",
        )?;
    }
    p.at(n)
}

/// Apply to the verified scene combination only, before the HUD. Both optical
/// states start from their normal shader. Preserve the game's bloom and alpha
/// writes, including the flare and exposure limit in the long permutation.
#[cfg(feature = "skyline-photo")]
pub fn city_bloom(body: &[u32], out: &mut [u32], focus: bool) -> usize {
    if !matches!(body.len(), 40 | 184) || !matches!(identify(body), Some(Pass::Bloom)) {
        return 0;
    }
    let mut source = [0; 896];
    let len = if focus {
        let mut optic = Patch::new(body, &mut source);
        if assemble(body, &mut optic, false, true).is_none() {
            return 0;
        }
        optic.len
    } else {
        super::material_profile(body, &mut source, false)
    };
    if len < 10 {
        return 0;
    }
    let mut p = Patch::new(&source[..len], out);
    match illuminate(&mut p, len) {
        Some(()) => p.len,
        None => 0,
    }
}

#[cfg(feature = "skyline-photo")]
fn illuminate(p: &mut Patch<'_>, n: usize) -> Option<()> {
    p.at(1)?;
    p.def(204, [0.58, 0.73, 0.97, 1.0])?;
    p.def(205, [1.23, 1.12, 0.98, 1.80])?;
    p.def(206, [0.14, 1.80, 1.0, 0.050])?;
    p.def(207, [1.16, 1.035, 0.89, 0.99996])?;
    p.at(n - 9)?;
    // Separate cool indirect fill from warm exposed surfaces. Roll off
    // towards neutral white instead of clipping bright stucco and clouds.
    p.asm(
        "dp3_sat r20.x r0 c220
         mad_sat r20.y r20.x c206.y -c206.x
         mov r22.xyz c204
         lrp r21.xyz r20.y c205 r22
         add r20.z c204.w -r20.x
         mul_sat r20.z r20.z c205.w
         lrp r21.xyz r20.z r21 c204.w
         mul r22.xyz r0 r21
         dsx r23.xy v0
         dsy r23.zw v0.xyxy
         mov r24.xyz c221.y",
    )?;
    // Bounded local contrast on the original scene. Attenuate across
    // luminous edges to avoid a dark rim around lamps and the skyline.
    for offset in ["r23.xy", "-r23.xy", "r23.zw", "-r23.zw"] {
        p.asm(&format!(
            "add_sat r25.xy v0 {offset}
             min r25.xy r25 c207.w
             texld r26 r25 s0
             add r26.xyz r0 -r26
             dp3 r26.w r26 c220
             abs r26.w r26.w
             mad_sat r26.w -r26.w c206.y c206.z
             mad r24.xyz r26 r26.w r24"
        ))?;
    }
    p.asm(
        "mul r24.xyz r24 c206.x
         min r24.xyz r24 c206.w
         max r24.xyz r24 -c206.w
         mad r0.xyz r24 r20.z r22
         max r0.xyz r0 c221.y
         mov r22.w c204.w
         lrp r21.xyz r20.z c207 r22.w
         mul r1.xyz r1 r21",
    )?;
    p.at(n)
}

// Elliptical, shallow horizontal focus band. Zero slope at both ends and
// zero contribution in the center, even when a tall roof crosses the band.
fn mask(p: &mut Patch<'_>) -> Option<()> {
    p.asm(
        "mad r26.xy v0.xyxy c218.x c218.y
         mul r26.x r26.x c218.z
         mul r26.xy r26 r26
         add r26.x r26.x r26.y
         max r26.x r26.x c219.w
         rsq r26.x r26.x
         rcp r26.x r26.x
         add r26.x r26.x -c218.w
         mul_sat r26.x r26.x c219.x
         mad r26.y r26.x c217.x c217.y
         mul r26.x r26.x r26.x
         mul r26.x r26.x r26.y",
    )
}

// Symmetric multi-ring aperture. Convert a fraction of viewport height to
// isotropic UV offsets from the full-screen quad, including ultrawide modes.
// Clamp before sampling so a wrapping sampler cannot bleed across the frame.
fn disk(p: &mut Patch<'_>, stride: usize) -> Option<()> {
    // Grow the radius with w*(2-w) before blending at w. In 52-EA the
    // radius and opacity both started at w, leaving even quarter-frame
    // samples within half a pixel of the center tap at 1080p.
    p.asm(
        "dsx r28.x v0.x
         dsy r28.y v0.y
         abs r28.xy r28
         max r28.y r28.y c219.w
         rcp r28.z r28.y
         mul r28.xy r28 r28.z
         mul r28.xy r28 c219.y
         add r28.z c218.x -r26.x
         mul r28.z r28.z r26.x
         mul r28.xy r28 r28.z",
    )?;
    // Keep quad derivatives above the branch. Explicit level zero is safe
    // inside non-uniform control flow for this full-resolution scene input.
    #[cfg(feature = "skyline-optics")]
    p.asm(
        "if_gt r26.x c219.w
         mov r30.zw c221.y
         dp3_sat r29.w r0 c220
         mad r29.xyz r0 r29.w r0",
    )?;
    #[cfg(not(feature = "skyline-optics"))]
    p.asm("mov r29.xyz r0")?;
    for i in (211..211 + DISK.len()).step_by(stride) {
        for channels in ["xyxy", "zwzw"] {
            p.asm(&format!("mul r27.xy r28 c{i}.{channels}"))?;
            for offset in ["r27", "-r27"] {
                p.asm(&format!(
                    "add_sat r30.xy v0.xyxy {offset}
                     min r30.xy r30 c217.w"
                ))?;
                // w = 1 + saturate(luma), shared by all color channels.
                // r29.w sums just the variable term. Add the constant
                // term once below, without using the scene's alpha as a weight.
                #[cfg(feature = "skyline-optics")]
                p.asm(
                    "texldl r31 r30 s0
                     dp3_sat r31.w r31 c220
                     mad r29.xyz r31 r31.w r29
                     add r29 r29 r31",
                )?;
                #[cfg(not(feature = "skyline-optics"))]
                p.asm(
                    "texld r31 r30 s0
                     add r29.xyz r29 r31",
                )?;
            }
        }
    }
    #[cfg(feature = "skyline-optics")]
    p.asm(
        "add r29.w r29.w c219.z
         rcp r29.w r29.w
         mad r29.xyz r29 r29.w -r0
         mad r0.xyz r29 r26.x r0
         endif",
    )?;
    #[cfg(not(feature = "skyline-optics"))]
    // ps_3_0 rejects LRP when its destination aliases the final source.
    p.asm(
        "mad r29.xyz r29 c219.z -r0
         mad r0.xyz r29 r26.x r0",
    )?;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuous_focus_with_clear_center_and_gradual_edges() {
        let weight = |x: f32, y: f32| {
            let d = ((2. * x - 1.) * HORIZONTAL).hypot(2. * y - 1.);
            let t = ((d - INNER) / (OUTER - INNER)).clamp(0., 1.);
            t * t * (3. - 2. * t)
        };
        assert_eq!(weight(0.5, 0.5), 0.);
        assert_eq!(weight(0.35, 0.39), 0.);
        let quarter = weight(0.5, 0.25);
        assert!(quarter > 0.22 && RADIUS * 1080. * quarter * (2. - quarter) > 2.4);
        assert!(weight(0.5, 0.15) > 0.70);
        assert!(weight(0.5, 0.) > weight(0., 0.5));
        assert!(weight(0., 0.5) > 0.5);
        assert_eq!(weight(0., 0.), 1.);
        for i in 0..500 {
            let y = i as f32 / 1000.;
            let w = weight(0.5, y);
            assert!((w - weight(0.5, 1. - y)).abs() < 0.00001);
            let max_step = 0.003 / (OUTER - INNER) + 0.00001;
            assert!((0.0..max_step).contains(&(w - weight(0.5, y + 0.001))));
        }
    }

    #[cfg(feature = "skyline-optics")]
    #[test]
    fn aperture_is_isotropic_and_skips_reads_in_focus() {
        let mut moment = 0.;
        for [x, y, u, v] in DISK {
            assert_eq!([u, v], [-y, x]);
            let rr = x * x + y * y;
            assert!(rr < 1.);
            moment += 4. * rr;
        }
        assert!((moment / 17. - 0.521344).abs() < 0.005);
        let mut words = [0; 896];
        let mut patch = Patch::new(&[], &mut words);
        disk(&mut patch, 1).unwrap();
        let len = patch.len;
        let mut pc = 0;
        let mut reads = 0;
        let mut inside = false;
        while pc < len {
            let token = words[pc];
            match token & 0xffff {
                41 => {
                    assert!(!inside);
                    assert_eq!(token, 0x02010029);
                    inside = true;
                }
                43 => {
                    assert!(inside);
                    inside = false;
                }
                95 => {
                    assert!(inside);
                    reads += 1;
                }
                66 => panic!("implicit gradients in aperture"),
                91 | 92 => assert!(!inside),
                _ => {}
            }
            pc += 1 + ((token >> 24) & 15) as usize;
        }
        assert_eq!(pc, len);
        assert_eq!(reads, 16);
        assert!(!inside);
    }

    #[test]
    fn ignore_unrecognized_programs_and_bound_output() {
        for n in [40, 184, 84, 257] {
            let mut out = [7; 896];
            assert_eq!(focus_variant(&vec![0; n], &mut out, false), 0);
            assert_eq!(out, [7; 896]);
        }
        let mut tiny = [0; 32];
        assert!(disk(&mut Patch::new(&[], &mut tiny), 1).is_none());
    }
}

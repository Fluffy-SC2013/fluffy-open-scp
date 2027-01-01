// Water pass 0xc1fc03f06bc14219. Screen normal s14, packed depth s15,
// opaque HDR s12. No history, extra surfaces, or readback.
use super::Patch;
// Median band of the retail coast profile (4.42, 17.15, 29.22, 44.82,
// 58.64 m). The shelf influence halves here, then keeps falling offshore.
#[cfg(feature = "skyline-photo")]
const SHELF: [f32; 4] = [0.88, 1.55, 1.30, -1.0 / 29.22];
#[cfg(feature = "skyline-photo")]
const BASIN: [f32; 4] = [0.30, 0.38, 0.73, 1.80];

pub(super) fn ocean(p: &mut Patch, compact: bool) -> Option<()> {
    profile(p, compact, false)
}

/// Separate from the static profile. Only a host that supplies the wave
/// phases in c215 may request this variant. Keep a complete static fallback.
#[cfg(feature = "skyline-photo")]
pub fn ocean_variant(body: &[u32], out: &mut [u32], compact: bool) -> usize {
    if !matches!(super::identify(body), Some(super::Pass::Water)) {
        return 0;
    }
    let mut p = Patch::new(body, out);
    if p.put(&[0xffff0300])
        .and_then(|_| profile(&mut p, compact, true))
        .and_then(|_| p.at(body.len()))
        .is_none()
    {
        return 0;
    }
    p.len
}

#[cfg(feature = "skyline-photo")]
fn waves(p: &mut Patch) -> Option<()> {
    // r2 is the decoded, animated screen normal. Only use the three c215
    // clocks as temporal weights on this signal. A flat input stays flat at
    // every world position. No additional plane waves in the lighting pass.
    // t*(1-t*t) has matching value and slope at the clock wrap. Each weight
    // is bounded by 2/(3*sqrt(3)), so the height stays within 0.55 metres
    // for a unit normal. The native shore ramp fades both contributions.
    p.at(227)?;
    p.asm(
        "mov r9.xyz c215
         mad r9.xyz r9 c9.x c9.y
         mad r10.xyz -r9 r9 c7.z
         mul r9.xyz r9 r10
         mul r10.xy r2 r9
         add r8.y r10.x r10.y
         mul r8.y r8.y r26.w
         mul r10.x r8.y r9.z
         mad r2.xy r2 r10.x r2
         dp3 r9.w r2 r2
         max r9.w r9.w c221.x
         rsq r9.w r9.w
         mul r2.xyz r2 r9.w
         add r0.z r0.z r8.y",
    )
}

/// Extended host contract. c215.xy are normalized translations in the
/// two along-wave directions, z is crosswind, w is amplitude (0..1.5).
/// Keep ocean_variant for consumers of the original three phase clocks.
#[cfg(feature = "skyline-photo")]
pub fn swell_variant(body: &[u32], out: &mut [u32], compact: bool) -> usize {
    let mut p = Patch::new(body, out);
    let assemble = |p: &mut Patch| -> Option<()> {
        p.put(&[0xffff0300])?;
        super::swell::constants(p)?;
        match super::identify(body)? {
            super::Pass::Water => build(p, compact, true, true)?,
            super::Pass::Shallow => {
                p.def(220, [0.58, 0.94, 1.07, 0.76])?;
                super::water_normals::sample(p, super::water_normals::Path::Direct)?;
                p.at(90)?;
                super::swell::apply(p, true)?;
                super::shallow_finish(p)?;
            }
            _ => return None,
        }
        p.at(body.len())
    };
    if assemble(&mut p).is_some() { p.len } else { 0 }
}

fn profile(p: &mut Patch, compact: bool, animated: bool) -> Option<()> {
    build(p, compact, animated, false)
}

fn build(p: &mut Patch, compact: bool, animated: bool, _swell: bool) -> Option<()> {
    // This exact 688-word body uses r0..7 and c0..31. Reserve r8.x
    // across the native sky calculation and c216..217 for this pass only.
    #[cfg(feature = "skyline-photo")]
    {
        p.def(216, BASIN)?;
        p.def(217, SHELF)?;
    }
    // c218: coarse SSR t0, geometric step ratio, shoreline ramp (1/1.8m), max reflection cap.
    // c219: Fresnel floor, Fresnel span (0.055..0.92), calm SSR normal XY scale, upward R.z floor.
    // c220: shore refraction min/span, Beer-Lambert mix weight, SSR Fresnel floor / highlight shoulder slope.
    // c221: SSR min rel_diff, coarse thickness slope/bias, sky depth cutoff.
    // c222: refined thickness slope/bias, screen-edge fade rate, highlight shoulder threshold.
    // c223: Beer-Lambert base-2 extinction RGB, minimum positive ray_z factor (near-plane guard).
    p.def(218, [0.015, 1.50, 0.55, 0.92])?;
    p.def(
        219,
        [0.055, 0.865, if animated { 0.40 } else { 0.12 }, 0.015],
    )?;
    p.def(220, [0.20, 0.55, 0.85, 0.25])?;
    p.def(221, [0.001, 0.65, 0.15, 0.996])?;
    p.def(222, [0.12, 0.03, 12., 1.5])?;
    #[cfg(feature = "skyline-photo")]
    p.def(223, [-0.79, -0.23, -0.085, 0.05])?;
    #[cfg(not(feature = "skyline-photo"))]
    p.def(223, [-0.55, -0.20, -0.10, 0.05])?;
    p.defi(1, [14, 0, 0, 0])?;
    p.defi(2, [if compact { 2 } else { 4 }, 0, 0, 0])?;
    p.at(134)?;
    p.asm("mov r26.xy r0")?;
    p.at(214)?;
    p.asm("mul_sat r26.w r0.z c218.z")?;
    // Before the native foam bias (-1 m), r0.z is water height minus
    // the five-tap seabed height. Unlike the refracted view path r2.w,
    // this depth stays with the coast when the camera or waves move.
    #[cfg(feature = "skyline-photo")]
    p.asm(
        "max r8.x r0.z c5.w
         mul r8.x r8.x c217.w
         exp r8.x r8.x",
    )?;
    #[cfg(feature = "skyline-photo")]
    if _swell {
        p.at(227)?;
        super::swell::apply(p, false)?;
    } else if animated {
        waves(p)?;
    }
    // Save physical Schlick Fresnel from abs(N.V) into r27.w before the
    // legacy approximation overwrites r0.w.
    p.at(271)?;
    p.asm(
        "abs_sat r27.w r0.w
        add r27.w c7.z -r27.w
        mul r28.x r27.w r27.w
        mul r28.x r28.x r28.x
        mul r28.x r28.x r27.w
        mad r27.w r28.x c219.y c219.x",
    )?;
    // Keep r1.x = 1 so the native waterColor (r1.xzw = sky^2 * r1.x + spec)
    // stays un-premultiplied in the same HDR radiance units as s12 SSR hits.
    // The final native LRP then applies Fresnel (r1.y) once instead of twice.
    p.at(299)?;
    p.asm("mov r1.x c7.z")?;
    p.at(312)?;
    // Stock r4 = reflect(-r3, N) points downward (-R_reflect), clamping
    // cosTheta = sat(r4.z) to 0 (pink/yellow horizon haze) and inverting
    // cosGamma. Flip r4 to true upward +R_reflect for the Perez sky lookup.
    // For SSR, reflect r3 across a calm rippled normal and clamp R.z >= 0.015
    // so reflected rays stay strictly above the water plane (no seabed hits).
    p.asm(
        "mov r4.xyz -r4
        mul r28.xy r2 c219.z
        mov r28.z r2.z
        dp3 r28.w r28 r28
        max r28.w r28.w c221.x
        rsq r28.w r28.w
        mul r28.xyz r28 r28.w
        dp3 r28.w r3 r28
        add r28.w r28.w r28.w
        mad r27.xyz r28 -r28.w r3
        max r27.z r27.z c219.w
        dp3 r28.w r27 r27
        max r28.w r28.w c221.x
        rsq r28.w r28.w
        mul r27.xyz r27 r28.w
        mov r28.xyz c2
        add r29.xyz c4 -r28
        add r30.xyz c1 -r28
        add r31.xyz c3 r28
        mul r31.xyz r31 c5.x
        dp3 r28.x r31 r31
        max r28.x r28.x c221.x
        rsq r28.x r28.x
        dp3 r28.y r27 r31
        mul r28.z r28.x r28.y
        rcp r28.w r28.x
        dp3 r31.x r29 r29
        dp3 r31.y r30 r30
        max r31.xy r31 c221.x
        rcp r31.x r31.x
        rcp r31.y r31.y
        dp3 r28.x r27 r29
        dp3 r28.y r27 r30
        mul r28.xy r28 r31
        add r27.xy r26 -c5.x
        mul r27.xy r27 r28.z
        mad r27.xy r28 r28.w -r27
        mov r27.z r28.z",
    )?;
    // Restrict refraction UV displacement near shore while keeping the
    // native rejection of foreground samples in front of the water.
    p.at(559)?;
    p.asm(
        "mad r28.x r26.w c220.y c220.x
        lrp r2.xy r28.x r2 r26",
    )?;
    p.at(580)?;
    p.asm("mov r26.z r2.x")?;
    // Softly shoulder only extreme specular fireflies (> 1.5) without
    // darkening or color-tinting the true sky reflection.
    p.at(606)?;
    p.asm(
        "max r28.x r1.x r1.z
        max r28.x r28.x r1.w
        add r28.y r28.x -c222.w
        max r28.y r28.y c5.w
        mul r28.y r28.y c220.w
        add r28.y r28.y c7.z
        rcp r28.y r28.y
        mul r1.xzw r1 r28.y
        mul r28.x r26.w c220.w
        add r28.x c7.z -r28.x
        mul_sat r0.z r0.z r28.x",
    )?;
    p.at(660)?;
    // Grade the in-scattered basin light only. r5 is the native sky
    // before squaring or adding sun glints. Fade with its HDR energy at
    // dusk, retaining a night floor. r26.w protects the foam fringe.
    #[cfg(feature = "skyline-photo")]
    p.asm(
        "mov r30.xyz c217
         lrp r30.xyz r8.x r30 c216
         dp3_sat r30.w r5 r5
         mad_sat r30.w r30.w c216.w c216.y
         mul r30.xyz r30 r30.w
         lrp r30.xyz r26.w r30 c7.z
         mul r30.xyz r30 -c31",
    )?;
    // The optical path and the near-shore foam follow the same height.
    // Modulate only in-scattered radiance, leaving HDR reflections intact.
    #[cfg(feature = "skyline-photo")]
    if animated {
        p.asm(
            "add r2.w r2.w r8.y
             mul r8.z r8.y c21.w
             mad r30.xyz r30 r8.z r30",
        )?;
    }
    // Physical coastal Beer-Lambert transmission through the positive water
    // column, followed by 14-step geometric coarse SSR + 4-step binary search
    // in dimensionless relative depth (immune to 1/z_water collapse).
    p.asm(
        "max r28.w r2.w c5.w
        mul r28.xyz r28.w c223
        exp r28.x r28.x
        exp r28.y r28.y
        exp r28.z r28.z",
    )?;
    #[cfg(feature = "skyline-photo")]
    p.asm("lrp r29.xyz r28 r2 r30")?;
    #[cfg(not(feature = "skyline-photo"))]
    p.asm("lrp r29.xyz r28 r2 -c31")?;
    // A glint alone vanishes away from the sun. Let the same wave slope
    // modulate transmitted light on the sun-facing side, before foam and
    // reflections. Bound both extremes, including a 150% swell request.
    #[cfg(feature = "skyline-photo")]
    if _swell {
        p.asm(
            "mul r9.xy r20 c11
             add r9.x r9.x r9.y
             mad r9.x r20.z c209.z -r9.x
             add_sat r9.x r9.x c209.w
             add r9.x r9.x -c209.w
             mad r29.xyz r29 r9.x r29",
        )?;
    }
    p.asm(
        "lrp r28.xyz c220.z r29 r3
        mov r3.xyz r28
        mov r31.xyz c5.w
        max r28.x r26.z c9.w
        rcp r28.x r28.x
        mul r31.w c22.y r28.x
        mov r30.x c218.x
        mov r30.y c5.w
        rep i1
          mad r28.z r27.z r30.x c7.z
          max r28.w r28.z c223.w
          rcp r28.w r28.w
          mul r28.w r28.w r30.x
          mad r28.xy r27 r28.w r26
          texld r29 r28 s15
          dp3 r29.x r29 c27.yzww
          mad r29.y -r29.x r31.w r28.z
          add r29.z r29.y -c221.x
          mad r29.w r28.z c221.y c221.z
          add r29.w r29.w -r29.y
          min r29.z r29.z r29.w
          add r29.w c221.w -r29.x
          min r29.z r29.z r29.w
          add r29.w r28.z -c223.w
          min r29.z r29.z r29.w
          add r28.zw c7.z -r28.xyxy
          min r28.xy r28 r28.zwzw
          min r28.x r28.x r28.y
          min r29.z r29.z r28.x
          add r29.w c5.x -r31.z
          min r29.z r29.z r29.w
          cmp r31.x r29.z r30.y r31.x
          cmp r31.y r29.z r30.x r31.y
          cmp r31.z r29.z c7.z r31.z
          mov r30.y r30.x
          mul r30.x r30.x c218.y
        endrep
        rep i2
          add r30.x r31.x r31.y
          mul r30.x r30.x c5.x
          mad r28.z r27.z r30.x c7.z
          max r28.w r28.z c223.w
          rcp r28.w r28.w
          mul r28.w r28.w r30.x
          mad r28.xy r27 r28.w r26
          texld r29 r28 s15
          dp3 r29.x r29 c27.yzww
          mad r29.y -r29.x r31.w r28.z
          add r29.z r29.y -c221.x
          add r29.w c221.w -r29.x
          min r29.z r29.z r29.w
          cmp r31.y r29.z r30.x r31.y
          cmp r31.x r29.z r31.x r30.x
        endrep
        mad r28.z r27.z r31.y c7.z
        max r28.w r28.z c223.w
        rcp r28.w r28.w
        mul r28.w r28.w r31.y
        mad r28.xy r27 r28.w r26
        texld r29 r28 s15
        dp3 r29.x r29 c27.yzww
        mad r29.y -r29.x r31.w r28.z
        mad r29.z r28.z c222.x c222.y
        add r29.w r29.z -r29.y
        rcp r29.z r29.z
        mul r29.w r29.w r29.z
        mul_sat r29.w r29.w c9.x
        mul_sat r29.z r29.y c8.w
        mul r29.w r29.w r29.z
        add r29.z c221.w -r29.x
        mul_sat r29.z r29.z c8.w
        mul r29.w r29.w r29.z
        add r28.zw c7.z -r28.xyxy
        min r30.xy r28 r28.zwzw
        min r30.x r30.x r30.y
        mul_sat r30.x r30.x c222.z
        mul r29.w r29.w r30.x
        mul r31.z r31.z r29.w
        mul r31.z r31.z r26.w
        mul r31.z r31.z c218.w
        texld r29 r28 s12
        lrp r29.xyz r31.z r29 r1.xzww
        mov r1.xzw r29.xxyz
        mul r30.y r31.z c220.w
        max r1.y r27.w r30.y
        min r1.y r1.y c218.w",
    )?;
    Some(())
}

#[cfg(all(test, feature = "skyline-photo"))]
#[test]
fn wave_pass_has_bounded_displacement_and_two_ssr_profiles() {
    let body = [0; 688];
    let mut dst = [0; 1700];
    assert_eq!(ocean_variant(&body, &mut dst, false), 0);
    for compact in [true, false] {
        let mut p = Patch::new(&body, &mut dst);
        p.put(&[0xffff0300]).unwrap();
        profile(&mut p, compact, true).unwrap();
        p.at(body.len()).unwrap();
        let count = p.len;
        assert!(count < 1600);
        // The lighting pass must not regenerate a periodic wave lattice.
        assert!(!dst[..count].contains(&0x02000025));
    }
    for i in 0..=256 {
        let t = i as f32 / 128. - 1.;
        let pulse = t * (1. - t * t);
        assert!(pulse.abs() * std::f32::consts::SQRT_2 < 0.55);
    }
}

#[cfg(all(test, feature = "skyline-photo"))]
#[test]
fn shelf_keeps_depth_bands_and_dusk_without_changing_shore() {
    let gain = |depth: f32, sky_energy: f32| {
        let shelf = (depth.max(0.) * SHELF[3]).exp2();
        let light = (sky_energy * BASIN[3] + BASIN[1]).clamp(0., 1.);
        let shore = (depth * 0.55).clamp(0., 1.);
        [0, 1, 2].map(|i| {
            let color = BASIN[i] + shelf * (SHELF[i] - BASIN[i]);
            1. + shore * (light * color - 1.)
        })
    };
    for energy in [0., 0.1, 1.] {
        assert_eq!(gain(-1., energy), [1.; 3]);
        assert_eq!(gain(0., energy), [1.; 3]);
        let bands = [4.42, 17.15, 29.22, 44.82, 58.64, 110.].map(|d| gain(d, energy));
        for pair in bands.windows(2) {
            let [a, b] = pair else { unreachable!() };
            assert!(a[1] > b[1] && b[1] > 0.);
            assert!(a[2] / a[1] < b[2] / b[1]);
        }
    }
    assert!(gain(29.22, 0.)[1] < gain(29.22, 0.1)[1]);
    assert!(gain(29.22, 0.1)[1] < gain(29.22, 1.)[1]);
}

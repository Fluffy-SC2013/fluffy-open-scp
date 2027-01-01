//! Wind-advected height and analytic slopes. The two directions use different
//! aspect ratios, cell sizes and speeds. The 1024-cell wrap is shared with
//! the host clock, outside the playable area even on the smaller band.
use super::Patch;

// World X and Y projected onto along/across axes (cells/metre), amplitude
// in metres. The first band survives minification of the detail texture.
const BANDS: [[f32; 4]; 2] = [[0.023, 0.012, 0.010, 1.15], [0.056, -0.025, 0.024, 0.46]];

pub(super) fn constants(p: &mut Patch) -> Option<()> {
    p.def(206, [1., 0., -2., 3.])?;
    p.def(207, [113., 97., 157., 163.])?;
    p.def(208, [1024., 1. / 1024., 19.19, 6.])?;
    p.def(209, [2., -1., 0.12, 0.5])?;
    for (index, [x, y, width, height]) in BANDS.into_iter().enumerate() {
        let ratio = width / x.hypot(y);
        let reg = 210 + index as u32 * 2;
        p.def(reg, [x, -y * ratio, height, 0.])?;
        p.def(reg + 1, [y, x * ratio, height, 0.])?;
    }
    Some(())
}

pub(super) fn apply(p: &mut Patch, direct: bool) -> Option<()> {
    // c215.xy advance the two fields, z is crosswind, w is swell gain.
    // Accumulate (dH/dx, dH/dy, H). Do not displace projected coastline UVs.
    p.asm("mov r20.xyz c206.y")?;
    for (dx, dy, clock) in [("c210", "c211", "xz"), ("c212", "c213", "yz")] {
        p.asm(&format!(
            "mul r9.xy v1.x {dx}
             mad r9.xy v1.y {dy} r9
             mov r10.xy c215.{clock}
             mad r9.xy -r10 c208.x r9
             dsx r10.xy r9
             dsy r11.xy r9
             abs r10.xy r10
             abs r11.xy r11
             add r10.xy r10 r11
             max r9.w r10.x r10.y
             add_sat r9.w c206.x -r9.w
             mul r9.w r9.w {dx}.z
             frc r10.xy r9
             add r9.xy r9 -r10
             add r11 r9.x c206.yxyx
             add r12 r9.y c206.yyxx
             mul r11 r11 c208.y
             mul r12 r12 c208.y
             mul r13 r11 c207.x
             mad r13 r12 c207.y r13
             mul r14 r11 c207.z
             mad r14 r12 c207.w r14
             frc r13 r13
             frc r14 r14
             add r11 r13 c208.z
             add r12 r14 c208.z
             mul r11 r11 r12
             add r12 r13 r14
             mul r11 r11 r12
             frc r11 r11
             mad r11 r11 c209.x c209.y
             mad r12.xy r10 c206.z c206.w
             mul r13.xy r10 r10
             mul r12.xy r12 r13
             add r13.xy r10 -r13
             mul r13.xy r13 c208.w
             lrp r14.xy r12.x r11.yw r11.xz
             lrp r16.z r12.y r14.y r14.x
             add r15.xy r11.yw -r11.xz
             lrp r16.x r12.y r15.y r15.x
             add r16.y r14.y -r14.x
             mul r15.xy r16 r13
             mov r15.z c206.y
             dp3 r16.x r15 {dx}
             dp3 r16.y r15 {dy}
             mad r20.xyz r16 r9.w r20"
        ))?;
    }
    let n = if direct { "r1" } else { "r2" };
    if !direct {
        // r0.z is depth minus the retail foam bias. Fade in over 8.3 m.
        p.asm("mul_sat r9.w r0.z c209.z\nmul r20.xyz r20 r9.w")?;
    }
    p.asm(&format!(
        "mul r20.xyz r20 c215.w
         add {n}.xy {n} -r20
         dp3 r9.w {n} {n}
         max r9.w r9.w c208.y
         rsq r9.w r9.w
         mul {n}.xyz {n} r9.w"
    ))?;
    if !direct {
        p.asm("mov r8.y r20.z\nadd r0.z r0.z r8.y")?;
    }
    Some(())
}

#[cfg(test)]
#[test]
fn height_and_slope_bounds_cover_the_maximum_gain() {
    let mut height = 0.;
    let mut slope = 0.;
    for [x, y, width, amplitude] in BANDS {
        height += amplitude;
        // Cubic interpolation derivative <= 1.5, corner difference <= 2.
        slope += x.hypot(y).hypot(width) * 3. * amplitude;
        assert!(1024. / x.hypot(y) > 8192.);
    }
    assert!(height * 1.5 < 2.5 && slope * 1.5 < 0.30);
}

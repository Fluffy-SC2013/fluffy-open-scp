//! The ground sampler s4 packs unrelated terrain materials on cube faces.
//! On 9On12 a filter footprint straddling a face imports a different terrain.
//! Only called after the complete retail hash match in material::identify.
use super::{Patch, nature::Surface};

type Layout = &'static [&'static str];

// Destination masks of the retail FRC / MAD / MUL c18.x sequences, in order.
// The high profile packs two different texture scales into r9.xy and r9.zw.
pub(super) fn layout(surface: Surface) -> Option<Layout> {
    match surface {
        Surface::Region(_, _, 905, _) => Some(&["r9", "r5.xyz", "r8.xy", "r9.xyz"]),
        Surface::Region(_, _, 778, _) => Some(&["r7.xyz", "r2.zw"]),
        Surface::Region(_, _, 748, _) => Some(&["r7.xyz", "r2.xz"]),
        Surface::Minimum(..) => Some(&["r0.yz"]),
        _ => None, // Crown and grass detail passes don't use the terrain cube.
    }
}

fn tile(p: &mut Patch, pos: usize, dst: &str) -> Option<()> {
    let (reg, mask) = dst.split_once('.').unwrap_or((dst, "xyzw"));
    // Measure before FRC. Across a wrap, the derivatives of the wrapped
    // coordinates instead suggest a whole tile per pixel (coarsest mip).
    p.at(pos)?;
    p.asm(&format!(
        "dsx r26 {dst}
         dsy r27 {dst}
         mul r26 r26 r26
         mad r26 r27 r27 r26
         add r27.x r26.x r26.y"
    ))?;
    // The two screen-space gradients give an upper bound f on the UV
    // footprint. Reserve one texel of the coarser trilinear level per side:
    // gain = 1/(1+2*f). Keep c18.x for the original top-mip inset.
    let gain = match mask {
        "xyzw" => {
            p.asm("add r27.y r26.z r26.w")?;
            "r28.xxyy"
        }
        "xyz" => {
            p.asm("add r27.x r27.x r26.z")?;
            "r28.x"
        }
        _ => "r28.x",
    };
    p.asm(
        "max r27.x r27.x c222.w
           rsq r27.x r27.x
           rcp r27.x r27.x
           mad r28.x r27.x c222.y c222.z
           rcp r28.x r28.x",
    )?;
    if mask == "xyzw" {
        p.asm(
            "max r27.y r27.y c222.w
               rsq r27.y r27.y
               rcp r27.y r27.y
               mad r28.y r27.y c222.y c222.z
               rcp r28.y r28.y",
        )?;
    }
    // Mirror alternate tiles, keeping the original scale and tile origins.
    // FRC and MAD already compute 2*frac(t)-1. Leave other lanes intact.
    p.asm(&format!("mul {dst} {reg} c222.x"))?;
    p.at(pos + 8)?;
    p.asm(&format!(
        "abs {dst} {reg}
         mad {dst} {reg} -c222.y c222.z
         mul {dst} {reg} {gain}"
    ))
}

pub(super) fn protect(src: &[u32], out: &mut [u32], layout: Layout) -> Option<usize> {
    if src.first() != Some(&0xffff0300) || layout.is_empty() {
        return None;
    }
    let mut p = Patch::new(src, out);
    p.at(1)?;
    p.def(222, [0.5, 2.0, 1.0, 1e-16])?;
    let mut at = 1;
    let mut targets = layout.iter();
    while at < src.len() - 1 {
        let op = src[at];
        if op == 0x02000013 {
            let inst = src.get(at..at + 12)?;
            let dst = *targets.next()?;
            if inst[3] != 0x04000004
                || inst[4] != inst[1]
                || inst[8] != 0x03000005
                || inst[11] != 0xa0000012
                || (inst[1] & !0x00200000) != super::patch::operand(dst, true)?
            {
                return None;
            }
            tile(&mut p, at, dst)?;
        }
        at += 1 + ((op >> 24) & 15) as usize;
    }
    if at + 1 != src.len() || src[at] != 0xffff || targets.next().is_some() {
        return None;
    }
    p.at(src.len())?;
    Some(p.len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_layout_and_budget_are_checked_before_sampling() {
        for &(surface, count) in &[
            (Surface::Minimum(126, 217), 1),
            (Surface::Region(393, 482, 748, 791), 2),
            (Surface::Region(423, 512, 778, 821), 2),
            (Surface::Region(423, 512, 905, 948), 4),
        ] {
            let layout = layout(surface).unwrap();
            assert_eq!(layout.len(), count);
            let mut src = vec![0xffff0300];
            for dst in layout {
                let mask = super::super::patch::operand(dst, true).unwrap();
                let reg = 0x80e40000 | (mask & 31);
                src.extend([
                    0x02000013, mask, reg, 0x04000004, mask, reg, 0xa0000009, 0xa0550009,
                    0x03000005, mask, reg, 0xa0000012,
                ]);
            }
            src.push(65535);
            let mut out = [0; 512];
            let n = protect(&src, &mut out, layout).unwrap();
            assert_eq!(out[n - 1], 65535);
            assert!(n - src.len() <= 6 + count * 88);
            assert!(protect(&src, &mut out[..n - 1], layout).is_none());
            assert!(protect(&src[..src.len() - 1], &mut out, layout).is_none());
            src[12] ^= 1; // changed texture inset
            assert!(protect(&src, &mut out, layout).is_none());
        }
        assert!(layout(Surface::Grass(193, 367, 566)).is_none());
        assert!(layout(Surface::Crown(492, "c10", 532, "r2")).is_none());
    }
}

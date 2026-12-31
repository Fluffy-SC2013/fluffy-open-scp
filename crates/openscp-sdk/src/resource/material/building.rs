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

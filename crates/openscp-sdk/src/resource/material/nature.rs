//! City materials from the four 40212004 quality tiers. DBUG names in
//! 40212002 distinguish treeParticleCommonLightPS from impostor data views,
//! shadow/depth, people, traffic, and the terrain control/contour passes.
use super::Patch;

#[cfg(feature = "skyline-photo")]
mod blades;

#[derive(Clone, Copy)]
pub(super) enum Surface {
    // N.H site, sun constant, RGB output site, specular register.
    Crown(usize, &'static str, usize, &'static str),
    // Forest lighting, patch noise, albedo and tree shadow sites.
    Region(usize, usize, usize, usize),
    Grass(usize, usize, usize),
    Minimum(usize, usize),
}
use Surface::*;

const PROFILES: &[(usize, u64, Surface)] = &[
    (545, 0x1941d09f4c62ffd2, Crown(492, "c10", 532, "r2")),
    (648, 0x13e99aa31ba4968b, Crown(554, "c18", 594, "r2")),
    (502, 0xac3a9633401810de, Crown(372, "c10", 496, "r0")),
    (605, 0x0cde655a004f82a0, Crown(518, "c18", 558, "r0")),
    (545, 0x6a131b693e67a872, Crown(492, "c10", 532, "r2")),
    (648, 0xea55c77838c2ed60, Crown(554, "c18", 594, "r2")),
    (502, 0x49fe78b9782b2ebe, Crown(372, "c10", 496, "r0")),
    (605, 0x73fc8ff45aa626c0, Crown(518, "c18", 558, "r0")),
    (817, 0x9ec102f0147b8260, Region(393, 482, 748, 791)),
    (847, 0xf08f82c9eeed509c, Region(423, 512, 778, 821)),
    (974, 0x1e7f74a59f60a096, Region(423, 512, 905, 948)),
    (583, 0x79b7e2aad9e231dc, Grass(193, 367, 566)),
    (609, 0x8df1964e9141719d, Grass(199, 373, 592)),
    (341, 0x60e4f72f78131fe7, Minimum(126, 217)),
    (367, 0x33fb4385f3a32c49, Minimum(132, 223)),
];

pub(super) fn candidate(words: usize) -> bool {
    PROFILES.iter().any(|p| p.0 == words)
}
pub(super) fn lookup(words: usize, hash: u64) -> Option<Surface> {
    PROFILES
        .iter()
        .find(|p| (p.0, p.1) == (words, hash))
        .map(|p| p.2)
}

// Reduce chroma in linear light, lift shaded pigment more than bright tips.
// The lift is multiplicative. With the sun and sky off this emits no light.
fn pigment(p: &mut Patch, rgb: &str) -> Option<()> {
    p.asm(&format!(
        "dp3_sat r30.x {rgb} c218
         add r29.xyz r30.x -{rgb}
         mad {rgb}.xyz r29 c218.w {rgb}
         mad r30.y r30.x c219.x c219.y
         mul {rgb}.xyz {rgb} r30.y"
    ))
}

pub(super) fn apply(p: &mut Patch, surface: Surface) -> Option<()> {
    #[cfg(feature = "skyline-photo")]
    if let Grass(noise, base, shadow) = surface {
        return blades::apply(p, noise, base, shadow);
    }
    p.def(218, [0.2126, 0.7152, 0.0722, 0.16])?;
    p.def(219, [-0.34, 1.27, 0.33, 1.0])?;
    if let Crown(dot, sun, output, spec) = surface {
        // Use the unpacked normal before it is recycled for Schlick.
        // Back-lit leaf edges get a small warm transmission term, modulated
        // by existing diffuse light. Preserve seasonal HSV, fade and oDepth.
        p.def(220, [0.34, 0.26, 0.12, 0.0])?;
        p.at(dot)?;
        p.asm(&format!(
            "dp3_sat r31.x r2 -{sun}
             dp3 r31.y r2 c2
             abs_sat r31.y r31.y
             add r31.y c219.w -r31.y
             mul r31.x r31.x r31.y"
        ))?;
        p.at(output)?;
        pigment(p, "r1")?;
        return p.asm(&format!(
            "mul r30.xyz r1 c220
             mad r1.xyz r30 r31.x r1
             mul {spec}.xyz {spec} c219.z"
        ));
    }
    // Reuse the terrain's world-anchored patchiness sample. A second
    // frequency comes from the same mip-filtered noise field, without a
    // screen-space pattern or modifying the eco, road or water masks.
    p.def(220, [0.42, 0.26, 0.66, 3.73])?;
    // Keep the authored soil and grass close to their original chroma.
    // Negative mixing pushed already saturated shadows below zero.
    let mix = if cfg!(feature = "skyline-photo") {
        0.04
    } else {
        0.12
    };
    p.def(221, [0.84, 0.16, mix, 0.0])?;
    let (patch, sample, uv, albedo, rgb, shadow) = match surface {
        Region(light, noise, base, shadow) => {
            p.at(light)?;
            let (color, spec) = if light == 393 {
                ("r2", "r0")
            } else {
                ("r4", "r1")
            };
            pigment(p, color)?;
            p.asm(&format!("mul {spec}.xyz {spec} c219.z"))?;
            match base {
                748 => (noise, "r2", "r1.zwzw", base, "r1", Some((shadow, "r1.w"))),
                778 => (noise, "r3", "r2.yzzw", base, "r2", Some((shadow, "r1.w"))),
                905 => (noise, "r3", "r2.yzzw", base, "r5", Some((shadow, "r1.w"))),
                _ => return None,
            }
        }
        Grass(noise, base, shadow) => (noise, "r1", "r0.zwzw", base, "r0", Some((shadow, "r0.w"))),
        Minimum(noise, base) => (noise, "r2", "r0.zwzw", base, "r0", None),
        Crown(..) => return None,
    };
    p.at(patch - 4)?;
    p.asm(&format!(
        "mul r31.xy {uv} c220.w
                    texld r30 r31 s5"
    ))?;
    p.at(patch)?;
    p.asm(&format!(
        "mad r31.x {sample}.x c220.x c220.z
         mad r31.x r30.x c220.y r31.x"
    ))?;
    p.at(albedo)?;
    // Compress the two noise extremes symmetrically around unity. This
    // keeps the small world-space variations without bleaching dry soil.
    #[cfg(feature = "skyline-photo")]
    p.asm(
        "add r29.x r31.x -c219.w
         abs r29.y r29.x
         mul r29.x r29.x r29.y
         mad r31.x -r29.x c221.x r31.x",
    )?;
    p.asm(&format!(
        "dp3_sat r30.x {rgb} c218
         add r29.xyz r30.x -{rgb}
         mad {rgb}.xyz r29 c221.z {rgb}
         mul {rgb}.xyz {rgb} r31.x"
    ))?;
    #[cfg(feature = "skyline-photo")]
    p.asm(&format!("max {rgb}.xyz {rgb} c221.w"))?;
    if let Some((offset, mask)) = shadow {
        p.at(offset)?;
        // Ground cover modulates the indirect share of the shadow. The
        // two world-space frequencies above are already mip-filtered.
        // Preserve a fully sunlit texel and the original road/water masks.
        #[cfg(feature = "skyline-photo")]
        p.asm(&format!(
            "mul r30.y r31.x c221.y
             mad r30.z -{mask} r30.y r30.y
             add {mask} {mask} r30.z"
        ))?;
        #[cfg(not(feature = "skyline-photo"))]
        p.asm(&format!("mad {mask} {mask} c221.x c221.y"))?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nature_passes_are_bounded_and_identity_checked() {
        for &(n, hash, surface) in PROFILES {
            assert!(super::super::material_candidate(n));
            assert!(lookup(n, hash).is_some() && lookup(n, hash ^ 1).is_none());
            let mut out = [0; 2048];
            let input = vec![0; n];
            let mut patch = Patch::new(&input, &mut out);
            super::super::apply(&mut patch, super::super::Pass::Nature(surface), n).unwrap();
            assert!(patch.len > n && patch.len < n + 128);
            let mut tiny = [0; 16];
            assert!(apply(&mut Patch::new(&input, &mut tiny), surface).is_none());
        }
    }
}

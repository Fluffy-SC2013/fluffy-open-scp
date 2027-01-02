// Retail 0469a3f7 / 40212004. Match complete instruction streams after
// leading comments. Offsets in profiles are DWORD boundaries, never RVAs.
// r26..31 and c218..223 are unused across all matched permutations.
#[cfg(feature = "skyline-photo")]
mod building;
mod cache;
#[cfg(feature = "skyline-contact")]
mod contact;
#[cfg(feature = "skyline-focus")]
mod focus;
#[cfg(feature = "skyline-photo")]
pub use focus::city_bloom;
#[cfg(feature = "skyline-focus")]
pub use focus::focus_variant;
#[cfg(feature = "skyline-lights")]
mod lights;
#[cfg(feature = "skyline-nature")]
mod nature;
mod patch;
#[cfg(feature = "skyline-photo")]
mod photo;
#[cfg(feature = "skyline-photo")]
pub use photo::correct_tree_depth;
#[cfg(feature = "skyline-tile-guard")]
mod terrain_tiles;
pub use cache::ShaderCache;
mod profiles;
#[cfg(feature = "skyline-shadows")]
mod shadow;
#[cfg(feature = "skyline-photo")]
mod swell;
mod water;
#[cfg(feature = "skyline-photo")]
mod water_normals;
#[cfg(feature = "skyline-photo")]
pub use water::{ocean_variant, swell_variant};

/// Narrow material dispatch for explicit native sessions. Match complete
/// retail bodies, including the two 190-word programs with different roles.
#[cfg(feature = "skyline-photo")]
pub fn selected_material(body: &[u32], water: bool, glass: bool) -> bool {
    match identify(body) {
        Some(Pass::Water | Pass::WaterNormals | Pass::Shallow) => water,
        Some(Pass::Glass) => glass,
        _ => false,
    }
}
use patch::Patch;
type Site = (usize, &'static str);
const NONE: Site = (0, "");
enum Pass {
    #[cfg(feature = "skyline-photo")]
    Photo(photo::Layer),
    #[cfg(feature = "skyline-nature")]
    Nature(nature::Surface),
    Water,
    #[cfg(feature = "skyline-photo")]
    WaterNormals,
    Shallow,
    Glass,
    Film,
    Atmosphere,
    Cloud,
    Shadow,
    Bloom,
    // Tint RGB, gloss, sun diffuse, tangent normal, signed view dot normal.
    Building(Site, Site, Site, Site, Site),
}
/// Conservative rejection only. A possible size still needs the full body match.
pub fn material_candidate(words: usize) -> bool {
    #[cfg(feature = "skyline-nature")]
    if nature::candidate(words) {
        return true;
    }
    #[cfg(feature = "skyline-photo")]
    if words == 190 || photo::candidate(words) {
        return true;
    }
    profiles::candidate(words)
}

pub fn material(body: &[u32], out: &mut [u32]) -> usize {
    material_profile(body, out, false)
}

/// The compact profile changes only the refinement count of the ocean pass.
pub fn material_profile(body: &[u32], out: &mut [u32], compact: bool) -> usize {
    let Some(pass) = identify(body) else {
        return 0;
    };
    #[cfg(feature = "skyline-tile-guard")]
    if let Pass::Nature(surface) = &pass
        && let Some(layout) = terrain_tiles::layout(*surface)
    {
        // Keep the existing nature profile and its original 128-word budget.
        let mut base = [0; 974 + 128];
        let Some(space) = base.get_mut(..body.len() + 128) else {
            return 0;
        };
        let mut p = Patch::new(body, space);
        if apply_profile(&mut p, pass, body.len(), compact).is_none() {
            return 0;
        }
        let n = p.len;
        return terrain_tiles::protect(&base[..n], out, layout).unwrap_or(0);
    }
    let mut p = Patch::new(body, out);
    if apply_profile(&mut p, pass, body.len(), compact).is_none() {
        return 0;
    }
    p.len
}

/// Apply only the registered building passes. Keep the legacy shader cache
/// independent of the per-launch tier and never admit other material classes.
#[cfg(feature = "skyline-photo")]
pub fn facade_material(body: &[u32], out: &mut [u32], tier: u8) -> usize {
    facade_profile(body, out, tier, Finish::Mineral)
}

/// EA108 ultra reference for same-view comparison. Includes the same
/// material class and the same relief budget as the new high tier.
#[cfg(feature = "skyline-photo")]
pub fn facade_reference(body: &[u32], out: &mut [u32]) -> usize {
    facade_profile(body, out, 3, Finish::Weathered)
}

#[cfg(feature = "skyline-photo")]
fn facade_profile(body: &[u32], out: &mut [u32], tier: u8, finish: Finish) -> usize {
    if !(1..=3).contains(&tier) || !profiles::candidate(body.len()) {
        return 0;
    }
    let Some(pass @ Pass::Building(..)) = identify(body) else {
        return 0;
    };
    let mut p = Patch::new(body, out);
    if apply_tier(&mut p, pass, body.len(), false, tier, finish).is_none() {
        return 0;
    }
    p.len
}

fn identify(body: &[u32]) -> Option<Pass> {
    let hash = body_hash(body);
    #[cfg(feature = "skyline-nature")]
    if let Some(surface) = nature::lookup(body.len(), hash) {
        return Some(Pass::Nature(surface));
    }
    #[cfg(feature = "skyline-photo")]
    if (body.len(), hash) == (190, 0x6866c5c35ee23517) {
        return Some(Pass::WaterNormals);
    }
    #[cfg(feature = "skyline-photo")]
    if let Some(layer) = photo::lookup(body.len(), hash) {
        return Some(Pass::Photo(layer));
    }
    profiles::lookup(body.len(), hash)
}

fn body_hash(body: &[u32]) -> u64 {
    let mut hash = 14695981039346656037u64;
    for word in body {
        for byte in word.to_le_bytes() {
            hash = (hash ^ byte as u64).wrapping_mul(1099511628211);
        }
    }
    hash
}

/// Original 50-EA bloom for same-frame comparisons. Never select by size alone.
pub fn bloom_reference(body: &[u32], out: &mut [u32]) -> usize {
    if !matches!(identify(body), Some(Pass::Bloom)) {
        return 0;
    }
    let mut p = Patch::new(body, out);
    match p
        .put(&[0xffff0300])
        .and_then(|_| bloom(&mut p, body.len(), false))
        .and_then(|_| p.at(body.len()))
    {
        Some(()) => p.len,
        None => 0,
    }
}

fn bloom(p: &mut Patch<'_>, n: usize, enhanced: bool) -> Option<()> {
    bloom_constants(p, enhanced)?;
    bloom_finish(p, n, enhanced)
}

fn bloom_constants(p: &mut Patch<'_>, enhanced: bool) -> Option<()> {
    p.def(220, [0.2126, 0.7152, 0.0722, 0.30])?;
    p.def(221, [0.94, 0., 0., 0.])?;
    #[cfg(feature = "skyline-lights")]
    if enhanced {
        lights::constants(p)?;
    }
    #[cfg(not(feature = "skyline-lights"))]
    let _ = enhanced;
    Some(())
}

fn bloom_finish(p: &mut Patch<'_>, n: usize, enhanced: bool) -> Option<()> {
    p.at(n - 9)?;
    p.asm(
        "dp3_sat r30.x r1 c220
         mul r30.x r30.x c220.w
         add r30.x c221.x -r30.x
         mul r1.xyz r1 r30.x",
    )?;
    #[cfg(feature = "skyline-lights")]
    if enhanced {
        lights::enhance(p)?;
    }
    #[cfg(not(feature = "skyline-lights"))]
    let _ = enhanced;
    Some(())
}
// Schlick response from abs(N.V), before the stock code doubles that
// dot product to build the reflected cube direction. F0 for clear glass
// is 0.043. Preserve the existing mask, coating and transmission terms.
fn fresnel(p: &mut Patch, dot: &str) -> Option<()> {
    p.asm(&format!(
        "abs_sat r30.x {dot}
        add r30.x c220.x -r30.x
        mul r30.y r30.x r30.x
        mul r30.y r30.y r30.y
        mul r30.y r30.y r30.x
        mad r30.y r30.y c220.y c220.z
        mad r30.z r30.y c221.x c221.y"
    ))
}
#[cfg(test)]
fn apply(p: &mut Patch, pass: Pass, n: usize) -> Option<()> {
    apply_profile(p, pass, n, false)
}
fn shallow_finish(p: &mut Patch) -> Option<()> {
    p.at(314)?;
    p.asm("mul r0.x r0.x c220.w")?;
    p.at(328)?;
    p.asm("mul r0.xyz r0 c220")
}

fn apply_profile(p: &mut Patch, pass: Pass, n: usize, compact: bool) -> Option<()> {
    apply_tier(p, pass, n, compact, 0, Finish::Original)
}

#[derive(Clone, Copy, PartialEq)]
enum Finish {
    Original,
    #[cfg(feature = "skyline-photo")]
    Weathered,
    #[cfg(feature = "skyline-photo")]
    Mineral,
}

fn apply_tier(
    p: &mut Patch,
    pass: Pass,
    n: usize,
    compact: bool,
    tier: u8,
    _finish: Finish,
) -> Option<()> {
    use Pass::*;
    p.put(&[0xffff0300])?;
    match pass {
        #[cfg(feature = "skyline-nature")]
        Nature(surface) => nature::apply(p, surface)?,
        Building(tint, gloss, sun, normal, eye) => {
            // Keep the old coefficients for callers without a facade request.
            // Each tuple controls albedo slope, bias and tangent normal gain.
            let (contrast, bias, normal_gain) = match tier {
                1 => (0.16, 0.085, 1.14),
                2 => (0.24, 0.12, 1.20),
                3 => (0.34, 0.17, 1.26),
                _ => (0.12, 0.075, 1.09),
            };
            #[cfg(feature = "skyline-photo")]
            let mineral = tier == 3 && eye != NONE && _finish == Finish::Mineral;
            #[cfg(not(feature = "skyline-photo"))]
            let mineral = false;
            if eye != NONE {
                // c218: glass spec boost, cubemap saturation lift, envMapStrength ceiling, zero floor.
                // c219: glass Fresnel reflection boost (base, slope), glass backing attenuation (base, slope).
                let (coat, backing) = match tier {
                    1 => ([0.20, 0.12, 1.40, 0.], [0.64, 1.15, 0.12, 0.54]),
                    2 => ([0.22, 0.15, 1.40, 0.], [0.74, 1.24, 0.10, 0.57]),
                    3 => ([0.24, 0.18, 1.40, 0.], [0.84, 1.32, 0.08, 0.60]),
                    _ => ([0.18, 0.10, 1.40, 0.], [0.55, 1.10, 0.14, 0.52]),
                };
                p.def(218, coat)?;
                if !mineral {
                    p.def(219, backing)?;
                }
            }
            p.def(220, [1., 0.957, 0.043, contrast])?;
            p.def(221, [1.45, 0.55, 0.79, 0.21])?;
            // The color passes with AO have no tangent normal adjustment.
            // Share c222.w without adding another constant to the SM3 pass.
            let response = normal_gain;
            #[cfg(feature = "skyline-photo")]
            let response = match (gloss, normal) {
                (NONE, _) => response,
                (_, NONE) => building::AO_STRENGTH,
                _ => return None,
            };
            if mineral {
                // This finish has no palette luma mix. Share the AO
                // register with bounced daylight to stay under 1800 words.
                p.def(222, [0.36, 0.39, 0.45, response])?;
            } else {
                p.def(222, [1.004, 1., 0.997, response])?;
                p.def(223, [0.2126, 0.7152, 0.0722, bias])?;
            }
            // A mild contrast curve on the wall palette before emissives
            // and interior compositing. Do not touch mixed alpha channels.
            #[cfg(feature = "skyline-photo")]
            let detailed = tier == 3 && eye != NONE;
            #[cfg(feature = "skyline-photo")]
            let weathered = detailed && _finish != Finish::Original;
            #[cfg(not(feature = "skyline-photo"))]
            let weathered = false;
            #[cfg(feature = "skyline-photo")]
            if detailed {
                building::surface(p, gloss.0, tint.0, tint.1, _finish)?;
                if mineral {
                    building::pane_view(p, gloss.0)?;
                }
            }
            if !mineral {
                p.at(tint.0)?;
                let reg = tint.1;
                let name = reg.split('.').next()?;
                let (rgb, src) = match reg.split_once('.').map(|t| t.1) {
                    Some("yzw") => ("yzw", "yzww"),
                    Some("xzw") => ("xzw", "xzww"),
                    _ => ("xyz", "xyzw"),
                };
                p.asm(&format!("dp3_sat r31.x {name}.{src} c223"))?;
                if tier >= 2 {
                    // Limit the contrast gain by remaining headroom. White trim
                    // stays white while the midtone slope separates brick joints.
                    p.asm("add r31.y c220.x -r31.x")?;
                }
                p.asm(
                    "mul r31.x r31.x c220.w
                       add r31.x r31.x -c223.w",
                )?;
                if tier >= 2 {
                    p.asm("mul r31.x r31.x r31.y")?;
                }
                p.asm(&format!("mad {name}.{rgb} {name} r31.x {name}"))?;
            }
            if normal != NONE {
                p.at(normal.0)?;
                let xy = if normal.1 == "r0.yzw" {
                    "r0.yz"
                } else {
                    "r1.xy"
                };
                p.asm(&format!("mul {xy} {xy} c222.w"))?;
            }
            if gloss != NONE && !mineral {
                p.at(gloss.0)?;
                let g = gloss.1;
                p.asm(&format!(
                    "mad r31.x {g} c221.w c221.z
                    mul {g} {g} r31.x"
                ))?;
            }
            if eye != NONE {
                // The profiled facades sample direct visibility in x and
                // sky fill in y immediately after gloss. Attenuate only
                // the indirect component behind occluders, before adding
                // deferred lights, interiors, emissives and reflections.
                let light = match gloss.0 {
                    831 | 834 | 828 => "r6",
                    869 => "r7",
                    839 | 877 | 804 | 790 | 842 => "r8",
                    _ => return None,
                };
                p.at(gloss.0 + 4)?;
                #[cfg(feature = "skyline-contact")]
                contact::sky_fill(p, light)?;
                #[cfg(not(feature = "skyline-contact"))]
                p.asm(&format!(
                    "mov_sat r31.x {light}.x
                    mad r31.x r31.x c221.w c221.z
                    mul {light}.y {light}.y r31.x"
                ))?;
                p.at(eye.0)?;
                fresnel(p, eye.1)?;
            }
            #[cfg(feature = "skyline-photo")]
            if eye == NONE && sun != NONE {
                building::ambient(p, n)?;
            }
            if sun != NONE {
                p.at(sun.0)?;
                let s = sun.1;
                let base = s.split('.').next()?;
                let color = if s.ends_with("xzw") {
                    "c222.xxyz"
                } else {
                    "c222"
                };
                if weathered {
                    #[cfg(feature = "skyline-photo")]
                    building::daylight(p, gloss.0, mineral)?;
                } else {
                    p.asm(&format!("mul {s} {base} {color}"))?;
                }
            }
            #[cfg(feature = "skyline-photo")]
            if gloss != NONE {
                building::exterior(p, n, gloss.0)?;
            }
            if eye != NONE {
                // Capture glassMask = saturate(1 - wallMask) before the
                // final composite. Keep dim interiors crisp (no flat washout)
                // and preserve full sun specular on glass panes with subtle
                // Fresnel crispness instead of crushing specular/reflection.
                let (mask, spec) = match gloss.0 {
                    831 => ("r5.y", "r0.w"),
                    869 => ("r5.w", "r0.w"),
                    839 | 790 => ("r5.y", "r1.x"),
                    804 => ("r5.y", "r1.z"),
                    842 => ("r4.y", "r1.z"),
                    877 => ("r4.y", "r1.x"),
                    828 | 834 => ("r5.w", "r1.x"),
                    _ => return None,
                };
                p.at(n - 38)?;
                if mineral {
                    #[cfg(feature = "skyline-photo")]
                    building::clear_coat(p, mask, spec)?;
                } else if weathered {
                    #[cfg(feature = "skyline-photo")]
                    building::film(p, n, gloss.0, mask, spec)?;
                } else {
                    p.asm(&format!(
                        "add_sat r27.x c220.x -{mask}
                    mad r27.y r30.y c219.y c219.x
                    mad r27.y r27.x r27.y c220.x
                    mul r30.z r30.z r27.y
                    add r27.z r30.y c221.y
                    mul r27.z r27.z c218.x
                    mad r27.z r27.x r27.z c220.x
                    mul {spec} {spec} r27.z"
                    ))?;
                }
                // Apply Fresnel reflection response (strong on glass, subtle
                // on walls), conserve energy by deepening glass backing as
                // Fresnel rises, and keep the reflected cubemap vivid.
                if !mineral {
                    p.at(n - 6)?;
                }
                #[cfg(not(feature = "skyline-photo"))]
                let detailed = false;
                if mineral {
                    #[cfg(feature = "skyline-photo")]
                    building::reflection(p, n, gloss.0)?;
                } else if detailed {
                    #[cfg(feature = "skyline-photo")]
                    building::glazing(p)?;
                } else {
                    p.asm(
                        "mul r0.w r0.w r30.z
                    min r0.w r0.w c218.z
                    mad_sat r30.w r30.y c219.w c219.z
                    mul r30.w r30.w r27.x
                    dp3 r31.x r2 c223
                    add r29.xyz r2 -r31.x
                    mul r31.y r27.x c218.y
                    mad r29.xyz r29 r31.y r2
                    max r2.xyz r29 c218.w
                    mad r0.xyz r0 -r30.w r0",
                    )?;
                    // Reuse the cubemap luma in r31.x after the color adjustment.
                    // Scale only the glass portion, never its alpha.
                    #[cfg(feature = "skyline-compare")]
                    p.asm(
                        "mov_sat r29.x r31.x
                     mad r29.x r29.x c219.w -c219.z
                     mul r29.x r29.x c221.y
                     mul r29.x r29.x r27.x
                     mad r2.xyz r2 r29.x r2",
                    )?;
                    if tier == 3 {
                        // Reflected contrast, using the existing cube sample.
                        // Fade the extra response out on bright sky. The slope
                        // follows Fresnel and the original wall mask vetoes it.
                        p.asm(
                            "mov_sat r29.x r31.x
                           add r29.y c220.x -r29.x
                           add r29.x r29.x -c221.y
                           mul r29.x r29.x r29.y
                           mad r29.y r30.y c221.y c221.y
                           mul r29.x r29.x r29.y
                           mul r29.x r29.x r27.x
                           mad r2.xyz r2 r29.x r2",
                        )?;
                    }
                }
            }
        }
        Glass => {
            // c219: cubemap blend cap, hotspot Fresnel slope/base, zero floor.
            // c221: Fresnel reflection slope/base (0.95..2.7x), glass backing depth slope/base.
            p.def(219, [0.85, 0.70, 0.80, 0.])?;
            p.def(220, [1., 0.957, 0.043, 0.12])?;
            p.def(221, [2.25, 0.85, 0.36, 0.14])?;
            p.at(247)?;
            fresnel(p, "r0.w")?;
            // Sample s3 (selfIllumMask) completes at offset 367: r10.z is 0
            // on glass panes and 1 on opaque mullions/frames.
            p.at(367)?;
            p.asm("add_sat r27.x c220.x -r10.z")?;
            // Deepen glass interior backing and apply physical Fresnel
            // scaling to cubemap blend weight on glass panes only.
            p.at(380)?;
            p.asm(
                "mad_sat r28.x r30.y c221.z c221.w
                mul r28.x r28.x r27.x
                mad r8.xyz r8 -r28.x r8
                lrp r28.y r27.x r30.z c220.x
                mul_sat r2.w r2.w r28.y
                min r2.w r2.w c219.x",
            )?;
            // Scale sun hotspot physically with Fresnel on glass panes.
            p.at(605)?;
            p.asm(
                "mad r28.x r30.y c219.y c219.z
                lrp r28.x r27.x r28.x c220.x
                mul r0.x r0.x r28.x",
            )?;
        }
        #[cfg(feature = "skyline-photo")]
        Photo(layer) => photo::apply(p, layer)?,
        #[cfg(feature = "skyline-photo")]
        WaterNormals => water_normals::sample(p, water_normals::Path::Screen)?,
        Water => water::ocean(p, compact)?,
        Shallow => {
            #[cfg(feature = "skyline-photo")]
            p.def(220, [0.58, 0.94, 1.07, 0.76])?;
            #[cfg(not(feature = "skyline-photo"))]
            p.def(220, [0.75, 0.91, 0.97, 0.76])?;
            #[cfg(feature = "skyline-photo")]
            water_normals::sample(p, water_normals::Path::Direct)?;
            shallow_finish(p)?;
        }
        Shadow => {
            // Preserve the existing receiver correction for both filters.
            #[cfg(not(feature = "skyline-photo"))]
            p.def(220, [0.10, 0.90, 0.65, 0.00016])?;
            #[cfg(feature = "skyline-photo")]
            p.def(220, [0.10, 0.90, 0.45, 0.00008])?;
            #[cfg(feature = "skyline-shadows")]
            shadow::constants(p)?;
            #[cfg(feature = "skyline-contact")]
            contact::depth_pairs(p)?;
            // Receiver slope in projected depth, bounded at silhouettes.
            // Guard degenerate r1.w <= 0 before rcp and apply to all four comparison coordinates.
            p.at(64)?;
            #[cfg(feature = "skyline-photo")]
            shadow::receiver_bias(p)?;
            #[cfg(not(feature = "skyline-photo"))]
            p.asm(
                "max r28.x r1.w c220.w
                rcp r28.x r28.x
                mul r28.x r28.x r1.z
                dsx r29.x r28.x
                dsy r29.y r28.x
                abs r29.xy r29
                max r29.x r29.x r29.y
                mul r29.x r29.x c220.z
                min r29.x r29.x c220.w
                mad r1.z -r29.x r1.w r1.z",
            )?;
            p.at(116)?;
            #[cfg(feature = "skyline-shadows")]
            shadow::filter(p)?;
            #[cfg(feature = "skyline-contact")]
            contact::combine(p)?;
            #[cfg(not(feature = "skyline-shadows"))]
            p.asm(
                "mad r30.x r0.x c220.x c220.y
                   mul r0.x r0.x r30.x",
            )?;
        }
        Atmosphere => {
            // Scale optical density before exp(-density^2); preserve
            // depth, height, weather and the native sky/terrain split.
            #[cfg(feature = "skyline-photo")]
            p.def(220, [0.84, 0.919, 0.992, 0.63])?;
            #[cfg(feature = "skyline-photo")]
            p.def(221, [0.20, 0.63, 0., 0.])?;
            #[cfg(not(feature = "skyline-photo"))]
            p.def(220, [0.926, 0.944, 0.964, 0.74])?;
            p.at(154)?;
            #[cfg(not(feature = "skyline-photo"))]
            p.asm("mul r0.x r0.x c220.w")?;
            // Keep the near-field slope. Increase optical depth smoothly
            // through the middle distance, before the stock extinction.
            #[cfg(feature = "skyline-photo")]
            p.asm(
                "mov_sat r30.x r0.x
                 mad r30.x r30.x c221.x c221.y
                 mul r0.x r0.x r30.x",
            )?;
            p.at(318)?;
            p.asm("mul r1.xyz r1 c220")?;
        }
        Cloud => {
            // Smooth the three moving shadow layers and lift the floor.
            #[cfg(feature = "skyline-photo")]
            p.def(220, [-2., 3., 0.91, 0.09])?;
            #[cfg(not(feature = "skyline-photo"))]
            p.def(220, [-2., 3., 0.82, 0.18])?;
            p.at(125)?;
            p.asm(
                "mad r30.x r0.x c220.x c220.y
                mul r0.x r0.x r0.x
                mul r0.x r0.x r30.x
                mad r0.x r0.x c220.z c220.w",
            )?;
        }
        Bloom => bloom(p, n, true)?,
        Film => {
            // Linear light, before the game's gamma curve. Preserve
            // faint lights with a multiplicative toe and a soft shoulder.
            p.def(220, [0.2126, 0.7152, 0.0722, 0.80])?;
            p.def(221, [1.013, 0.26, 0.49, -0.38])?;
            p.at(92)?;
            p.asm(
                "dp3_sat r30.xyz r0 c220
                lrp r0.xyz c220.w r0 r30
                add_sat r31.x c221.z -r30.x
                mad r31.x -r31.x c221.y c221.x
                mul r0.xyz r0 r31.x
                add_sat r31.xyz r0 -c221.z
                mul r31.xyz r31 r31
                mad_sat r0.xyz r31 c221.w r0",
            )?;
        }
    }
    p.at(n)
}
#[test]
fn unknown_material_is_untouched() {
    let mut out = [1; 64];
    assert_eq!(material(&[0x0000ffff], &mut out), 0);
    assert_eq!(out, [1; 64]);
}
#[test]
fn water_glass_and_building_passes_assemble_within_budget() {
    let dummy = vec![0u32; 1400];
    let mut out = vec![0u32; 2048];
    // Water pass: compact loop-based SSR must fit well within 1400 words and balance rep/endrep.
    {
        let mut p = Patch::new(&dummy[..688], &mut out);
        assert!(apply(&mut p, Pass::Water, 688).is_some());
        let len = p.len;
        assert!(len > 688 && len <= 1400, "unexpected water len {len}");
        let reps = out[..len].iter().filter(|&&w| w == 0x01000026).count();
        let endreps = out[..len].iter().filter(|&&w| w == 0x00000027).count();
        assert_eq!(reps, 2);
        assert_eq!(endreps, 2);
    }
    // Undersized output buffer fails cleanly without panicking.
    {
        let mut tiny = [0u32; 64];
        let mut p = Patch::new(&dummy[..688], &mut tiny);
        assert!(apply(&mut p, Pass::Water, 688).is_none());
    }
    // Glass pass: reads s3 selfIllumMask at offset 367 (after texld s3).
    {
        let mut p = Patch::new(&dummy[..653], &mut out);
        assert!(apply(&mut p, Pass::Glass, 653).is_some());
        assert!(
            p.len > 653 && p.len <= 800,
            "unexpected glass len {}",
            p.len
        );
    }
    // All nine reflective Building register layouts assemble cleanly.
    let layouts: &[(usize, Site, Site, Site, Site)] = &[
        (
            1107,
            (714, "r6"),
            (790, "r3.w"),
            (968, "r8.xzw"),
            (802, "r5.z"),
        ),
        (
            1145,
            (752, "r7"),
            (828, "r3.w"),
            (1006, "r10.xyz"),
            (840, "r6.w"),
        ),
        (
            1148,
            (726, "r6"),
            (831, "r2.z"),
            (1009, "r10.xyz"),
            (843, "r6.w"),
        ),
        (
            1151,
            (758, "r7"),
            (834, "r3.w"),
            (1012, "r10.xyz"),
            (846, "r6.w"),
        ),
        (
            1186,
            (764, "r7"),
            (869, "r2.z"),
            (1047, "r10.xyz"),
            (881, "r7.z"),
        ),
        (
            1233,
            (732, "r6"),
            (804, "r5.x"),
            (982, "r8.xzw"),
            (816, "r5.w"),
        ),
        (
            1268,
            (738, "r6"),
            (839, "r5.z"),
            (1017, "r8.xzw"),
            (851, "r6.w"),
        ),
        (
            1268,
            (770, "r7"),
            (842, "r4.x"),
            (1020, "r8.xzw"),
            (854, "r6.w"),
        ),
        (
            1303,
            (776, "r7"),
            (877, "r4.z"),
            (1055, "r8.xzw"),
            (889, "r7.w"),
        ),
    ];
    for &(n, tint, gloss, sun, eye) in layouts {
        let mut p = Patch::new(&dummy[..n], &mut out);
        assert!(apply(&mut p, Pass::Building(tint, gloss, sun, NONE, eye), n).is_some());
        assert!(
            p.len > n && p.len <= n + 220,
            "unexpected building len {} for {}",
            p.len,
            n
        );
        #[cfg(feature = "skyline-photo")]
        {
            let mut p = Patch::new(&dummy[..n], &mut out);
            let pass = Pass::Building(tint, gloss, sun, NONE, eye);
            apply_tier(&mut p, pass, n, false, 3, Finish::Mineral).unwrap();
            // The bridge stages 1800 words before the facade relief pass.
            assert!(p.len <= 1800 && p.len + 180 <= 2048, "Ultra {n}: {}", p.len);
        }
    }
}

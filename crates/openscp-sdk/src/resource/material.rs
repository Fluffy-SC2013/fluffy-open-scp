// Retail 0469a3f7 / 40212004. Match complete instruction streams after
// leading comments. Offsets in profiles are DWORD boundaries, never RVAs.
// r26..31 and c218..223 are unused across all matched permutations.
mod patch;
mod profiles;
mod water;
use patch::Patch;
type Site = (usize, &'static str);
const NONE: Site = (0, "");
enum Pass {
    Water,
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
pub fn material(body: &[u32], out: &mut [u32]) -> usize {
    let mut hash = 14695981039346656037u64;
    for word in body {
        for byte in word.to_le_bytes() {
            hash = (hash ^ byte as u64).wrapping_mul(1099511628211);
        }
    }
    let Some(pass) = profiles::lookup(body.len(), hash) else {
        return 0;
    };
    let mut p = Patch::new(body, out);
    if apply(&mut p, pass, body.len()).is_none() {
        return 0;
    }
    p.len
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
fn apply(p: &mut Patch, pass: Pass, n: usize) -> Option<()> {
    use Pass::*;
    p.put(&[0xffff0300])?;
    match pass {
        Building(tint, gloss, sun, normal, eye) => {
            p.def(220, [1., 0.957, 0.043, 0.12])?;
            p.def(221, [1.76, 0.49, 0.79, 0.21])?;
            p.def(222, [1.004, 1., 0.997, 1.09])?;
            p.def(223, [0.2126, 0.7152, 0.0722, 0.075])?;
            // A mild contrast curve on the wall palette before emissives
            // and interior compositing. Do not touch mixed alpha channels.
            p.at(tint.0)?;
            let reg = tint.1;
            let name = reg.split('.').next()?;
            let (rgb, src) = match reg.split_once('.').map(|t| t.1) {
                Some("yzw") => ("yzw", "yzww"),
                Some("xzw") => ("xzw", "xzww"),
                _ => ("xyz", "xyzw"),
            };
            p.asm(&format!(
                "dp3_sat r31.x {name}.{src} c223
                mul r31.x r31.x c220.w
                add r31.x r31.x -c223.w
                mad {name}.{rgb} {name} r31.x {name}"
            ))?;
            if normal != NONE {
                p.at(normal.0)?;
                let xy = if normal.1 == "r0.yzw" {
                    "r0.yz"
                } else {
                    "r1.xy"
                };
                p.asm(&format!("mul {xy} {xy} c222.w"))?;
            }
            if gloss != NONE {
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
                p.asm(&format!(
                    "mov_sat r31.x {light}.x
                    mad r31.x r31.x c221.w c221.z
                    mul {light}.y {light}.y r31.x"
                ))?;
                p.at(eye.0)?;
                fresnel(p, eye.1)?;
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
                p.asm(&format!("mul {s} {base} {color}"))?;
            }
            if eye != NONE {
                // The last three native color ops form I + mask*(E-I) + spec.
                // Lift dim room illumination before both uses of I. Preserve
                // the alpha/emission channel and both coverage endpoints.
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
                p.asm(&format!(
                    "add_sat r28.xyz c220.x -r2
                    mul r28.xyz r28 c221.y
                    mad r2.xyz r2 r28 r2
                    add_sat r27.x c220.x -{mask}
                    mul r27.y r27.x c221.z
                    mad {mask} -r27.y {mask} {mask}
                    mad {spec} -r27.y {spec} {spec}
                    mul r27.z r27.y c221.w
                    add r27.z r27.y -r27.z
                    mad r30.z -r27.z r30.z r30.z"
                ))?;
                // The final native MAD still applies the artist mask. At
                // grazing angles reduce the backing layer only on glass.
                p.at(n - 6)?;
                p.asm(
                    "mul r0.w r0.w r30.z
                    mul_sat r30.w r0.w r30.y
                    mul r30.w r30.w c220.w
                    dp3_sat r31.x r2 c223
                    lrp r29.xyz c221.z r2 r31.x
                    mov r2.xyz r29
                    mad r0.xyz r0 -r30.w r0",
                )?;
            }
        }
        Glass => {
            p.def(220, [1., 0.957, 0.043, 0.12])?;
            p.def(221, [1.10, 0.26, 0.74, 0.46])?;
            p.at(247)?;
            fresnel(p, "r0.w")?;
            // Native room lookup is complete at 337. Modulate only RGB
            // before the two uses of the room sample, never output alpha.
            p.at(354)?;
            p.asm(
                "add_sat r28.xyz c220.x -r8
                mul r28.xyz r28 c221.w
                mad r8.xyz r8 r28 r8
                add_sat r27.x c220.x -r10.z
                mul r27.y r27.x c221.z
                mad r10.z -r27.y r10.z r10.z",
            )?;
            p.at(380)?;
            p.asm("mul_sat r2.w r2.w r30.z")?;
            p.at(605)?;
            p.asm("mad r0.x -r27.y r0.x r0.x")?;
        }
        Water => water::ocean(p)?,
        Shallow => {
            p.def(220, [0.75, 0.91, 0.97, 0.76])?;
            p.at(314)?;
            p.asm("mul r0.x r0.x c220.w")?;
            p.at(328)?;
            p.asm("mul r0.xyz r0 c220")?;
        }
        Shadow => {
            // Four-tap light visibility is squared by the native final MUL.
            // Steepen partial cover but keep fully lit and unlit endpoints.
            p.def(220, [0.10, 0.90, 0.65, 0.00016])?;
            // Receiver slope in projected depth, bounded at silhouettes.
            // Apply the same correction to all four comparison coordinates.
            p.at(64)?;
            p.asm(
                "rcp r28.x r1.w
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
            p.asm(
                "mad r30.x r0.x c220.x c220.y
                   mul r0.x r0.x r30.x",
            )?;
        }
        Atmosphere => {
            // Scale optical density before exp(-density^2); preserve
            // depth, height, weather and the native sky/terrain split.
            p.def(220, [0.926, 0.944, 0.964, 0.74])?;
            p.at(154)?;
            p.asm("mul r0.x r0.x c220.w")?;
            p.at(318)?;
            p.asm("mul r1.xyz r1 c220")?;
        }
        Cloud => {
            // Smooth the three moving shadow layers and lift the floor.
            p.def(220, [-2., 3., 0.82, 0.18])?;
            p.at(125)?;
            p.asm(
                "mad r30.x r0.x c220.x c220.y
                mul r0.x r0.x r0.x
                mul r0.x r0.x r30.x
                mad r0.x r0.x c220.z c220.w",
            )?;
        }
        Bloom => {
            // Reduce bright spill more than the soft halo around lamps.
            p.def(220, [0.2126, 0.7152, 0.0722, 0.30])?;
            p.def(221, [0.94, 0., 0., 0.])?;
            p.at(n - 9)?;
            p.asm(
                "dp3_sat r30.x r1 c220
                mul r30.x r30.x c220.w
                add r30.x c221.x -r30.x
                mul r1.xyz r1 r30.x",
            )?;
        }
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

// Water pass 0xc1fc03f06bc14219. Screen normal s14, packed depth s15,
// opaque HDR s12. No history, extra surfaces, or readback.
use super::Patch;
pub(super) fn ocean(p: &mut Patch) -> Option<()> {
    p.def(220, [0.020, 0.980, 0.68, 0.32])?;
    p.def(221, [0.012, 0.032, 0.072, 0.148])?;
    p.def(222, [0.002, 0.022, 22., 0.39])?;
    p.def(223, [-0.127, -0.055, -0.036, 0.085])?;
    p.at(134)?;
    p.asm("mov r26.xy r0")?;
    p.at(214)?;
    p.asm("mul_sat r26.w r0.z c223.w")?;
    // Save the incidence angle before the legacy Fresnel approximation.
    p.at(271)?;
    p.asm(
        "abs_sat r27.w r0.w
        add r27.w c7.z -r27.w
        mul r28.x r27.w r27.w
        mul r28.x r28.x r28.x
        mul r28.x r28.x r27.w
        mad r27.w r28.x c220.y c220.x",
    )?;
    p.at(299)?;
    p.asm("lrp r1.x c220.x r1.x r27.w")?;
    p.at(312)?;
    // r4 points from the reflected scene to the eye. Project its inverse
    // into the native far plane basis. For relative ray distance t,
    // projected uv = uv0 + t * derivative / (1 + t * axial).
    p.asm(
        "mov r27.xyz -r4
        mov r28.xyz c2
        add r29.xyz c4 -r28
        add r30.xyz c1 -r28
        add r31.xyz c3 r28
        mul r31.xyz r31 c5.x
        dp3 r28.x r31 r31
        max r28.x r28.x c222.x
        rsq r28.x r28.x
        dp3 r28.y r27 r31
        mul r28.z r28.x r28.y
        rcp r28.w r28.x
        dp3 r31.x r29 r29
        dp3 r31.y r30 r30
        max r31.xy r31 c222.x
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
    // Restrict UV displacement near shore. Retain the native rejection
    // of distorted background samples in front of the water.
    p.at(559)?;
    p.asm(
        "mad r28.x r26.w c220.w c220.w
        lrp r2.xy r28.x r2 r26",
    )?;
    p.at(580)?;
    p.asm("mov r26.z r2.x")?;
    // Preserve the engine's distance fade for SSR. Suppress bright,
    // yellow sky reflections in the distance without tinting the foam.
    p.at(606)?;
    p.asm(
        "mov_sat r27.w r2.y
           mad r28.y r27.w c220.w c220.z
           mul r1.xzw r1 r28.y
           mul r28.x r1.x c222.w
           mad r1.x r28.x -c220.w r1.x",
    )?;
    p.asm(
        "mul r28.x r26.w c220.w
        add r28.x c7.z -r28.x
        mul_sat r0.z r0.z r28.x",
    )?;
    p.at(660)?;
    // Per-channel Beer transmission through the positive water column.
    // Preserve a base contribution from the native basin and sky lighting.
    p.asm(
        "max r28.w r2.w c5.w
        mul r28.xyz r28.w c223
        exp r28.x r28.x
        exp r28.y r28.y
        exp r28.z r28.z
        lrp r29.xyz r28 r2 -c31
        lrp r28.xyz c220.z r29 r3
        mov r3.xyz r28
        mov r31.xy r26
        mov r31.z c5.w
        max r27.z r27.z -c7.z
        max r27.w r27.w c5.w
        max r30.w r26.z c222.x
        rcp r31.w r30.w",
    )?;
    // Score continuous depth agreement, preferring nearer hits on ties.
    // Reject background, self and thick intersections. Sample HDR once.
    for t in ["w", "z", "y", "x"] {
        p.asm(&format!(
            "mul r28.z r27.z c221.{t}
            add r28.z r28.z c7.z
            rcp r28.w r28.z
            mul r28.w r28.w c221.{t}
            mad r28.xy r27 r28.w r26
            texld r29 r28 s15
            dp3 r29.x r29 c27.yzww
            mul r29.y r29.x c22.y
            mad r29.z r28.z r26.z -r29.y
            mad r29.w r26.z -c222.x r29.z
            mad r30.w r26.z c222.y -r29.z
            min r29.w r29.w r30.w
            add r30.w c7.z -r29.x
            add r30.w r30.w -c222.x
            min r29.w r29.w r30.w
            add r30.xy c7.z -r28
            min r30.xy r30 r28
            min r30.x r30.x r30.y
            min r29.w r29.w r30.x
            mul_sat r28.z r30.x c222.z
            mul_sat r29.w r29.w r31.w
            mul_sat r29.w r29.w c8.w
            mul r28.z r28.z r29.w
            add r30.x r28.z -r31.z
            cmp r31.xyz r30.x r28 r31"
        ))?;
    }
    p.asm(
        "texld r29 r31 s12
        mul r31.z r31.z c222.w
        mul r31.z r31.z r26.w
        mul r31.z r31.z r27.w
        lrp r29.xyz r31.z r29 r1.xzww
        mov r1.xzw r29.xxyz",
    )?;
    Some(())
}

//! SC grassPS2, color passes only (0-256 / 1-254). DrawPatches binds
//! the mipmapped blade colors at s3 even though kBladeTextureBlend=0
//! removed that read from the retail shader. The normal/ID atlas at s2
//! and its two clip tests still own coverage in both passes.
use super::Patch;

pub(super) fn apply(p: &mut Patch, noise: usize, base: usize, shadow: usize) -> Option<()> {
    // Four atlas rows, height gain, blade variation and its midpoint.
    p.def(218, [-4., 2.15, 0.36, 0.82])?;
    // As on the terrain, the two world-space noise samples center on one.
    p.def(219, [0.20, 0.16, 0.82, 3.73])?;
    // Warmer tips, shaded roots. Applied to albedo before scene lighting.
    p.def(220, [1.16, 1.03, 0.74, 0.48])?;
    p.at(69)?;
    p.put(&[0x0200001f, 0x90000000, 0xa00f0803])?; // dcl_2d s3
    p.at(noise - 4)?;
    p.asm(
        "mul r31.xy r0.zwzw c219.w
         texld r30 r31 s5",
    )?;
    p.at(noise)?;
    p.asm(
        "mad r31.x r1.x c219.x c219.z
         mad r31.x r30.x c219.y r31.x",
    )?;

    // Immediately after the s2 fetch, r1 holds the native tiled, facing-
    // corrected UV. Save the blade normal Z and ID before the density test.
    p.at(base - 57)?;
    p.asm(
        "texld r28 r1 s3
         mad r27.xy r2.zwzw c218.z c218.w",
    )?;
    p.at(base)?;
    // InitAsLOD1 lays out each vertical card from bottom to top in a
    // quarter of V. Use the native distance fade to suppress far shimmer.
    // The mipmapped atlas alpha softens edge contrast without changing
    // depth or silhouette. Keep half the gradient even on empty texels.
    // Green * (1-green) bounds the linear blade pigment weight at 1/4
    // and falls back to the biome pigment on black or white atlas texels.
    p.asm(
        "mul r26.y v0.y c218.x
         frc r26.y r26.y
         mul_sat r26.y r26.y c218.y
         mul r26.z r27.x r27.y
         mad r27.xyz r26.y c220 c220.w
         mul r27.xyz r27 r26.z
         mad r29.w r28.w c220.w c220.w
         mad_sat r26.x v3.w -c1.w r29.w
         mul r28.xyz r28 r28
         mul_sat r28.xyz r28 c24
         mad r29.x -r28.y r28.y r28.y
         lrp r28.xyz r29.x r28 r0
         mul r28.xyz r28 r27
         lrp r27.xyz r26.x r28 r0
         mul r0.xyz r27 r31.x",
    )?;
    p.at(shadow)?;
    p.asm(
        "mad r30.y -r0.w r31.x r31.x
         mad r0.w r30.y c219.y r0.w",
    )
}

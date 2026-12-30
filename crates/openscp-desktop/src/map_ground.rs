//! Palette shared by the regional map panel and project maps.
// terrain-material.ts fallbackPalette, keyed by the package's cubemap rather
// than inferred from average grass. Hardware sRGB mips preserve original sizes.
pub(crate) struct Palette {
    pub(crate) faces: [u32; 4],
    pub(crate) forest: u32,
    pub(crate) mix: f32,
    pub(crate) gain: f32,
}
pub(crate) fn palette(name: &str) -> Palette {
    let (faces, forest, mix, gain) = match name {
        "desert" => (
            [0x9a714a, 0xc69e66, 0x9f6440, 0xb8905b],
            0x7a5e3d,
            0.16,
            1.45,
        ),
        "tropical" => (
            [0x5c6d42, 0x2e6d2c, 0x4b5e3d, 0xdcc089],
            0x1f5222,
            0.62,
            1.28,
        ),
        "coastal" => (
            [0x7a6955, 0x3b6538, 0x606a58, 0xb39d76],
            0x294930,
            0.58,
            1.32,
        ),
        // Average sRGB of 4EF6517C faces 0, 2, 4, 5 if the native texture is unavailable.
        "tundra" => (
            [0x0b1b0a, 0xe5eaf9, 0x222321, 0x463d30],
            0x395c38,
            0.6,
            1.,
        ),
        "delta" => (
            [0x6f5842, 0x69773c, 0x8a8d8b, 0x9f845c],
            0x5c6630,
            0.55,
            1.25,
        ),
        _ => ([0xac946d, 0x58813f, 0xb7a07b, 0xc5b588], 0x395c38, 0.6, 1.),
    };
    Palette {
        faces,
        forest,
        mix,
        gain,
    }
}
pub(crate) fn linear_color(color: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| {
        let c = ((color >> s) & 255) as f32 / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    })
}

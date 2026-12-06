use super::*;
use image::{ImageEncoder, RgbaImage};
pub fn decoded(bytes: &[u8]) -> Result<(rw4::Rw4File, rw4::DecodedTexture), String> {
    let file = rw4::Rw4File::parse(bytes).map_err(|e| e.to_string())?;
    let section = file
        .sections_of_type(rw4::SectionType::TEXTURE)
        .next()
        .ok_or("filter_lut_invalid")?;
    let tex = file
        .decode_texture(bytes, section.number)
        .map_err(|e| e.to_string())?;
    if (tex.width, tex.height, tex.texture_type, tex.mip_count()) != (32, 1024, 21, 11) {
        return Err("filter_lut_invalid".into());
    }
    Ok((file, tex))
}
pub fn png(bytes: &[u8]) -> Result<String, String> {
    use base64::Engine;
    let (_, tex) = decoded(bytes)?;
    let rgba = tex.decode_top_mip_rgba().map_err(|e| e.to_string())?;
    let mut result = Vec::new();
    image::codecs::png::PngEncoder::new(&mut result)
        .write_image(&rgba, 32, 1024, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(result)
    ))
}
pub fn grade(color: [f64; 3], p: Parameters) -> [f64; 3] {
    let mut c = color.map(|v| (v * 2f64.powf(p.exposure) - 0.5) * p.contrast + 0.5);
    c[0] += p.temperature * 0.12 + p.tint * 0.05;
    c[2] -= p.temperature * 0.12;
    c[1] -= p.tint * 0.1;
    let lum = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
    c.map(|v| {
        (lum + (v - lum) * p.saturation)
            .max(0.)
            .powf(1. / p.gamma)
            .clamp(0., 1.)
    })
}
// Coordinates inverted from the original strip shader, including blue half-slice shift.
pub fn identity(x: u32, y: u32) -> [f64; 3] {
    let v = 1023 - y;
    [
        (x as f64 / 30.).clamp(0., 1.),
        ((v % 32) as f64 / 30.).clamp(0., 1.),
        (((v / 32) as f64 - 0.5) / 30.).clamp(0., 1.),
    ]
}
pub fn bake(template: &[u8], base: usize, p: Parameters) -> Result<Vec<u8>, String> {
    let (file, tex) = decoded(template)?;
    // Reuse original bytes for an unchanged existing LUT, including all mip levels.
    if base != 0 && p == Parameters::default() {
        return Ok(template.to_vec());
    }
    let rgba = tex.decode_top_mip_rgba().map_err(|e| e.to_string())?;
    let mut top = RgbaImage::new(32, 1024);
    for (x, y, pixel) in top.enumerate_pixels_mut() {
        let n = (y as usize * 32 + x as usize) * 4;
        let neutral = identity(x, y);
        let mapped = if base == 0 {
            neutral
        } else {
            [
                rgba[n] as f64 / 255.,
                rgba[n + 1] as f64 / 255.,
                rgba[n + 2] as f64 / 255.,
            ]
        };
        let mixed = std::array::from_fn(|k| neutral[k] + (mapped[k] - neutral[k]) * p.strength);
        let c = grade(mixed, p);
        *pixel = image::Rgba([
            (c[0] * 255.).round() as u8,
            (c[1] * 255.).round() as u8,
            (c[2] * 255.).round() as u8,
            255,
        ]);
    }
    let mut blob = Vec::new();
    let mut mip = top;
    for _ in 0..tex.mip_count() {
        for px in mip.pixels() {
            blob.extend_from_slice(&[px[2], px[1], px[0], px[3]])
        }
        let (w, h) = (mip.width(), mip.height());
        mip = image::imageops::resize(
            &mip,
            (w / 2).max(1),
            (h / 2).max(1),
            image::imageops::FilterType::Triangle,
        );
    }
    let section = file.section(tex.data_section).ok_or("filter_lut_invalid")?;
    if blob.len() != section.size as usize {
        return Err("filter_lut_invalid".into());
    }
    let mut bytes = template.to_vec();
    let start = section.pos as usize;
    bytes[start..start + blob.len()].copy_from_slice(&blob);
    decoded(&bytes)?;
    Ok(bytes)
}

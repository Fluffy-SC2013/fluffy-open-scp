//! Artwork is derived from the same terrain as the editor, without fixed coast assumptions.
use crate::MapDocument;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use std::io::Cursor;
/// Selection/entry image. PNG bytes can be assigned a TGI by the package writer.
pub fn entry_png(document: &MapDocument, width: u32, height: u32) -> Result<Vec<u8>, String> {
    document.validate()?;
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err("map.artwork.invalidDimensions".into());
    }
    let terrain = &document.terrain;
    let mut image = RgbaImage::new(width, height);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let col = x as usize * terrain.side / width as usize;
        let row = (height - 1 - y) as usize * terrain.side / height as usize;
        let z = f64::from(terrain.heights[row * terrain.side + col]) / 32. - 1024.;
        let relief = (z - terrain.sea_level).max(0.).min(100.) as u8;
        *pixel = Rgba(if z < terrain.sea_level {
            [39, 98, 142, 255]
        } else {
            [90 + relief, 138 + relief / 2, 72 + relief, 255]
        });
    }
    let mut output = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(output.into_inner())
}

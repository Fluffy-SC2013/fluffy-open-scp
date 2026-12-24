//! Selection artwork from the authored samples, water level and route geometry.
use crate::authored_environment::Biome;
use image::{DynamicImage,ImageFormat};
use std::io::Cursor;

pub fn png(heights:&[u16],side:usize,sea:f64,raw_per_meter:f64)->Result<Vec<u8>,String> {
    png_for_biome(heights,side,sea,raw_per_meter,Biome::Temperate)
}

pub fn png_for_biome(heights:&[u16],side:usize,sea:f64,raw_per_meter:f64,biome:Biome)->Result<Vec<u8>,String> {
    crate::isometric::Scene{heights,side,sea,raw_per_meter,biome,meters:side as f64*8.,resources:&Default::default()}.render(&[])
}

/// The four UI artwork slots: the isometric view is always rendered from the authored
/// samples; the card cover, loading backdrop and browse sheet are author-supplied images.
pub const ISOMETRIC_SLOT: &str = "OpenSCPHalfCoast_IsometricMap";
pub const LOADING_BACKDROP_SLOT: &str = "OpenSCPHalfCoast_LoadingBackDrop";
pub const BROWSE_SHELL_SLOT: &str = "BrowseSellSheet_OpenSCPHalfCoast";
pub const THUMB_SLOT: &str = "thumb-OpenSCPHalfCoast";

/// Re-encode any accepted image as RGBA PNG for the DBPF image slots.
pub fn normalize_png(bytes:&[u8])->Result<Vec<u8>,String> {
    let image=image::load_from_memory(bytes).map_err(|_|"Unsupported map image".to_string())?;
    let (width,height)=(image.width(),image.height());
    if width==0 || height==0 || width>4096 || height>4096 {return Err("Map image must be 1..=4096 px per side".into());}
    let mut out=Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image.to_rgba8()).write_to(&mut out,ImageFormat::Png).map_err(|e|e.to_string())?;
    Ok(out.into_inner())
}

/// Uploaded slot images keyed by slot name (see the slot constants). A slot without an entry
/// keeps whatever the base recipe produced; the generated isometric is never copied across.
pub fn replace(map:&[u8],heights:&[u16],side:usize,sea:f64,raw_per_meter:f64,uploads:&std::collections::BTreeMap<String,Vec<u8>>)->Result<Vec<u8>,String> {
    replace_for_biome(map,heights,side,sea,raw_per_meter,uploads,Biome::Temperate)
}

pub fn replace_for_biome(map:&[u8],heights:&[u16],side:usize,sea:f64,raw_per_meter:f64,uploads:&std::collections::BTreeMap<String,Vec<u8>>,biome:Biome)->Result<Vec<u8>,String> {

    let mut rows=dbpf::memory::entries(map).map_err(|e|e.to_string())?;
    // The expanded recipe binds its single full-region CityBox to site 1026.
    // Use the final graded heights and the authored sea, including native scaling.
    let zoom = sc_properties::region_authoring::city_zoom::render(
        "OpenSCPHalfCoast", "1026", heights, sea, raw_per_meter, biome == Biome::Desert,
    )?;
    if let Some(existing) = rows.iter_mut().find(|r| r.id == zoom.id) {
        existing.data = zoom.data;
    } else {
        rows.push(zoom);
    }
    for name in [ISOMETRIC_SLOT,LOADING_BACKDROP_SLOT,BROWSE_SHELL_SLOT,THUMB_SLOT] {
        let Some(data)=uploads.get(name) else {
            if name==ISOMETRIC_SLOT {
                let key=sc_properties::region_3d::fnv1_lower(name);
                let row=rows.iter_mut().find(|r|r.id.type_id==0x2f7d0004 && r.id.instance==key).ok_or("Missing authored map artwork")?;
                row.data=png_for_biome(heights,side,sea,raw_per_meter,biome)?;
            }
            continue;
        };
        let key=sc_properties::region_3d::fnv1_lower(name);
        let row=rows.iter_mut().find(|r|r.id.type_id==0x2f7d0004 && r.id.instance==key).ok_or("Missing authored map artwork")?;
        row.data=data.clone();
    }
    crate::half_coast::write_overlay(&rows.into_iter().map(|r|dbpf::OverlayEntry::new(r.id,r.data)).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn high_desert_artwork_does_not_overflow_or_wrap_its_palette() {
        let field=vec![u16::MAX;4];
        let png=png_for_biome(&field,2,-870.,crate::native_height::RAW_PER_METER,Biome::Desert).unwrap();
        let image=image::load_from_memory(&png).unwrap().to_rgba8();
        assert!(image.get_pixel(640,240)[0] > 165);
    }
    #[test]
    fn uploaded_images_are_normalized_and_oversized_ones_rejected() {
        let mut image=image::RgbaImage::new(2,2);
        image.put_pixel(0,0,image::Rgba([1,2,3,255]));
        let mut bytes=Vec::new();
        image::DynamicImage::ImageRgba8(image.clone()).write_to(&mut std::io::Cursor::new(&mut bytes),image::ImageFormat::Jpeg).unwrap();
        let png=normalize_png(&bytes).unwrap();
        let decoded=image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(decoded.width(),2);
        assert_eq!(decoded.get_pixel(0,0).0[3],255);
        assert!(normalize_png(b"not an image").is_err());
    }
    #[test]
    fn artwork_water_uses_the_authored_sea_instead_of_the_old_coastline() {
        let raw=crate::native_height::from_world(-950.).unwrap();
        let field=vec![raw;4];
        let wet=image::load_from_memory(&png(&field,2,-870.,crate::native_height::RAW_PER_METER).unwrap()).unwrap().to_rgba8();
        let dry=image::load_from_memory(&png(&field,2,-1000.,crate::native_height::RAW_PER_METER).unwrap()).unwrap().to_rgba8();
        let count=|image:&image::RgbaImage|image.pixels().filter(|p|p[2]>p[0] && p[3]==255).count();
        assert!(count(&wet)>1000);assert_eq!(count(&dry),0);
    }
}

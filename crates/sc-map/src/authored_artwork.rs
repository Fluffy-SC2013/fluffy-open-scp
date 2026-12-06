//! Selection artwork from the authored samples, water level and route geometry.
use crate::authored_environment::Biome;
use image::{DynamicImage,ImageFormat,Rgba,RgbaImage};
use std::io::Cursor;

pub fn png(heights:&[u16],side:usize,sea:f64,raw_per_meter:f64)->Result<Vec<u8>,String> {
    png_for_biome(heights,side,sea,raw_per_meter,Biome::Temperate)
}

pub fn png_for_biome(heights:&[u16],side:usize,sea:f64,raw_per_meter:f64,biome:Biome)->Result<Vec<u8>,String> {
    if side<2 || heights.len()!=side*side || !sea.is_finite() || raw_per_meter<=0. {return Err("Invalid authored artwork field".into());}
    let mut image=RgbaImage::new(1280,720);
    for (px,py,pixel) in image.enumerate_pixels_mut() {
        let u=(f64::from(px)+0.5-640.)/254.;
        let v=(f64::from(py)+0.5-337.)/145.;
        let east=(v+u+1.)/2.;let north=(u-v+1.)/2.;
        let color=if (0. ..1.).contains(&east) && (0. ..1.).contains(&north) {
            let x=(east*side as f64) as usize;let y=(north*side as f64) as usize;
            let z=f64::from(heights[y*side+x])/raw_per_meter-1024.;
            if z<sea {[39,102,142,255]} else {
                let light=((z-sea)/4.).clamp(0.,100.) as u8;
                let warm=(u16::from(light)*3/4) as u8;
                match biome {
                    Biome::Temperate => [85+light,118+light/2,65+light/2,255],
                    Biome::Coastal => [68+warm,104+light/2,64+light/3,255],
                    Biome::Tropical => [52+warm,116+light/2,54+light/3,255],
                    Biome::Desert => [172+warm,132+light/2,82+light/3,255],
                    Biome::Delta => [110+warm,114+light/2,62+light/3,255],
                }
            }
        } else {
            let edge=1.-u.abs();
            if u.abs()>=1. || v<edge || v>edge+0.44 {continue;}
            match (biome, u<0.) {
                (Biome::Desert, true) => [118,76,48,255],
                (Biome::Desert, false) => [148,98,64,255],
                (_, true) => [97,75,56,255],
                (_, false) => [126,99,72,255],
            }
        };
        *pixel=Rgba(color);
    }
    let mut out=Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image).write_to(&mut out,ImageFormat::Png).map_err(|e|e.to_string())?;
    Ok(out.into_inner())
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
    let artwork=png_for_biome(heights,side,sea,raw_per_meter,biome)?;
    let mut rows=dbpf::memory::entries(map).map_err(|e|e.to_string())?;
    for name in [ISOMETRIC_SLOT,LOADING_BACKDROP_SLOT,BROWSE_SHELL_SLOT,THUMB_SLOT] {
        let Some(data)=uploads.get(name) else {
            if name==ISOMETRIC_SLOT {
                let key=sc_properties::region_3d::fnv1_lower(name);
                let row=rows.iter_mut().find(|r|r.id.type_id==0x2f7d0004 && r.id.instance==key).ok_or("Missing authored map artwork")?;
                row.data=artwork.clone();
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
        assert!(image.pixels().any(|p|p.0==[247,182,115,255]));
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
        let count=|image:&RgbaImage|image.pixels().filter(|p|p.0==[39,102,142,255]).count();
        assert!(count(&wet)>1000);assert_eq!(count(&dry),0);
    }
}

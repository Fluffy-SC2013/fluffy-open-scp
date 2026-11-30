//! Selection artwork from the authored samples, water level and route geometry.
use image::{DynamicImage,ImageFormat,Rgba,RgbaImage};
use std::io::Cursor;

pub fn png(heights:&[u16],side:usize,sea:f64,raw_per_meter:f64)->Result<Vec<u8>,String> {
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
                [85+light,118+light/2,65+light/2,255]
            }
        } else {
            let edge=1.-u.abs();
            if u.abs()>=1. || v<edge || v>edge+0.44 {continue;}
            if u<0. {[97,75,56,255]} else {[126,99,72,255]}
        };
        *pixel=Rgba(color);
    }
    let mut out=Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image).write_to(&mut out,ImageFormat::Png).map_err(|e|e.to_string())?;
    Ok(out.into_inner())
}

pub fn replace(map:&[u8],heights:&[u16],side:usize,sea:f64,raw_per_meter:f64)->Result<Vec<u8>,String> {
    let artwork=png(heights,side,sea,raw_per_meter)?;
    let names=["OpenSCPHalfCoast_IsometricMap","OpenSCPHalfCoast_LoadingBackDrop","BrowseSellSheet_OpenSCPHalfCoast","thumb-OpenSCPHalfCoast"];
    let mut rows=dbpf::memory::entries(map).map_err(|e|e.to_string())?;
    for name in names {
        let key=sc_properties::region_3d::fnv1_lower(name);
        let row=rows.iter_mut().find(|r|r.id.type_id==0x2f7d0004 && r.id.instance==key).ok_or("Missing authored map artwork")?;
        row.data=artwork.clone();
    }
    crate::half_coast::write_overlay(&rows.into_iter().map(|r|dbpf::OverlayEntry::new(r.id,r.data)).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;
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

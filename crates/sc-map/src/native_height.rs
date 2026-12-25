//! Native terrain scalar contract: FillFromProps 95887CE7=2048, 91EECE40=-1024.
//! PointSampleCachedHeightMapTile (dev 0041D2E0) uses raw/65535 * scale + bias.
//! This interprets samples; it does not reconstruct geographic metadata.
use crate::terrain::Terrain;
pub const SCALE: f64 = 2048.;
pub const BIAS: f64 = -1024.;
pub const RAW_PER_METER: f64 = 65535. / SCALE;
pub fn world(raw: u16) -> f64 { f64::from(raw) / 65535. * SCALE + BIAS }
pub fn encode(normalized: f64) -> u16 { (normalized.clamp(0.,1.)*65535.).round() as u16 }

pub fn import(bytes: &[u8], side_meters: f64, sea_level: f64) -> Result<Terrain,String> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e|e.to_string())?;
    let (width,height)=reader.into_dimensions().map_err(|e|e.to_string())?;
    if width != height || !(2..=8192).contains(&width) {return Err("map.terrain.invalidImageDimensions".into());}
    let image=image::load_from_memory(bytes).map_err(|e|e.to_string())?.to_luma16();
    let mut heights=Vec::with_capacity((width*height) as usize);
    for y in (0..height).rev() {for x in 0..width {heights.push(image.get_pixel(x,y).0[0]);}}
    Ok(Terrain {side:width as usize,side_meters,sea_level,heights})
}
/// Inverse of the native scalar contract. Quantizes to the nearest 16-bit sample.
pub fn from_world(height: f64) -> Result<u16,String> {
    if !height.is_finite() || !(BIAS..=BIAS+SCALE).contains(&height) {
        return Err("mapEditor.invalidMaximumElevation".into());
    }
    Ok(encode((height-BIAS)/SCALE))
}
/// Scale normalized sample colours from native black to an exact requested peak.
/// A flat source stays flat: it contains no relief to expand. Native black stays black.
pub fn fit_maximum(heights: &mut [u16], maximum: f64) -> Result<(),String> {
    let target=from_world(maximum)?;
    let peak=heights.iter().copied().max().unwrap_or(0);
    if peak == 0 {return Ok(());}
    for value in heights {
        *value=((u64::from(*value)*u64::from(target)+u64::from(peak)/2)/u64::from(peak)) as u16;
    }
    Ok(())
}
/// Brushes respect the ceiling after each stroke without rescaling unaffected cells.
pub fn clamp_maximum(heights: &mut [u16], maximum: f64) -> Result<(),String> {
    let ceiling=from_world(maximum)?;
    for value in heights {*value=(*value).min(ceiling);}
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maximum_inverse_rescales_colours_and_bounds_brushes() {
        for maximum in [-1024.,-950.,-500.,0.,512.,1024.] {
            let mut heights=vec![0,64,128,254].into_iter().map(|v|v*257).collect::<Vec<u16>>();
            fit_maximum(&mut heights,maximum).unwrap();
            assert_eq!(heights[0],0);
            assert_eq!(*heights.iter().max().unwrap(),from_world(maximum).unwrap());
            assert!((world(*heights.iter().max().unwrap())-maximum).abs()<=SCALE/65535./2.+1e-9);
            assert!(heights.windows(2).all(|v|v[0]<=v[1]));
        }
        let mut flat=vec![0;4];fit_maximum(&mut flat,0.).unwrap();assert_eq!(flat,vec![0;4]);
        let mut cells=vec![0,40000,65535];clamp_maximum(&mut cells,0.).unwrap();
        assert_eq!(cells,vec![0,32768,32768]);
        for bad in [-1025.,1025.,f64::NAN] {assert!(fit_maximum(&mut cells,bad).is_err());}
    }
    #[test]
    fn scalar_roundtrip_matches_recovered_native_functions() {
        assert_eq!(world(0),-1024.);
        assert_eq!(world(65535),1024.);
        for raw in [0,1,32767,32768,65534,65535] {
            let z=world(raw);
            assert_eq!(encode(z / 2048. + 0.5),raw);
        }
    }
    #[test]
    fn png_samples_are_preserved_with_south_first_rows() {
        let mut image=image::ImageBuffer::<image::Luma<u16>,Vec<u16>>::new(2,2);
        for (i,v) in [0,65535,32768,1].into_iter().enumerate() {image.put_pixel((i%2) as u32,(i/2) as u32,image::Luma([v]));}
        let mut bytes=std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma16(image).write_to(&mut bytes,image::ImageFormat::Png).unwrap();
        let decoded=import(bytes.get_ref(),8192.,-900.).unwrap();
        assert_eq!(decoded.heights,vec![32768,1,0,65535]);
    }
}

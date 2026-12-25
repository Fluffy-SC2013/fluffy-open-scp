//! Encode explicitly authored forest values. The frozen procedural recipe stays in forest.rs.
use super::forest::Forest;
use crate::region_map::SHARED_ED_GRID;
use std::collections::HashMap;
const FIELD:usize=2048;

pub(super) fn build(city: &[i32], side:usize) -> Result<Forest,String> {
    if side==0 || side>FIELD || city.len()!=side*side || city.iter().any(|v|!(0..=65534).contains(v)) {
        return Err("mapEditor.invalidForestField".into());
    }
    let mut field=vec![0u8;FIELD*FIELD];
    let start=(FIELD-side)/2;
    for (i,&value) in city.iter().enumerate() {
        field[(start+i/side)*FIELD+start+i%side]=((i64::from(value)*255+32767)/65534) as u8;
    }
    // Same native ED tile order, mip filter and IDs as forest::Forest::new.
    let mut tiles=HashMap::new();
    let mut width=FIELD;
    for mip in 0..5 {
        for (y,row) in SHARED_ED_GRID.iter().take(width/128).enumerate() {
            for (x,&base) in row.iter().take(width/128).enumerate() {
                let mut tile=Vec::with_capacity(128*128);
                for py in y*128..(y+1)*128 {
                    let start=py*width+x*128;
                    tile.extend_from_slice(&field[start..start+128]);
                }
                tiles.insert(base^mip,tile);
            }
        }
        if mip<4 {
            let half=width/2;
            field=(0..half*half).map(|i| {
                let p=(i/half*width+i%half)*2;
                ([p,p+1,p+width,p+width+1].into_iter().map(|k|u16::from(field[k])).sum::<u16>()/4) as u8
            }).collect();
            width=half;
        }
    }
    Ok(Forest {city:city.to_vec(),tiles})
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authored_empty_and_full_forest_produce_native_tiles_without_inventing_trees() {
        let empty=build(&vec![0;16],4).unwrap();
        assert_eq!(empty.city,vec![0;16]);
        assert_eq!(empty.tiles.len(),341);
        assert!(empty.tiles.values().all(|tile|tile.iter().all(|&v|v==0)));
        let full=build(&vec![65534;16],4).unwrap();
        assert_eq!(full.city,vec![65534;16]);
        assert!(full.tiles.values().any(|tile|tile.contains(&255)));
        assert!(build(&[-1;16],4).is_err());
        assert!(build(&[0;15],4).is_err());
    }
}

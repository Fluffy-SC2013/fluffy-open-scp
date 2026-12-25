//! Ocean-only depth conditioning, using measured retail coastal-city mean depths.
//! 75 coastal CityBoxes: 16m=4.42m, 64m=17.15m, 128m=29.22m,
//! 256m=44.82m, offshore=58.64m. Land and enclosed lakes are preserved.
use std::collections::VecDeque;
pub const PROFILE:[(f64,f64);6]=[(0.,0.),(8.,4.42),(40.,17.15),(96.,29.22),(192.,44.82),(384.,58.64)];
pub fn target_depth(distance:f64)->f64 {
    for pair in PROFILE.windows(2) {
        let [(x0,y0),(x1,y1)]=[pair[0],pair[1]];
        if distance<=x1 {return y0+(y1-y0)*((distance-x0)/(x1-x0)).clamp(0.,1.);}
    }
    PROFILE[5].1
}
pub fn condition(h:&mut[u16],side:usize,meters:f64,sea:f64,rpm:f64) {
    if side<2||side.checked_mul(side)!=Some(h.len())||!meters.is_finite()||meters<=0.
        ||!sea.is_finite()||!rpm.is_finite()||rpm<=0. {return;}
    let water=(sea+1024.)*rpm;
    let wet:Vec<_>=h.iter().map(|&v|f64::from(v)<water).collect();
    let mut ocean=vec![false;h.len()];let mut q=VecDeque::new();
    for i in 0..h.len() {
        if wet[i]&&(i<side||i>=h.len()-side||i%side==0||i%side==side-1) {
            ocean[i]=true;q.push_back(i);
        }
    }
    while let Some(i)=q.pop_front() {
        for j in neighbors(i,side) {
            if wet[j]&&!ocean[j] {ocean[j]=true;q.push_back(j);}
        }
    }
    let mut distance=vec![u32::MAX;h.len()];
    for i in 0..h.len() {if !wet[i] {distance[i]=0;q.push_back(i);}}
    while let Some(i)=q.pop_front() {
        if distance[i] as f64*meters/side as f64>=512. {continue;}
        for j in neighbors(i,side) {
            if distance[j]>distance[i]+1 {distance[j]=distance[i]+1;q.push_back(j);}
        }
    }
    for i in 0..h.len() {
        if !ocean[i] {continue;}
        let depth=target_depth(f64::from(distance[i])*meters/side as f64);
        let limit=(water-depth*rpm).round().clamp(0.,65535.) as u16;
        h[i]=h[i].min(limit);
    }
}
fn neighbors(i:usize,n:usize)->impl Iterator<Item=usize> {
    let x=i%n;let y=i/n;
    (-1isize..=1).flat_map(move|dy|(-1isize..=1).filter_map(move|dx| {
        if dx==0&&dy==0 {return None;}
        let xx=x as isize+dx;let yy=y as isize+dy;
        (xx>=0&&yy>=0&&xx<n as isize&&yy<n as isize).then_some((yy*n as isize+xx) as usize)
    }))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ocean_profile_preserves_land_lakes_and_deep_water_and_is_idempotent() {
        let n=128;let sea=-200.;let rpm=65535./2048.;
        let raw=|z:f64|((z+1024.)*rpm).round() as u16;
        let mut h=vec![raw(-190.);n*n];
        for y in 0..n {for x in 64..n {h[y*n+x]=raw(-210.);}}
        h[32*n+32]=raw(-220.);h[80*n+110]=raw(-300.);
        let original=h.clone();condition(&mut h,n,1024.,sea,rpm);
        for y in 0..n {for x in 0..64 {assert_eq!(h[y*n+x],original[y*n+x]);}}
        assert_eq!(h[80*n+110],original[80*n+110]);
        assert!((sea-(f64::from(h[64*n+96])/rpm-1024.))>44.);
        let once=h.clone();condition(&mut h,n,1024.,sea,rpm);assert_eq!(once,h);
        // Coarse mixed shoreline cells receive more submergence than a 10m seabed.
        let avg=|v:&[u16]|(56..72).map(|x|f64::from(v[64*n+x])/rpm-1024.).sum::<f64>()/16.;
        assert!(avg(&h)<avg(&original));
    }
}

//! Ordered author points -> bounded cubic samples shared by preview and packaging.
//! Coordinate-monotone tangents keep each segment inside its endpoint rectangle.
pub(super) fn sample(points: &[[f32; 3]]) -> Result<Vec<[f32; 3]>, String> {
    let mut unique = Vec::new();
    for p in points { if unique.last() != Some(p) { unique.push(*p); } }
    if unique.len() < 3 { return Ok(unique); }
    let tangent = |i: usize| -> [f32;3] {
        if i == 0 { return std::array::from_fn(|k| unique[1][k]-unique[0][k]); }
        if i+1 == unique.len() { return std::array::from_fn(|k| unique[i][k]-unique[i-1][k]); }
        std::array::from_fn(|k| {
            let a = unique[i][k]-unique[i-1][k];
            let b = unique[i+1][k]-unique[i][k];
            if a*b <= 0. {0.} else { ((a+b)/2.).signum()*((a+b)/2.).abs().min(3.*a.abs().min(b.abs())) }
        })
    };
    let mut out = Vec::new();
    for i in 0..unique.len()-1 {
        let (a,b,m,n) = (unique[i],unique[i+1],tangent(i),tangent(i+1));
        let c: [f32;3] = std::array::from_fn(|k| a[k]+m[k]/3.);
        let d: [f32;3] = std::array::from_fn(|k| b[k]-n[k]/3.);
        let distance = |p:[f32;3],q:[f32;3]| (p[0]-q[0]).hypot(p[1]-q[1]);
        let steps = ((distance(a,c)+distance(c,d)+distance(d,b))/8.).ceil().max(1.) as usize;
        if out.len()+steps+1 > 65536 { return Err("map.routes.limitExceeded".into()); }
        for j in 0..steps {
            let t = j as f32 / steps as f32;
            let u = 1.-t;
            // Roundoff must not move an exact border coordinate outside the map.
            let p = std::array::from_fn(|k| (u*u*u*a[k]+3.*u*u*t*c[k]+3.*u*t*t*d[k]+t*t*t*b[k]).clamp(a[k].min(b[k]),a[k].max(b[k])));
            if out.last() != Some(&p) { out.push(p); }
        }
    }
    if out.last() != unique.last() {out.push(*unique.last().unwrap());}
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordered_points_are_retained_without_overshooting_the_map() {
        let points = [[-64.,0.,5.], [0.,64.,10.], [64.,32.,20.], [64.,-64.,20.]];
        let result=sample(&points).unwrap();
        assert!(points.iter().all(|p| result.contains(p)));
        assert!(result.len()>points.len());
        assert!(result.iter().all(|p| p[0]>=-64. && p[0]<=64. && p[1]>=-64. && p[1]<=64.));
        assert_ne!(result[1][1]-result[1][0],64.);
        assert!(result.windows(2).all(|p|p[0]!=p[1]));
        assert_eq!(sample(&[points[0],points[0],points[1]]).unwrap(),points[..2]);
    }
}

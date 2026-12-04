//! Connected level platforms for imported grayscale terrain. World distances are
//! explicit; no per-tile height quantization or cumulative region-growth drift.
use std::collections::VecDeque;

/// Flatten only land whose 64/128 m directional grades are gentle. A region
/// stays within +/-4 m of its seed, preventing transitive growth up a hillside.
/// The median is an actual source height; 64 m smooth edge bands leave large
/// interiors exactly level. Sea and steep terrain stay intact; the final relaxation bounds gentle-land edge slopes.
pub fn level_near_flat(h: &mut [u16], side: usize, side_meters: f64, sea: f64, raw_per_meter: f64) {
    if side < 3 || h.len() != side * side || !side_meters.is_finite() || side_meters <= 0.
        || !raw_per_meter.is_finite() || raw_per_meter <= 0. || !sea.is_finite() { return; }
    let original = h.to_vec();
    let cell = side_meters / side as f64;
    let radius = (64. / cell).round().max(1.) as usize;
    let feather = (64. / cell).ceil().max(1.) as u16;
    let band = (4. * raw_per_meter).round() as i32;
    let water = (sea + 1024.) * raw_per_meter;
    let mut eligible = vec![false; h.len()];
    for y in 0..side { for x in 0..side {
        let i = y * side + x;
        let z = f64::from(original[i]);
        if z <= water + 2. * raw_per_meter { continue; }
        let mut gentle = true;
        for distance in [radius, radius.saturating_mul(2)] {
            for (dx, dy) in [(1isize,0isize),(0,1),(1,1),(1,-1)] {
                let sample = |sign: isize| {
                    let xx = (x as isize + dx * distance as isize * sign).clamp(0,side as isize-1) as usize;
                    let yy = (y as isize + dy * distance as isize * sign).clamp(0,side as isize-1) as usize;
                    (f64::from(original[yy*side+xx]), xx, yy)
                };
                let (a, ax, ay) = sample(-1); let (b, bx, by) = sample(1);
                let span = (((bx as f64-ax as f64).powi(2)+(by as f64-ay as f64).powi(2)).sqrt()*cell).max(cell);
                if (b-a).abs()/raw_per_meter/span > 0.03 { gentle=false; break; }
                // Also reject symmetric peaks/valleys hidden by a zero net grade.
                let reach = distance as f64*cell*(if dx!=0 && dy!=0 {2f64.sqrt()} else {1.});
                if (a-z).abs().max((b-z).abs())/raw_per_meter/reach > 0.06 { gentle=false; break; }
            }
            if !gentle { break; }
        }
        for n in neighbors(i, side).into_iter().flatten() {
            if (i32::from(original[n])-i32::from(original[i])).abs() as f64 > 8.*raw_per_meter {gentle=false;}
        }
        eligible[i] = gentle;
    }}
    let mut core=vec![false;h.len()];
    let mut visited=vec![false;h.len()];
    let mut member=vec![false;h.len()];
    let mut depth=vec![u16::MAX;h.len()];
    let mut queue=VecDeque::new();
    let minimum_area = (4096. / (cell*cell)).ceil().max(16.) as usize;
    for seed in 0..h.len() {
        if !eligible[seed] || visited[seed] {continue;}
        visited[seed]=true; queue.push_back(seed);
        let mut region=Vec::new();
        while let Some(i)=queue.pop_front() {
            region.push(i);member[i]=true;
            for n in neighbors(i,side).into_iter().flatten() {
                if !visited[n] && eligible[n] && (i32::from(original[n])-i32::from(original[seed])).abs()<=band {
                    visited[n]=true;queue.push_back(n);
                }
            }
        }
        if region.len() >= minimum_area {
            let mut values:Vec<_>=region.iter().map(|&i|original[i]).collect();
            let mid=values.len()/2;values.select_nth_unstable(mid);let target=f64::from(values[mid]);
            for &i in &region {
                if neighbors(i,side).into_iter().flatten().any(|n|!member[n]) {
                    depth[i]=0;queue.push_back(i);
                }
            }
            while let Some(i)=queue.pop_front() {
                if depth[i]>=feather {continue;}
                for n in neighbors(i,side).into_iter().flatten() {
                    if member[n] && depth[n]>depth[i]+1 {depth[n]=depth[i]+1;queue.push_back(n);}
                }
            }
            for &i in &region {
                let t=(f64::from(depth[i])/f64::from(feather)).min(1.);
                let weight=t*t*t*(t*(t*6.-15.)+10.);
                core[i]=depth[i]>=feather;
                h[i]=(f64::from(original[i])+(target-f64::from(original[i]))*weight).round() as u16;
            }
        }
        for i in region {member[i]=false;depth[i]=u16::MAX;}
    }
    // Relax plateau rims over neighboring gentle land. Hard masks and water
    // remain Dirichlet boundaries; a constant platform interior stays constant.
    let mut work:Vec<f64>=h.iter().map(|&v|f64::from(v)).collect();
    let mut next=work.clone();
    for _ in 0..48 {
        for y in 1..side-1 {for x in 1..side-1 {
            let i=y*side+x;
            if !eligible[i] || core[i] {continue;}
            next[i]=(work[i]*4.+work[i-1]+work[i+1]+work[i-side]+work[i+side])/8.;
        }}
        std::mem::swap(&mut work,&mut next);
    }
    // Project gentle-land edges onto a road-safe slope bound (2% per
    // axis on movable gentle land). Fixed steep terrain keeps its original edge bound.
    let limit=0.02*cell*raw_per_meter;
    for pass in 0..96 {
        let mut largest=0f64;
        for j in 0..h.len() {
            let i=if pass%2==0 {j}else{h.len()-1-j};
            for neighbor in [if i%side+1<side {Some(i+1)}else{None},if i+side<h.len() {Some(i+side)}else{None}].into_iter().flatten() {
                let move_a=eligible[i]&&!core[i];let move_b=eligible[neighbor]&&!core[neighbor];
                if !move_a && !move_b {continue;}
                let bound=if eligible[i] && eligible[neighbor] {limit}
                    else {limit.max((f64::from(original[i])-f64::from(original[neighbor])).abs())};
                let delta=work[neighbor]-work[i];let excess=delta.abs()-bound;
                if excess<=0. {continue;}
                largest=largest.max(excess);
                let step=excess*delta.signum();
                if move_a && move_b {work[i]+=step*0.5;work[neighbor]-=step*0.5;}
                else if move_a {work[i]+=step;}else{work[neighbor]-=step;}
            }
        }
        if largest<0.1 {break;}
    }
    for i in 0..h.len() {if eligible[i] {h[i]=work[i].round() as u16;}}
}
fn neighbors(i:usize,n:usize)->[Option<usize>;4] {
    [if i%n>0 {Some(i-1)}else{None},if i%n+1<n {Some(i+1)}else{None},
     if i>=n {Some(i-n)}else{None},if i+n<n*n {Some(i+n)}else{None}]
}





#[cfg(test)]
mod tests {
    #[test]
    fn wave_platform_is_exact_and_cliffs_and_water_are_preserved() {
        let n=128;let raw=65535./2048.;
        let encode=|z:f64|((z+1024.)*raw).round() as u16;
        let mut h=vec![0;n*n];
        for y in 0..n {for x in 0..n {
            h[y*n+x]=encode(if x<88 {-800.+(x as f64/5.).sin()*0.8+(y as f64/7.).sin()*0.3} else {-800.+(x-88) as f64*5.});
        }}
        let original=h.clone();
        super::level_near_flat(&mut h,n,1024.,-870.,raw);
        assert!(h[64*n+16..64*n+64].iter().all(|&v|v==h[64*n+16]));
        for y in 0..n {for x in 104..n {assert_eq!(h[y*n+x],original[y*n+x]);}}
        let mut sea=vec![encode(-871.);n*n];let original=sea.clone();
        super::level_near_flat(&mut sea,n,1024.,-870.,raw);assert_eq!(sea,original);
        let mut invalid=vec![42;9];super::level_near_flat(&mut invalid,3,f64::NAN,-870.,raw);assert_eq!(invalid,vec![42;9]);
    }
}

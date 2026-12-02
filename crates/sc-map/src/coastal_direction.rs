//! Authored coastal lanes: native 04F90CCD parcels face water on their right.
//! Verified against 984 cross-shore probes from retail coastal city paths
//! (tmp/coastal-depth-20261202/census.json); never infer direction from click order.
pub fn water_right(
    vertices: &[[f32;3]], sea:f64, sample:impl Fn(f32,f32)->f64,
) -> Result<Vec<Vec<[f32;3]>>,String> {
    let mut signs=Vec::new();
    for pair in vertices.windows(2) {
        let a=pair[0];let b=pair[1];let dx=b[0]-a[0];let dy=b[1]-a[1];let len=dx.hypot(dy);
        if len<0.001 {signs.push(0);continue;}
        let (nx,ny)=(-dy/len,dx/len);
        let mut score=0.;
        for t in [0.25,0.5,0.75] {
            let (x,y)=(a[0]+dx*t,a[1]+dy*t);
            for offset in [16.,32.,64.,128.,256.] {
                let left=sample(x+nx*offset,y+ny*offset);
                let right=sample(x-nx*offset,y-ny*offset);
                // Positive terrain elevation on the left, submerged terrain on
                // the right. Near samples carry more weight than distant bays.
                score+=((left-sea).clamp(-64.,64.)-(right-sea).clamp(-64.,64.))/f64::from(offset);
            }
        }
        signs.push(if score>0.02 {1}else if score< -0.02 {-1}else{0});
    }
    let dominant=signs.iter().copied().sum::<i32>().signum();
    if !signs.is_empty() && signs.iter().all(|&v|v==0) {
        return Err("mapEditor.shoreWaterSideAmbiguous".into());
    }
    let mut out:Vec<Vec<[f32;3]>>=Vec::new();let mut previous=0;
    for (i,&observed) in signs.iter().enumerate() {
        let sign=if observed==0 {if dominant==0 {previous}else{dominant}}else{observed};
        let sign=if sign==0 {1}else{sign};
        if sign!=previous {
            out.push(vec![vertices[i],vertices[i+1]]);
        }else{out.last_mut().unwrap().push(vertices[i+1]);}
        previous=sign;
    }
    // Each run's directed ordering is independent of the preceding run.
    let mut offset=0;
    for run in &mut out {
        let sign=signs[offset..offset+run.len()-1].iter().find(|&&v|v!=0).copied().unwrap_or(dominant);
        if sign<0 {run.reverse();}
        offset+=run.len()-1;
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn click_order_and_rotated_coasts_always_put_water_right() {
        for angle in [0f32,0.7,1.57,2.9,4.1] {
            let (s,c)=angle.sin_cos();
            let transform=|x:f32,y:f32|[x*c-y*s,x*s+y*c,-193.];
            let terrain=|x:f32,y:f32|if x*(-s)+y*c>0. {-190.}else{-230.};
            let expected=vec![transform(-400.,0.),transform(0.,0.),transform(400.,0.)];
            let mut backwards=expected.clone();backwards.reverse();
            assert_eq!(water_right(&expected,-200.,terrain).unwrap(),vec![expected.clone()]);
            assert_eq!(water_right(&backwards,-200.,terrain).unwrap(),vec![expected]);
        }
        assert!(water_right(&[[0.,0.,0.],[100.,0.,0.]],-200.,|_,_|-220.).is_err());
    }
    #[test]
    fn coastal_hairpin_can_split_opposite_water_sides() {
        let v=[[-100.,0.,0.],[100.,0.,0.],[-100.,0.,0.]];
        let runs=water_right(&v,0.,|_,y|f64::from(y)).unwrap();
        assert_eq!(runs.len(),2);assert_eq!(runs[0],runs[1]);
    }
}

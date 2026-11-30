//! Resolve opt-in ground lanes against the exact packaged height grid.
//! Old documents keep authored Z; new lanes explicitly opt in.
use super::map_editor::{Draft, Route};

pub(super) fn resolve(draft: &Draft, heights: &[u16]) -> Result<Vec<Route>, String> {
    let side = (heights.len() as f64).sqrt() as usize;
    if side == 0 || side * side != heights.len() { return Err("mapEditor.invalidDraft".into()); }
    let sample = |x: f32, y: f32| -> f32 {
        let grid = |v: f32| ((f64::from(v) / draft.side_meters + 0.5) * side as f64).clamp(0., (side-1) as f64);
        let (x, y) = (grid(x), grid(y));
        let (ix, iy) = (x.floor() as usize, y.floor() as usize);
        let at = |x: usize, y: usize| f64::from(heights[y.min(side-1)*side+x.min(side-1)]) / super::map_editor_terrain::raw_per_meter(draft) - 1024.;
        let (tx, ty) = (x-ix as f64, y-iy as f64);
        ((at(ix,iy)*(1.-tx)+at(ix+1,iy)*tx)*(1.-ty)
            +(at(ix,iy+1)*(1.-tx)+at(ix+1,iy+1)*tx)*ty) as f32
    };
    let mut routes = draft.routes.clone();
    let mut total = 0;
    for route in &mut routes {
        if route.smooth.unwrap_or(route.snap_to_ground == Some(true)) {
            route.vertices = super::map_route_smoothing::sample(&route.vertices)?;
        }
        if route.snap_to_ground == Some(true) && ["road", "highway", "rail"].contains(&route.kind.as_str()) {
            let mut points = Vec::new();
            for pair in route.vertices.windows(2) {
                let [a,b] = [pair[0],pair[1]];
                let steps = ((a[0]-b[0]).hypot(a[1]-b[1]) / 8.).ceil().max(1.) as usize;
                if steps > 65535 || total + points.len() + steps + 1 > 65536 { return Err("map.routes.limitExceeded".into()); }
                for i in 0..steps {
                    let t = i as f32 / steps as f32;
                    let (x,y) = (a[0]+(b[0]-a[0])*t,a[1]+(b[1]-a[1])*t);
                    points.push([x,y,sample(x,y)]);
                }
            }
            if let Some(p) = route.vertices.last() { points.push([p[0],p[1],sample(p[0],p[1])]); }
            if route.kind == "highway" {
                grade_highway(&mut points);
            }
            route.vertices = points;
        }
        total += route.vertices.len();
        if total > 65536 { return Err("map.routes.limitExceeded".into()); }
    }
    Ok(routes)
}

/// Average the vertical profile over distance along the route. Sampling every
/// four metres in one bend must not give that bend extra weight.
fn grade_highway(points: &mut Vec<[f32; 3]>) {
    let mut distance = vec![0.0];
    for pair in points.windows(2) {
        distance.push(distance.last().unwrap() + (pair[1][0]-pair[0][0]).hypot(pair[1][1]-pair[0][1]));
    }
    let length = *distance.last().unwrap();
    if length < 48.0 { return; }
    let sample = |at: f32| {
        let j = distance.partition_point(|d| *d < at).clamp(1, points.len()-1);
        let t = ((at-distance[j-1])/(distance[j]-distance[j-1]).max(0.0001)).clamp(0.,1.);
        std::array::from_fn::<_,3,_>(|k| points[j-1][k]+t*(points[j][k]-points[j-1][k]))
    };
    let segments = (length/24.).ceil() as usize;
    let spacing = length/segments as f32;
    let mut profile:Vec<_> = (0..=segments).map(|i| {
        let at = i as f32 * spacing;
        let mut p = sample(at);
        let mut z = 0.;
        for j in -8i32..=8 {
            z += sample((at+j as f32*12.).clamp(0.,length))[2]*(9-j.abs()) as f32;
        }
        p[2]=z/81.;
        p
    }).collect();
    // Bound longitudinal grade in both directions for cut/fill on steep relief.
    for i in 1..profile.len() {
        profile[i][2]=profile[i][2].min(profile[i-1][2]+spacing*0.12);
    }
    for i in (0..segments).rev() {
        profile[i][2]=profile[i][2].min(profile[i+1][2]+spacing*0.12);
    }
    *points=profile;
}

/// Grade the full carriageway and blend the shoulder into the original terrain.
/// Choose the nearest segment once per cell to avoid ridges at segment joins.
pub(super) fn roadbed(draft:&Draft, routes:&[Route], heights:&mut [u16]) {
    let side=(heights.len() as f64).sqrt() as usize;
    let cell=draft.side_meters as f32/side as f32;
    let half=draft.side_meters as f32/2.;
    let raw=super::map_editor_terrain::raw_per_meter(draft) as f32;
    let mut nearest=vec![(f32::INFINITY,0.);heights.len()];
    for route in routes.iter().filter(|r|r.kind=="highway" && r.snap_to_ground==Some(true)) {
        for pair in route.vertices.windows(2) {
            let (a,b)=(pair[0],pair[1]);
            let (dx,dy)=(b[0]-a[0],b[1]-a[1]);
            let grid=|v:f32| ((v+half)/cell).clamp(0.,(side-1) as f32) as usize;
            for y in grid(a[1].min(b[1])-48.)..=grid(a[1].max(b[1])+48.) {
                for x in grid(a[0].min(b[0])-48.)..=grid(a[0].max(b[0])+48.) {
                    let (px,py)=(x as f32*cell-half-a[0],y as f32*cell-half-a[1]);
                    let t=((px*dx+py*dy)/(dx*dx+dy*dy).max(0.0001)).clamp(0.,1.);
                    let d=(px-t*dx).hypot(py-t*dy);
                    let hit=&mut nearest[y*side+x];
                    if d<48. && d<hit.0 { *hit=(d,a[2]+t*(b[2]-a[2])); }
                }
            }
        }
    }
    for (h,(distance,z)) in heights.iter_mut().zip(nearest) {
        if !distance.is_finite() { continue; }
        let t=((48.-distance)/24.).clamp(0.,1.);
        let w=t*t*(3.-2.*t);
        *h=(*h as f32 + w*((z+1024.)*raw-*h as f32)).round().clamp(0.,65535.) as u16;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smooth_control_points_roundtrip_and_share_preview_build_samples() {
        let mut draft=super::super::map_editor::defaults(523);
        draft.routes.truncate(1);
        draft.routes[0].smooth=Some(true);
        draft.routes[0].snap_to_ground=Some(true);
        draft.routes[0].vertices=vec![[-4096.,0.,99.],[-1000.,500.,99.],[0.,1000.,99.],[4096.,200.,99.]];
        let root=crate::test_scratch::scratch_base().join(format!("smooth-routes-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let loaded:Draft=serde_json::from_slice(&serde_json::to_vec(&draft).unwrap()).unwrap();
        let heights=super::super::map_editor_terrain::height_field(&root,&loaded).unwrap();
        let resolved=resolve(&loaded,&heights).unwrap();
        assert!(resolved[0].vertices.len()>draft.routes[0].vertices.len());
        assert!(resolved[0].vertices.iter().all(|p| p[0]>=-4096. && p[0]<=4096.));
        let preview=super::super::map_editor::preview(&root,&serde_json::json!({"draft":loaded})).unwrap();
        assert_eq!(preview["resolvedRoutes"],serde_json::to_value(&resolved).unwrap());
        let mut compiled=loaded.clone(); compiled.routes=resolved;
        let encoded=super::super::map_editor_terrain::routes(&compiled).unwrap();
        sc_map::transport::encode_paths(&encoded).unwrap();
        compiled.routes[0].snap_to_ground=Some(false);
        let highway=super::super::map_editor_terrain::highway(&compiled).unwrap();
        assert_eq!(highway.controls[3],*compiled.routes[0].vertices.last().unwrap());
        for kind in ["road","rail","shipping","shore"] {
            let mut manual=loaded.clone();
            manual.routes[0].kind=kind.into();manual.routes[0].snap_to_ground=Some(false);
            let points=resolve(&manual,&heights).unwrap()[0].vertices.clone();
            assert!(points.len()>4);
            assert!(points.iter().all(|p|(p[2]-99.).abs()<0.001));
        }
        // Deleting down to one or zero controls is a valid editable draft.
        draft.routes[0].vertices.truncate(1);
        assert!(super::super::map_editor::preview(&root,&serde_json::json!({"draft":draft})).is_ok());
        assert_eq!(super::super::map_editor::ensure_buildable(&draft).unwrap_err(),"mapEditor.highwayRequired");
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn saved_setting_and_preview_share_the_packaged_heights() {
        let mut draft = super::super::map_editor::defaults(523);
        draft.generation.mode = "noise".into();
        draft.generation.noise = Some(sc_map::procedural::NoiseSettings::default());
        draft.routes[0].snap_to_ground = Some(true);
        draft.routes[0].vertices = vec![[-100.,0.,99.],[100.,0.,99.]];
        let root = crate::test_scratch::scratch_base().join(format!("ground-routes-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let bytes = serde_json::to_vec(&draft).unwrap();
        let loaded: Draft = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(loaded.routes[0].snap_to_ground,Some(true));
        let terrain = super::super::map_editor_terrain::terrain(&root,&loaded).unwrap();
        let resolved = resolve(&loaded,&terrain.heights).unwrap();
        let preview = super::super::map_editor::preview(&root,&serde_json::json!({"draft":loaded})).unwrap();
        assert_eq!(preview["resolvedRoutes"],serde_json::to_value(&resolved).unwrap());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn ground_lanes_follow_interior_relief_and_manual_water_lanes_keep_z() {
        let mut draft = super::super::map_editor::defaults(523);
        draft.side_meters = 32.;
        draft.routes.truncate(1);
        let lane = &mut draft.routes[0];
        lane.vertices = vec![[-16.,0.,99.],[8.,0.,99.]];
        let heights = vec![32768,33088,33408,32768].repeat(4);
        for kind in ["highway","road","rail"] {
            draft.routes[0].kind = kind.into();
            draft.routes[0].snap_to_ground = Some(true);
            let resolved = resolve(&draft,&heights).unwrap();
            assert_eq!(resolved[0].vertices.len(),4);
            assert_eq!(resolved[0].vertices[1][2],10.);
            assert_eq!(resolved[0].vertices[2][2],20.);
            let raised: Vec<u16> = heights.iter().map(|v| v + 32).collect();
            assert_eq!(resolve(&draft,&raised).unwrap()[0].vertices[2][2],21.);
            assert_eq!(draft.routes[0].vertices[0][2],99.);
        }
        for setting in [None,Some(false)] {
            draft.routes[0].snap_to_ground = setting;
            assert_eq!(resolve(&draft,&heights).unwrap()[0].vertices,draft.routes[0].vertices);
        }
        draft.routes[0].kind = "shipping".into();
        draft.routes[0].snap_to_ground = Some(true);
        assert_eq!(resolve(&draft,&heights).unwrap()[0].vertices,draft.routes[0].vertices);
    }
}

// Linear scene RGB -> linear SDR. Compress luminance first, then limit
// chroma along the original hue direction so bright glass rolls into white.
fn cinematic_sdr(exposed:vec3f)->vec3f {
 let rgb=max(exposed,vec3f(0.));
 let y=dot(rgb,vec3f(.2126,.7152,.0722));
 let x=pow(y/.56,1.16);
 let l=x/(1.+x);
 let chroma=(rgb-vec3f(y))*(l/max(y,1e-6));
 let peak=max(max(chroma.r,chroma.g),chroma.b);
 let weight=mix(.72,.49,smoothstep(.42,.92,l));
 return vec3f(l)+chroma*min(weight,(1.-l)/max(peak,1e-6));
}

// Fill the gaps between model volumes (props, ledges, wall/ground seams).
// Reject silhouettes across depth jumps and fade below pixel resolution.
fn contact_visibility(p:vec2i,size:vec2i,center:vec3f,n:vec3f)->f32 {
 let radius=2.5;
 let pixels=.5*f32(size.y)*radius/(length(frame.up.xyz)*max(1.,dot(center,frame.forward.xyz)));
 if pixels<=1. {return 1.;}
 var obscurance=0.;
 var dir=vec2f(1.,0.);
 if miniature {
   // One horizon per direction. Overlapping pieces of the same wall
   // should not darken the ground multiple times. Radius is in metres.
   for(var i=0;i<6;i++){
     var horizon=0.;
     for(var j=0;j<3;j++){
       let r=f32(j+1)/3.;
       let q=p+vec2i(round(dir*max(1.,r*r*min(64.,pixels))));
       if any(q<vec2i(0)) || any(q>=size){continue;}
       let v=surface_point(q,size)-center;
       let d2=max(dot(v,v),1e-8);
       let elevation=saturate((dot(n,v)-.025)*inverseSqrt(d2)-.06);
       horizon=max(horizon,elevation*saturate(1.-d2/(radius*radius)));
     }
     obscurance+=horizon*horizon;
     dir=mat2x2f(.5,.8660254,-.8660254,.5)*dir;
   }
   return 1.-min(.56,obscurance/6.*smoothstep(1.,4.,pixels));
 }
 for(var i=0;i<16;i++){
   let t=(f32(i)+.5)/16.;
   let offset=vec2i(round(dir*max(1.,t*min(64.,pixels))));
   let v=surface_point(p+offset,size)-center;
   let d2=max(dot(v,v),1e-8);
   let facing=max(0.,(dot(n,v)-.025)*inverseSqrt(d2)-.08);
   obscurance+=facing*saturate(1.-d2/(radius*radius));
   dir=mat2x2f(-.7373689,.6754903,-.6754903,-.7373689)*dir;
 }
 return 1.-min(.52,obscurance*(2.3/16.)*smoothstep(1.,4.,pixels));
}

// Short-range, one-bounce diffuse estimate. Project a disk of fixed world
// radius, reject background, silhouettes and coplanar neighbours. Fixed
// normalization prevents a lone bright sample from filling the entire disk.
fn diffuse_return(p:vec2i,size:vec2i,center:vec3f,n:vec3f)->vec3f {
 let radius=12.;
 let pixels=.5*f32(size.y)*radius/(length(frame.up.xyz)*max(1.,dot(center,frame.forward.xyz)));
 if pixels<=1. {return vec3f(0.);}
 var total=vec3f(0.);
 var dir=vec2f(.8,.6);
 for(var i=0;i<12;i++){
   let r=(f32(i)+.5)/12.;
   let q=p+vec2i(round(dir*max(1.,r*r*min(80.,pixels))));
   dir=mat2x2f(-.7373689,.6754903,-.6754903,-.7373689)*dir;
   if any(q<vec2i(0)) || any(q>=size) {continue;}
   let v=surface_point(q,size)-center;
   let d2=max(dot(v,v),1e-8);
   let cos_theta=saturate((dot(n,v)-.04)*inverseSqrt(d2)-.08);
   let w=cos_theta*saturate(1.-d2/(radius*radius));
   if w<=0. {continue;}
   let donor=max(vec3f(0.),textureLoad(scene,q,0).rgb);
   let peak=max(donor.r,max(donor.g,donor.b));
   total+=donor*(w/max(1.,peak));
 }
 return total*(.62/12.)*smoothstep(1.,5.,pixels);
}

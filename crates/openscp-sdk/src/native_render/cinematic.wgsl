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

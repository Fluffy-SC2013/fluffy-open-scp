// Z-up, linear radiance. SimCity-dev-ida.c cSunSky::UpdatePerezConstants,
// FillShaderData. Daylight base turbidity T=2.5, analytic rather than LUT.
struct Frame {
 right:vec4f, up:vec4f, forward:vec4f, eye:vec4f,
 close:mat4x4f, distant:mat4x4f, clip:vec4f, sky:vec4f, weather:vec4f,
 middle:mat4x4f,
}
@group(0) @binding(0) var scene:texture_2d<f32>;
@group(0) @binding(1) var depth:texture_depth_2d;
@group(0) @binding(2) var<uniform> frame:Frame;
@group(0) @binding(3) var near_shadow:texture_depth_2d;
@group(0) @binding(4) var far_shadow:texture_depth_2d;
@group(0) @binding(5) var compare:sampler_comparison;
@group(0) @binding(14) var middle_shadow:texture_depth_2d;
@vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f{
 return vec4f(f32(i&2u)*2.-1.,f32(i&1u)*4.-1.,0.,1.);
}
// A sparse high cloud layer projected along the world ray. Keep the
// same sky in every frame without screen-space texture drift.
fn cloud_hash(p:vec2f)->f32{
 let q=fract(vec3f(p.xyx)*vec3f(.1031,.103,.0973));
 let r=q+dot(q,q.yzx+33.33);
 return fract((r.x+r.y)*r.z);
}
fn cloud_noise(p:vec2f)->f32{
 let i=floor(p);
 let t=smoothstep(vec2f(0.),vec2f(1.),fract(p));
 return mix(mix(cloud_hash(i),cloud_hash(i+vec2f(1.,0.)),t.x),
            mix(cloud_hash(i+vec2f(0.,1.)),cloud_hash(i+1.),t.x),t.y);
}
fn sky_color(dir:vec3f,g:f32,sunZ:f32)->vec3f{
 let clear=atmosphere(dir.z,g,sunZ,frame.clip.w,frame.sky);
 var p=dir.xy/max(.03,dir.z)*vec2f(.75,1.4);
 var sum=0.;
 var weight=.54;
 for(var i=0;i<6;i++){
  sum+=weight*cloud_noise(p);
  p=mat2x2f(1.65,1.24,-1.24,1.65)*p+vec2f(13.2,8.1);
  weight*=.5;
 }
 let haze=smoothstep(.51,.82,sum)*smoothstep(.025,.22,dir.z);
 return mix(clear,vec3f(.94,.94,.95),haze*.54*(1.-frame.clip.w))+smoothstep(.99994,.999957,g);
}
fn coverage(q:vec3f)->f32{
 return 1.-smoothstep(.87,.99,max(abs(q.x),abs(q.y)));
}
fn pcf(tex:texture_depth_2d,q:vec3f,span:f32,cosine:f32)->f32{
 let uv=q.xy*vec2f(.5,-.5)+.5;
 let px=1./f32(textureDimensions(tex).x);
 let slope=sqrt(max(0.,1.-cosine*cosine))/max(.15,cosine);
 let biased=q.z-(.035+span*px*(.5+1.45*slope))/8192.;
 let z=select(biased,1.-biased,frame.clip.x<0.);
 let tap=px*vec2f(.58,.24);
 let v=.25*(textureSampleCompareLevel(tex,compare,uv+tap,z)+textureSampleCompareLevel(tex,compare,uv-tap,z)
 +textureSampleCompareLevel(tex,compare,uv+vec2f(-tap.y,tap.x),z)+textureSampleCompareLevel(tex,compare,uv+vec2f(tap.y,-tap.x),z));
 return v*v;
}
fn shadow(p:vec3f,cosine:f32)->f32{
 let close=(frame.close*vec4f(p,1.)).xyz;
 let wide=(frame.distant*vec4f(p,1.)).xyz;
 let f=coverage(close);
 // The 640 -> 6000 m gap otherwise makes the texel footprint jump 9.375x.
 // Evaluate two filters only in the overlap. The outer fade goes to sunlight.
 if miniature && f<1. {
   let mid=(frame.middle*vec4f(p,1.)).xyz;
   let m=coverage(mid);
   var shade=1.;
   if m<1. && coverage(wide)>0. {
     shade=mix(1.,pcf(far_shadow,wide,6000.,cosine),coverage(wide));
   }
   if m>0. {shade=mix(shade,pcf(middle_shadow,mid,1920.,cosine),m);}
   if f>0. {shade=mix(shade,pcf(near_shadow,close,640.,cosine),f);}
   return shade;
 }
 var v=1.;
 if f<1. {v=mix(1.,pcf(far_shadow,wide,6000.,cosine),coverage(wide));}
 if f>0. {v=mix(v,pcf(near_shadow,close,640.,cosine),f);}
 return v;
}
// hejlToneMapPS returns display RGB. Undo the hardware sRGB encode
// in advance, leaving FXAA and PNG readback on the same color contract.
fn filmic(c:vec3f)->vec3f{
 if cinematic {return cinematic_sdr(c*frame.clip.z);}
 let x=max(c*frame.clip.z-.004,vec3f(0.));
 let rgb=x*(6.2*x+.5)/(x*(6.2*x+1.7)+.06);
 return select(pow((rgb+.055)/1.055,vec3f(2.4)),rgb/12.92,rgb<=vec3f(.04045));
}
// AtmosphericDensity, using the continuous limit for horizontal rays.
fn optical_depth(world:vec3f,depth_fraction:f32)->f32{
 let delta=world-frame.eye.xyz;
 let far=depth_fraction>.99;
 // Static snapshot uses the midpoint of both sine cycles.
 let density=select(frame.weather.x,frame.weather.z,far);
 let a=select(frame.weather.y,frame.weather.w,far);
 let t=a*delta.z/1024.;
 let start=exp(-a*(frame.eye.z+870.)/1024.);
 var avg=start*(1.-.5*t);
 if abs(t)>.001 {avg=start*(1.-exp(-t))/t;}
 return length(delta)/1024.*density*avg;
}
@fragment fn fs(@builtin(position) pos:vec4f)->@location(0) vec4f{
 let pixel=vec2i(pos.xy);
 let uv=pos.xy/vec2f(textureDimensions(scene))-vec2f(frame.up.w,frame.forward.w);
 let ray=frame.forward.xyz+frame.right.xyz*(2.*uv.x-1.)+frame.up.xyz*(1.-2.*uv.y);
 let dir=normalize(ray);
 let sun=normalize(vec3f(-.96,-.24,.70));
 let g=dot(dir,sun);
 let z=textureLoad(depth,pixel,0);
 let reversed=frame.clip.x<0.;
 let inv_depth=select(mix(frame.clip.x,frame.clip.y,z),mix(frame.clip.y,-frame.clip.x,z),reversed);
 let world=frame.eye.xyz+ray/inv_depth;
 let plane=cross(dpdy(world),dpdx(world));
 let n=plane*inverseSqrt(max(1e-20,dot(plane,plane)));
 let overview=miniature && frame.right.w>0.;
 if select(z>=1.,z<=0.,reversed){
   if overview {return vec4f(.018,.024,.032,1.);}
   if miniature {return vec4f(sky_color(dir,g,sun.z)*frame.clip.z,log2(1./frame.clip.y));}
   return vec4f(filmic(sky_color(dir,g,sun.z)),1.);
 }
 let surface=textureLoad(scene,pixel,0);
 let c=surface.rgb;
 let ndl=clamp(dot(n,sun),0.,1.);
 // The facade already contains colored illumination and reflection.
 // Approximate shadow transfer on the combined target with scalar
 // visibility, without applying a second colored light to the result.
 let p=frame.clip.w;
 var radiance=c;
 if textureDimensions(light_map).x>1u {
   let light=textureLoad(light_map,pixel,0);
   let stock=light.a==2048.;
   let ambient=select(f32(u32(max(0.,light.a-1.))>>5u)/31.,light.g,stock);
   let bounce=select(light.rgb,vec3f(0.),stock);
   var visibility=light.r;
   if !miniature || !stock {visibility=shadow(world,ndl);}
   radiance=select(c,c*(.38*ambient+.62*visibility*ndl+bounce)/(.38+.62*ndl),surface.a>.5);
   // Only the stock AO path lacks indirect illumination. Read *lit* scene
   // colour here, never the normals held in the earlier geometry prepass.
   if miniature && stock && !overview {
     let fill=diffuse_return(pixel,vec2i(textureDimensions(scene)),world-frame.eye.xyz,n);
     radiance+=min(c,vec3f(.85))*fill;
   }
 } else {
   radiance=c*(.38+.62*shadow(world,ndl)*ndl)/(.38+.62*ndl);
 }
 if overview {return vec4f(radiance*.35*frame.clip.z,1.);}
 // Linear view depth, not the hardware perspective depth.
 let density=optical_depth(world,frame.clip.y/inv_depth);
 let tau=exp(-density*density);
 if cinematic {
   // Match the horizon of the rendered sky. The stock scatter lobe
   // points higher and produces a blue seam when applied to clear air.
   let horizon=atmosphere(0.,g,sun.z,p,frame.sky);
   // Keep the regional quadratic falloff, with a 10 km clear-air scale.
   let path=(world-frame.eye.xyz)/10000.;
   let air=exp(-dot(path,path));
   if miniature {
     // Keep highlights linear through the aperture. Store log view distance
     // so FP16 depth retains the same relative precision across the city.
     return vec4f(mix(horizon,radiance*.35,min(tau,air))*frame.clip.z,-log2(inv_depth));
   }
   return vec4f(filmic(mix(horizon,radiance*.35,min(tau,air))),1.);
 }
 let mu=mix(saturate(1.-g)*.2,1.,abs(dir.z))+.01;
 let scatter=atmosphere(mu,g,sun.z,p,frame.sky)*1.5;
 return vec4f(filmic(mix(scatter,radiance*.35,tau)),1.);
}

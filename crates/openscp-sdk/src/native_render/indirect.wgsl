// SimCity_App 40212002:3 writeDirAO and writeBounceLight.
// Estimate the missing volume's cap and tint from visible neighbours.
@group(0) @binding(6) var light_map:texture_2d<f32>;
fn surface_point(p:vec2i,size:vec2i)->vec3f{
 let q=clamp(p,vec2i(0),size-1);
 let uv=(vec2f(q)+.5)/vec2f(size)-vec2f(frame.up.w,frame.forward.w);
 let ray=frame.forward.xyz+frame.right.xyz*(2.*uv.x-1.)+frame.up.xyz*(1.-2.*uv.y);
 let z=textureLoad(depth,q,0);
 let inv=select(mix(frame.clip.x,frame.clip.y,z),mix(frame.clip.y,-frame.clip.x,z),frame.clip.x<0.);
 return ray/inv;
}
fn shorter(a:vec3f,b:vec3f)->vec3f{return select(b,a,dot(a,a)<dot(b,b));}
fn projected(c:f32,w:f32)->f32{
 let c0=1.-2.*w;
 let s0=sqrt(max(1e-10,1.-c0*c0));
 let t=saturate((c+s0)/(2.*s0));
 let lo=saturate(-c0);
 let hi=saturate(c0);
 return mix(lo*lo,1.-hi*hi,t);
}
fn surface_normal(p:vec2i,size:vec2i,center:vec3f)->vec3f{
 let x=vec2i(1,0);
 let y=vec2i(0,1);
 let a=shorter(surface_point(p+x,size)-center,center-surface_point(p-x,size));
 let b=shorter(surface_point(p+y,size)-center,center-surface_point(p-y,size));
 let plane=cross(b,a);
 return plane*inverseSqrt(max(1e-20,dot(plane,plane)));
}
@fragment fn gather(@builtin(position) pos:vec4f)->@location(0) vec4f{
 let p=vec2i(pos.xy);
 let size=vec2i(textureDimensions(scene));
 let center=surface_point(p,size);
 let n=surface_normal(p,size,center);
 let ndl=saturate(dot(n,normalize(vec3f(-.96,-.24,.70))));
 let direct=shadow(center+frame.eye.xyz,ndl);
 if textureDimensions(ao_result).x>1u {
   var ao=textureLoad(ao_result,p,0);
   if cinematic {
     // Use the stronger occluder only. Do not darken direct sun or emission.
     let contact=contact_visibility(p,size,center,n);
     if frame.eye.w>0. {ao.g=min(ao.g,contact);}
     else {ao.a=min(ao.a,contact);}
   }
   // Keep the full UNORM8 visibility instead of reducing it to five bits.
   if frame.eye.w>0. {
     // Only a fully opaque normal writer proves a hidden facade. Water and
     // decals can transmit a more distant surface. Leave those pixels open.
     let z=select(0.,textureLoad(depth,p,0),frame.clip.x<0. && textureLoad(scene,p,0).a==0.);
     return vec4f(direct,ao.g,z,2048.);
   }
   return vec4f(ao.rgb,1.+round(31.*direct)+32.*round(31.*saturate(ao.a)));
 }
 // Legacy callers without geometry retain screen-space gathering.
 let span=3.*f32(size.y)/(length(frame.up.xyz)*max(1.,dot(center,frame.forward.xyz)));
 var cap=vec3f(0.);
 var tint=vec3f(0.);
 var weight=0.;
 var dir=vec2f(1.,0.);
 if span>=1. {
   for(var i=0;i<32;i++){
     let t=(f32(i)+.5)/32.;
     let q=clamp(p+vec2i(round(dir*max(1.,t*span))),vec2i(0),size-1);
     let v=surface_point(q,size)-center;
     let d2=max(1e-8,dot(v,v));
     let axis=v*inverseSqrt(d2);
     let w=saturate((dot(n,v)-.025)*inverseSqrt(d2))*saturate(1.-d2/36.);
     cap+=w*axis;
     weight+=w;
     tint+=textureLoad(scene,q,0).rgb*w;
     dir=mat2x2f(-.7373689,.6754903,-.6754903,-.7373689)*dir;
   }
 }
 let c=dot(n,cap)*inverseSqrt(max(dot(cap,cap),1e-10));
 let pw=projected(c,.5*weight/32.*smoothstep(1.,4.,span));
 // The contact kernel cannot see the plaza below a projecting canopy.
 // Project a second, downward lobe in world space, also for rolled shots.
 var indirect=.7*pw*tint/max(weight,1e-6);
 if n.z<0. {
   var ground=vec3f(0.);
   var coverage_sum=0.;
   for(var i=0;i<16;i++){
     let h=6.+f32(i)*1.5;
     let target_point=center+vec3f(dir*h*.5,-h);
     let z=dot(target_point,frame.forward.xyz);
     let uv=.5+.5*vec2f(dot(target_point,frame.right.xyz)/dot(frame.right.xyz,frame.right.xyz),
                          -dot(target_point,frame.up.xyz)/dot(frame.up.xyz,frame.up.xyz))/max(.01,z)+vec2f(frame.up.w,frame.forward.w);
     dir=mat2x2f(-.7373689,.6754903,-.6754903,-.7373689)*dir;
     if z<=0. || any(uv<vec2f(0.)) || any(uv>=vec2f(1.)){continue;}
     let q=vec2i(uv*vec2f(size));
     let v=surface_point(q,size)-center;
     let falloff=saturate(1.-dot(v,v)/(48.*48.));
     let w=falloff*saturate(-v.z*inverseSqrt(max(1e-8,dot(v,v))));
     ground+=textureLoad(scene,q,0).rgb*w;
     coverage_sum+=w;
   }
   indirect+=.7*(1.-pw)*(-n.z)*ground/max(4.,coverage_sum);
 }
 return vec4f(indirect,1.+round(31.*direct)+32.*round(31.*(1.-pw)));
}

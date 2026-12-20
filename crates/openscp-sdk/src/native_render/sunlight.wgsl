// Z-up, linear radiance. SimCity-dev-ida.c cSunSky::UpdatePerezConstants,
// FillShaderData. Clear-weather turbidity T=2, analytic rather than LUT.
struct Frame {
 right:vec4f, up:vec4f, forward:vec4f, eye:vec4f,
 close:mat4x4f, distant:mat4x4f, clip:vec4f,
}
@group(0) @binding(0) var scene:texture_2d<f32>;
@group(0) @binding(1) var depth:texture_depth_2d;
@group(0) @binding(2) var<uniform> frame:Frame;
@group(0) @binding(3) var near_shadow:texture_depth_2d;
@group(0) @binding(4) var far_shadow:texture_depth_2d;
@group(0) @binding(5) var compare:sampler_comparison;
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
 let clear=atmosphere(dir.z,g,sunZ,frame.clip.w);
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
 let z=q.z-(.035+span*px*(.5+1.45*slope))/8192.;
 let tap=px*vec2f(.58,.24);
 let v=.25*(textureSampleCompareLevel(tex,compare,uv+tap,z)+textureSampleCompareLevel(tex,compare,uv-tap,z)
 +textureSampleCompareLevel(tex,compare,uv+vec2f(-tap.y,tap.x),z)+textureSampleCompareLevel(tex,compare,uv+vec2f(tap.y,-tap.x),z));
 return v*v;
}
fn shadow(p:vec3f,cosine:f32)->f32{
 let close=(frame.close*vec4f(p,1.)).xyz;
 let wide=(frame.distant*vec4f(p,1.)).xyz;
 let f=coverage(close);
 var v=1.;
 if f<1. {v=mix(1.,pcf(far_shadow,wide,6000.,cosine),coverage(wide));}
 if f>0. {v=mix(v,pcf(near_shadow,close,640.,cosine),f);}
 return v;
}
@fragment fn fs(@builtin(position) pos:vec4f)->@location(0) vec4f{
 let pixel=vec2i(pos.xy);
 let uv=pos.xy/vec2f(textureDimensions(scene));
 let ray=frame.forward.xyz+frame.right.xyz*(2.*uv.x-1.)+frame.up.xyz*(1.-2.*uv.y);
 let dir=normalize(ray);
 let sun=normalize(vec3f(-.96,-.24,.70));
 let g=dot(dir,sun);
 let z=textureLoad(depth,pixel,0);
 let world=frame.eye.xyz+ray/mix(frame.clip.x,frame.clip.y,z);
 let plane=cross(dpdy(world),dpdx(world));
 let n=plane*inverseSqrt(max(1e-20,dot(plane,plane)));
 if z>=1.{
   return vec4f(sky_color(dir,g,sun.z),1.);
 }
 let c=textureLoad(scene,pixel,0).rgb;
 let ndl=clamp(dot(n,sun),0.,1.);
 let visibility=shadow(world,ndl);
 // Cool sky fill, warm sunlight. Remove only the directional component.
 let ambient=mix(vec3f(.31,.315,.33),vec3f(.29,.36,.48),clamp(.5+.5*n.z,0.,1.));
 let light=ambient+visibility*vec3f(1.07,.99,.84)*ndl;
 let p=frame.clip.w;
 // Approximate dusty daylight response on the LDR target.
 let dusty=vec3f(.29,.275,.238)+visibility*vec3f(.91,.82,.64)*ndl;
 let radiance=c*mix(light,dusty,p)/(.38+.62*ndl);
 // Smooth highlight shoulder in linear light before the sRGB output.
 let hi=max(radiance-.72,vec3f(0.));
 let lit=min(radiance,vec3f(.72))+.28*hi/(.28+hi);
 let dist=length(world-frame.eye.xyz)/1024.;
 let h=max(0.,.5*(frame.eye.z+world.z)-frame.clip.z)/1024.;
 let density=dist*(.15*(1.+1.25*p)*exp(-2.*h)+.12*exp(-.001*h));
 let tau=exp(-density*density-.21*p*dist*exp(-2.*h));
 let mu=mix(abs(1.-g)*.2,1.,abs(dir.z));
 let scatter=atmosphere(mu,g,sun.z,p)*mix(vec3f(1.5),vec3f(.52,.47,.35),p);
 return vec4f(mix(scatter,lit,tau),1.);
}
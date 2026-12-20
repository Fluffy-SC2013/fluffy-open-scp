@group(0) @binding(0) var<uniform> camera:mat4x4f;
@group(0) @binding(1) var<uniform> seconds:f32;
@group(0) @binding(2) var<storage,read> plumes:array<array<vec4f,8>>;
@group(0) @binding(3) var atlas:texture_2d<f32>;
@group(0) @binding(4) var filtering:sampler;
struct Sprite {
 @builtin(position) clip:vec4f,
 @location(0) uv:vec2f,
 @location(1) tint:vec4f,
}
fn curve(v:vec4f,t:f32)->f32{
 let x=t*3.;
 let i=min(u32(x),2u);
 return mix(v[i],v[i+1u],x-f32(i));
}
@vertex fn vs(@builtin(instance_index) instance:u32,@builtin(vertex_index) vertex:u32)->Sprite{
 let s=plumes[instance/48u];
 let slot=f32(instance%48u);
 if slot>=s[2].z {return Sprite(vec4f(2.,2.,2.,1.),vec2f(0.),vec4f(0.));}
 let seed=f32(instance)+1.;
 let rand=fract(sin(seed*vec4f(3.17,2.47,4.1,1.04))*4173.15);
 let t=fract(seconds/s[0].w+(slot+rand.x)/s[2].z);
 let age=t*s[0].w;
 let dir=mix(vec3f(s[7].xy,s[5].w),vec3f(s[7].zw,s[6].w),rand.yzw);
 let velocity=dir*mix(s[2].x,s[2].y,rand.x);
 // Integrated linear drag and constant wind acceleration.
 let drag=max(s[1].w,.0001);
 let travel=(1.-exp(-drag*age))/drag;
 let linear=select(travel,age,s[1].w<.001);
 let accel=select((age-travel)/drag,.5*age*age,s[1].w<.001);
 let pos=s[0].xyz+linear*velocity+accel*s[1].xyz;
 let uv=array(vec2f(0,0),vec2f(1,0),vec2f(0,1),vec2f(0,1),vec2f(1,0),vec2f(1,1))[vertex];
 let basis=transpose(camera);
 let world=pos+(normalize(basis[0].xyz)*(uv.x-.5)+normalize(basis[1].xyz)*(.5-uv.y))*curve(s[3],t)*s[2].w;
 let tile=vec2f(uv.x,(floor(t*16.)+mix(.01,.99,uv.y))/16.);
 return Sprite(camera*vec4f(world,1.),tile,vec4f(mix(s[5].rgb,s[6].rgb,t),curve(s[4],t)));
}
@fragment fn fs(v:Sprite)->@location(0) vec4f{
 return textureSample(atlas,filtering,v.uv)*v.tint;
}

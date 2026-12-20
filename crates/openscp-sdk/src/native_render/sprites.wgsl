@group(0) @binding(0) var<uniform> camera:mat4x4f;
@group(0) @binding(1) var<uniform> seconds:f32;
@group(0) @binding(2) var<storage,read> plumes:array<array<vec4f,15>>;
@group(0) @binding(3) var atlas:texture_2d<f32>;
@group(0) @binding(4) var filtering:sampler;
struct Sprite {
 @builtin(position) clip:vec4f,
 @location(0) uv:vec2f,
 @location(1) tint:vec4f,
 @location(2) additive:f32,
}
fn curve(v:vec4f,t:f32)->f32{
 let x=t*3.;
 let i=min(u32(x),2u);
 return mix(v[i],v[i+1u],x-f32(i));
}
@vertex fn vs(@builtin(instance_index) instance:u32,@builtin(vertex_index) vertex:u32)->Sprite{
 let s=plumes[instance/48u];
 let slot=f32(instance%48u);
 if slot>=s[2].z {return Sprite(vec4f(2.,2.,2.,1.),vec2f(0.),vec4f(0.),0.);}
 let seed=f32(instance)+1.;
 let phase=seconds/s[0].w+(slot+fract(sin(seed*3.17)*4173.15))/s[2].z;
 let t=fract(phase);
 let rand=fract(sin((seed+floor(phase)*17.31)*vec4f(3.17,2.47,4.1,1.04))*4173.15);
 let age=t*s[0].w;
 let dir=mix(vec3f(s[7].xy,s[5].w),vec3f(s[7].zw,s[6].w),rand.yzw);
 let velocity=dir*mix(s[2].x,s[2].y,rand.x);
 // Integrated linear drag and constant wind acceleration.
 let drag=max(s[1].w,.0001);
 let travel=(1.-exp(-drag*age))/drag;
 let linear=select(travel,age,s[1].w<.001);
 let accel=select((age-travel)/drag,.5*age*age,s[1].w<.001);
 let start=mix(s[5].xyz,s[6].xyz,rand.zxy);
 let pos=s[0].xyz+start+linear*velocity+accel*s[1].xyz;
 let uv=array(vec2f(0,0),vec2f(1,0),vec2f(0,1),vec2f(0,1),vec2f(1,0),vec2f(1,1))[vertex];
 let basis=transpose(camera);
 let horizontal=s[8].w==5.;
 let right=select(normalize(basis[0].xyz),vec3f(1.,0.,0.),horizontal);
 let up=select(normalize(basis[1].xyz),vec3f(0.,1.,0.),horizontal);
 let angle=curve(s[13],t)*6.2831853;
 let local=mat2x2f(cos(angle),sin(angle),-sin(angle),cos(angle))*vec2f(uv.x-.5,.5-uv.y);
 let world=pos+(right*local.x*max(.01,curve(s[14],t))+up*local.y)*curve(s[3],t)*s[2].w;
 let grid=s[8].xy;
 let frames=grid.x*grid.y;
 let frame=floor(s[9].x+floor(rand.w*s[8].z)+s[9].y*select(age,t*frames,s[9].z>0.));
 let offset=vec2f(frame%grid.x,floor(frame/grid.x)%grid.y);
 let tile=(offset+mix(vec2f(.01),vec2f(.99),uv))/grid;
 let tint=vec3f(curve(s[10],t),curve(s[11],t),curve(s[12],t));
 return Sprite(camera*vec4f(world,1.),tile,vec4f(tint,curve(s[4],t)),s[9].w);
}
@fragment fn fs(v:Sprite)->@location(0) vec4f{
 let c=textureSample(atlas,filtering,v.uv)*v.tint;
 return vec4f(c.rgb*c.a,c.a*(1.-v.additive));
}

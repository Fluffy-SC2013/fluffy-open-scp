// Daytime building4 color path from tests/consumer/examples/city_draw.html.
// Separate bindings keep the original position stream and pick IDs intact.
@group(0) @binding(0) var<uniform> camera:mat4x4f;
@group(0) @binding(1) var<storage,read> attributes:array<f32>;
@group(0) @binding(2) var<storage,read> params:array<vec4f>;
@group(0) @binding(3) var tint:texture_2d<f32>;
@group(0) @binding(4) var palette:texture_2d<f32>;
@group(0) @binding(5) var linear_filter:sampler;
@group(0) @binding(6) var<uniform> sea:f32;

struct Vertex {
 @builtin(position) clip:vec4f,
 @location(0) world:vec3f,
 @location(1) uv:vec4f,
 @location(2) column:f32,
}
@vertex fn building(@location(0) p:vec3f,@location(1) x:vec4f,@location(2) y:vec4f,
 @location(3) z:vec4f,@location(4) t:vec4f,@builtin(vertex_index) i:u32)->Vertex{
 let world=mat4x4f(x,y,z,t)*vec4f(p,1.);
 let k=i*5u;
 return Vertex(camera*world,world.xyz,vec4f(attributes[k],attributes[k+1u],
  attributes[k+2u],attributes[k+3u]),attributes[k+4u]);
}
@vertex fn region_ground(@location(0) p:vec3f,@builtin(vertex_index) i:u32)->Vertex{
 let k=3u*i;
 return Vertex(camera*vec4f(p,1.),p,vec4f(attributes[k],attributes[k+1u],attributes[k+2u],0.),0.);
}
@vertex fn ground(@location(0) p:vec3f)->Vertex{
 return Vertex(camera*vec4f(p,1.),p,vec4f(0.),0.);
}
fn light(n:vec3f)->f32{
 return .38+.62*max(0.,dot(n,normalize(vec3f(-.96,-.24,.70))));
}
fn tile(uv:vec2f,r:vec4f)->vec4f{
 let a=r.zw;
 let b=a+r.xy;
 let inset=.5*min(abs(r.xy),1./vec2f(textureDimensions(tint)));
 let at=clamp(a+uv*r.xy,min(a,b)+inset,max(a,b)-inset);
 return textureSampleLevel(tint,linear_filter,at,0.);
}
fn pigment(u:f32,value:vec4f)->vec3f{
 let at=vec2f(u,0.)+(value.rg+.5)/vec2f(512.,16.);
 let size=textureDimensions(palette);
 return textureLoad(palette,vec2i(clamp(at*vec2f(size),vec2f(0.),vec2f(size)-1.)),0).rgb;
}
@fragment fn facade(v:Vertex)->@location(0) vec4f{
 let n=normalize(cross(dpdy(v.world),dpdx(v.world)));
 let stride=arrayLength(&params)/4u;
 let c=min(u32(floor(v.column+.5)),stride-1u);
 let pal=params[c];
 let wall=tile(fract(v.uv.xy),params[c+stride]);
 if wall.a<.5 {discard;}
 let top=params[c+2u*stride];
 let pad=params[c+3u*stride].xy;
 let local=fract(v.uv.zw)*(1.+pad)-.5*pad;
 var overlay=vec4f(0.);
 if all(abs(top.xy)>vec2f(1e-6)) && all(abs(local-.5)<=vec2f(.5)){
   overlay=tile(local,top);
 }
 let albedo=mix(pigment(pal.x,wall),pigment(pal.y,overlay),overlay.a)
             *mix(wall.b,overlay.b,overlay.a)*2.;
 return vec4f(albedo*light(n),1.);
}

// World-anchored color variation, independent of camera and frame time.
fn hash(p:vec2f)->f32{
 let q=fract(vec3f(p.xyx)*.1031);
 let r=q+dot(q,q.yzx+33.33);
 return fract((r.x+r.y)*r.z);
}
fn noise(p:vec2f)->f32{
 let a=floor(p);
 let f=smoothstep(vec2f(0.),vec2f(1.),fract(p));
 return mix(mix(hash(a),hash(a+vec2f(1.,0.)),f.x),
            mix(hash(a+vec2f(0.,1.)),hash(a+1.),f.x),f.y);
}
// Derivative of the same smooth value noise in metres. Attenuate
// sub-pixel bumps before they shimmer under camera motion.
fn soil_slope(p:vec2f)->vec2f {
 let cell=floor(p);
 let uv=fract(p);
 let blend=uv*uv*(3.-2.*uv);
 let a=hash(cell);
 let b=hash(cell+vec2f(1.,0.));
 let c=hash(cell+vec2f(0.,1.));
 let d=hash(cell+1.);
 return 6.*uv*(1.-uv)*vec2f(mix(b-a,d-c,blend.y),mix(c-a,d-b,blend.x));
}
@fragment fn terrain(v:Vertex)->@location(0) vec4f{
 let n=normalize(cross(dpdy(v.world),dpdx(v.world)));
 let z=v.world.z-sea;
 let p=v.world.xy;
 let variation=.62*noise(p/176.)+.28*noise(p/44.)+.1*noise(p/9.);
 let grass=mix(vec3f(.047,.115,.041),vec3f(.31,.39,.12),variation);
 let stone=vec3f(.29,.25,.205)*(.78+.22*sin(z*.35)+.28*variation);
 let rock=smoothstep(.035,.29,1.-abs(n.z)+.065*(variation-.5));
 let shore=mix(vec3f(.57,.44,.27),grass,smoothstep(.5,6.,z+variation));
 let land=mix(shore,stone,rock)*light(n*sign(n.z));
 let submerged=mix(vec3f(.075,.30,.32),vec3f(.015,.09,.16),smoothstep(0.,26.,-z));
 return vec4f(mix(submerged,land,smoothstep(-.4,.3,z)),1.);
}
// src/components/map/terrain-material.ts, converted from Y-up to Z-up.
@group(0) @binding(7) var<uniform> settings:vec2f;
@group(0) @binding(8) var faces:texture_2d_array<f32>;
@group(0) @binding(9) var eco:texture_2d<f32>;
@group(0) @binding(10) var tiled:sampler;
@fragment fn region(v:Vertex)->@location(0) vec4f{
 let p=v.world.xy;
 let n=normalize(v.uv.xyz);
 let up=abs(n.z);
 let flatness=pow(up,16.);
 let field=textureSampleLevel(eco,tiled,(p/16.+.5)/vec2f(textureDimensions(eco))+.5,0.);
 let growth=sqrt(max(0.,field.r*field.b));
 let z=v.world.z-settings.x;
 let beach=noise(p/30.)*2.75-.3875;
 let grass=sign(growth)*clamp(growth+(noise(p/96.)-.5)*.16,0.,1.)*flatness*clamp(z-1.-beach,0.,1.);
 let uv=(p+16384.)/64.;
 var base=mix(textureSample(faces,tiled,uv,0).rgb,textureSample(faces,tiled,uv,1).rgb,grass);
 base=mix(base,textureSample(faces,tiled,uv,3).rgb,clamp(.3+beach-z,0.,1.));
 base*=1.-clamp(beach-1.-z,0.,1.)/1.8;
 let w=max(abs(n)-.15,vec3f(0.));
 let rockX=textureSample(faces,tiled,(v.world.yz+16384.)/128.,2).rgb;
 let rockY=textureSample(faces,tiled,(v.world.xz+16384.)/128.,2).rgb;
 var surface=(base*w.z+rockX*w.x+rockY*w.y)*settings.y/max(dot(w,vec3f(1.)),.0001);
 // The -Y face is pollution, not water. Sample both terrain scales.
 let polluted=mix(textureSample(faces,tiled,(p+16384.)/30.,4).rgb,
                  textureSample(faces,tiled,(p+16384.)/100.,4).rgb,
                  saturate(1./(v.clip.w*4096.)));
 surface=mix(surface,polluted*settings.y,field.a);
 let forest=field.g*smoothstep(.4,.72,noise(p/23.))*flatness*smoothstep(2.,8.,z);
 let desert=settings.y==1.45;
 surface=mix(surface,select(vec3f(.041,.107,.040),vec3f(.195,.112,.047),desert),forest*select(.6,.16,desert));
 var shade=n*sign(n.z);
 if miniature {
   // Break up the 64 m repeat with a rotated, differently scaled sample.
   let q=mat2x2f(.8,.6,-.6,.8)*p/117.;
   let field_color=mix(textureSample(faces,tiled,q,0).rgb,textureSample(faces,tiled,q,1).rgb,grass);
   let land=flatness*smoothstep(1.,6.,z)*(1.-field.a);
   surface=mix(surface,field_color*settings.y,.32*land);
   let variation=.67*noise(p/52.)+.33*noise(p/12.);
   let green=mix(vec3f(.86,1.01,.91),vec3f(1.35,1.23,.91),variation);
   let soil=mix(vec3f(.86,.91,.95),vec3f(1.16,1.10,1.02),variation);
   let luma=dot(surface,vec3f(.2126,.7152,.0722));
   surface=mix(surface,vec3f(luma),.12*land)*mix(vec3f(1.),mix(soil,green,grass),land);
   surface*=1.-.16*forest;
   let footprint=max(length(dpdx(p)),length(dpdy(p)));
   let close=1.-smoothstep(.14,.58,footprint);
   let middle=1.-smoothstep(.75,3.2,footprint);
   let slope=.145*close*soil_slope(p/.86)+.085*middle*soil_slope(p/5.3);
   shade=normalize(shade-vec3f(slope*land,0.));
 }
 return vec4f(surface*(.95+noise(p/8.)*.1)*light(shade),1.);
}

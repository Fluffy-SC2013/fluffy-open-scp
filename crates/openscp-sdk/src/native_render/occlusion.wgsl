// Contact shading in view-space metres. Artist AO is evaluated separately.
@group(0) @binding(0) var scene:texture_2d<f32>;
@group(0) @binding(1) var depths:texture_depth_2d;
@group(0) @binding(2) var<uniform> projection:vec4f;
@vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
 return vec4f(f32(i&2u)*2.-1.,f32(i&1u)*4.-1.,0.,1.);
}
fn point(at:vec2i,extent:vec2i)->vec3f {
 let pixel=clamp(at,vec2i(0),extent-1);
 let d=textureLoad(depths,pixel,0);
 let z=1./mix(projection.x,projection.y,d);
 let xy=(vec2f(pixel)+.5-vec2f(extent)*.5)*2./(f32(extent.y)*projection.z);
 return vec3f(xy*z,z);
}
fn shorter(a:vec3f,b:vec3f)->vec3f{return select(b,a,dot(a,a)<dot(b,b));}
@fragment fn fs(@builtin(position) pos:vec4f)->@location(0) vec4f{
 let p=vec2i(pos.xy);
 let size=vec2i(textureDimensions(scene));
 let color=textureLoad(scene,p,0);
 let center=point(p,size);
 let radius=projection.w;
 let span=.5*f32(size.y)*projection.z*radius/center.z;
 if span<1. || any(p<vec2i(1)) || any(p>=size-1){return color;}
 // Pick the adjacent depth on the same side of a silhouette.
 let a=shorter(point(p+vec2i(1,0),size)-center,center-point(p-vec2i(1,0),size));
 let b=shorter(point(p+vec2i(0,1),size)-center,center-point(p-vec2i(0,1),size));
 let n=normalize(cross(b,a));
 var obscurance=0.;
 var dir=vec2f(1.,0.);
 for(var i=0;i<32;i++){
   let t=(f32(i)+.5)/32.;
   let offset=vec2i(round(dir*max(1.,t*min(80.,span))));
   let v=point(p+offset,size)-center;
   let dist2=max(dot(v,v),1e-8);
   let cosine=max(0.,(dot(n,v)-.025)*inverseSqrt(dist2)-.08);
   obscurance+=cosine*max(0.,1.-dist2/(radius*radius));
   dir=mat2x2f(-.7373689,.6754903,-.6754903,-.7373689)*dir;
 }
 let ao=1.-min(.52,obscurance*(2.3/32.)*smoothstep(1.,4.,span));
 return vec4f(color.rgb*ao,color.a);
}
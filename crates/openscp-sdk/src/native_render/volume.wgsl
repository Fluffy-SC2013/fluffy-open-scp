// cVolumeDecalManager::DrawVolumeBoxBatchesUVW_Instanced.
struct BoxData {
 model:mat4x4f, origin:vec4f, width:vec4f, tuning:vec4f, tint:vec4f,
}
@group(0) @binding(10) var ao_result:texture_2d<f32>;
@group(0) @binding(11) var<storage,read> boxes:array<BoxData>;
@group(0) @binding(12) var field:texture_3d<f32>;
@group(0) @binding(13) var linear_volume:sampler;
struct Rectangle {
 @builtin(position) clip:vec4f,
 @location(0) @interpolate(flat) id:u32,
}
// One back face per covered pixel, even when the camera is inside.
// Use the same jittered ray basis as surface_point. Depth here is only
// for clipping, actual membership still uses the sampled scene depth.
@vertex fn volume_vs(@builtin(vertex_index) i:u32,@builtin(instance_index) id:u32)->Rectangle{
 let box=boxes[id];
 let index=array<u32,36>(
  1,3,7,1,7,5, 0,4,6,0,6,2, 2,6,7,2,7,3,
  0,1,5,0,5,4, 4,5,7,4,7,6, 0,2,3,0,3,1);
 let m=box.model;
 let mirrored=dot(cross(m[0].xyz,m[1].xyz),m[2].xyz)<0.;
 let j=index[select(i,i/3u*3u+2u-i%3u,mirrored)];
 let corner=vec3f(f32(j&1u),f32((j>>1u)&1u),f32(j>>2u));
 let v=(box.model*vec4f(box.origin.xyz+corner*box.width.xyz,1.)).xyz-frame.eye.xyz;
 let d=dot(v,frame.forward.xyz);
 let xy=vec2f(dot(v,frame.right.xyz)/dot(frame.right.xyz,frame.right.xyz),
              dot(v,frame.up.xyz)/dot(frame.up.xyz,frame.up.xyz));
 let jitter=vec2f(2.,-2.)*vec2f(frame.up.w,frame.forward.w);
 return Rectangle(vec4f(xy+jitter*d,.5*d,d),id);
}
fn volume_weight(input:Rectangle)->f32{
 let p=vec2i(input.clip.xy);
 let size=vec2i(textureDimensions(depth));
 let center=surface_point(p,size);
 let box=boxes[input.id];
 let m=box.model;
 let inv=transpose(mat3x3f(m[0].xyz,m[1].xyz,m[2].xyz))*(1./dot(m[0].xyz,m[0].xyz));
 let local=inv*(center+frame.eye.xyz-m[3].xyz);
 let uvw=(local-box.origin.xyz)/box.width.xyz;
 if any(uvw<vec3f(0.)) || any(uvw>vec3f(1.)){discard;}
 let attr=textureLoad(scene,p,0);
 var world_normal=attr.rgb*2.-1.;
 if attr.a>=.5 {world_normal=surface_normal(p,size,center);}
 let n=inv*world_normal;
 let normal=n*inverseSqrt(max(1e-15,dot(n,n)));
 let dir_w=textureSampleLevel(field,linear_volume,uvw+normal*box.tuning.z/box.width.xyz,0.);
 let dir=dir_w.xyz*2.-1.;
 let c=dot(-dir,normal)*inverseSqrt(max(1e-15,dot(dir,dir)));
 let projected_w=projected(c,dir_w.w);
 let pw=1.-pow(saturate(1.-projected_w*box.tuning.x),box.tuning.y);
 return pw;
}
// writeDirAO / writeDirAOInstanced. Alpha drives the blend even though
// the write mask keeps only G. The output RGB must be zero.
@fragment fn volume_fs(input:Rectangle)->@location(0) vec4f{
 return vec4f(0.,0.,0.,volume_weight(input));
}
@fragment fn volume_bounce_fs(input:Rectangle)->@location(0) vec4f{
 let pw=volume_weight(input);
 return vec4f(.7*pw*boxes[input.id].tint.rgb,pw);
}

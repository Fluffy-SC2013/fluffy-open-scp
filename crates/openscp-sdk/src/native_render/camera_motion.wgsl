struct Reprojection {
 right:vec4f, up:vec4f, forward:vec4f, clip:vec4f, previous:mat4x4f,
}
@group(0) @binding(0) var depth:texture_depth_2d;
@group(0) @binding(1) var<uniform> camera:Reprojection;
@vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
 return vec4f(f32(i&2u)*2.-1.,f32(i&1u)*4.-1.,0.,1.);
}
@fragment fn fs(@builtin(position) pos:vec4f)->@location(0) vec2f {
 if camera.clip.w==0. {return vec2f(0.);}
 let size=vec2f(textureDimensions(depth));
 let ndc=(pos.xy/size-.5-vec2f(camera.right.w,camera.up.w))*vec2f(2.,-2.);
 let ray=camera.forward.xyz+ndc.x*camera.right.xyz+ndc.y*camera.up.xyz;
 let z=textureLoad(depth,vec2i(pos.xy),0);
 // Clear depth is sky at infinity. Only camera rotation and zoom affect it.
 let inv=select(mix(camera.clip.x,camera.clip.y,z),0.,z==camera.clip.z);
 let prev=camera.previous*vec4f(ray,inv);
 if prev.w<=1e-6 {return vec2f(0.);}
 let pixels=(prev.xy/prev.w-ndc)*vec2f(.5,-.5)*size;
 return clamp(pixels,vec2f(-65504.),vec2f(65504.));
}

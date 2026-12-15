@group(0) @binding(0) var<uniform> camera: mat4x4<f32>;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var filtering: sampler;
struct Vertex {
 @builtin(position) clip: vec4f,
 @location(0) uv: vec2f,
 @location(1) world: vec3f,
}
@vertex fn vs(@location(0) p: vec3f, @location(1) uv: vec2f)->Vertex {
 return Vertex(camera * vec4f(p,1.),uv,p);
}
@fragment fn fs(v: Vertex)->@location(0) vec4f {
 let texel=textureSample(atlas,filtering,v.uv);
 let n=normalize(cross(dpdy(v.world),dpdx(v.world)));
 if(texel.a < 0.75){discard;}
 return vec4f(texel.rgb*(0.28+0.72*max(0.,dot(n,normalize(vec3f(-.5,.4,.7))))),1.);
}

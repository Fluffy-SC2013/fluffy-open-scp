// Orthographic Z-up geometry pass. Instance 0 is the height field.
@group(0) @binding(0) var<uniform> camera: mat4x4<f32>;
@group(0) @binding(1) var color_map:texture_2d<f32>;
@group(0) @binding(2) var filtering:sampler;
@group(0) @binding(3) var<storage,read> coords:array<vec2f>;
struct Vertex {
 @builtin(position) clip: vec4f,
 @location(0) world: vec3f,
 @location(1) @interpolate(flat) instance: u32,
 @location(2) uv:vec2f,
}
@vertex fn vs(@location(0) p:vec3f,@location(1) x:vec4f,@location(2) y:vec4f,
 @location(3) z:vec4f,@location(4) t:vec4f,@builtin(instance_index) id:u32)->Vertex{
 let world=mat4x4<f32>(x,y,z,t)*vec4f(p,1.);
 return Vertex(camera*world,world.xyz,id,vec2f(0.));
}
@vertex fn vs_uv(@location(0) p:vec3f,@location(1) x:vec4f,@location(2) y:vec4f,
 @location(3) z:vec4f,@location(4) t:vec4f,@builtin(instance_index) id:u32,@builtin(vertex_index) i:u32)->Vertex{
 let world=mat4x4<f32>(x,y,z,t)*vec4f(p,1.);
 return Vertex(camera*world,world.xyz,id,coords[i]);
}
fn shade(v:Vertex,base:vec3f)->vec4f{
 let n=normalize(cross(dpdy(v.world),dpdx(v.world)));
 let sun=max(0.,dot(n,normalize(vec3f(-.5,.4,.7))));
 return vec4f(base*(.28+.72*sun),1.);
}
@fragment fn diffuse(v:Vertex)->@location(0) vec4f{
 return shade(v,textureSample(color_map,filtering,v.uv).rgb);
}
@fragment fn fs(v:Vertex)->@location(0) vec4f{
 let base=select(vec3f(.62,.73,.83),vec3f(.046,.125,.16),v.instance==0u);
 return shade(v,base);
}

// Same transformed vertices and depth test as the color pass. Zero denotes
// terrain or background. The host maps nonzero indices to resident keys.
@fragment fn pick(v:Vertex)->@location(0) u32 {
    return v.instance;
}

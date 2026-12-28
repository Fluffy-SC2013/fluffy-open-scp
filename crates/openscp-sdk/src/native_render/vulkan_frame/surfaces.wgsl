// Lots, roads and foliage all write alpha one and use reversed GreaterEqual
// with a raster depth bias. Replay the stored (already biased) D32 value.
@group(0) @binding(0) var layer:texture_2d<f32>;
@group(0) @binding(1) var z:texture_depth_2d;
@vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
 return vec4f(f32((i<<1u)&2u)*2.-1.,f32(i&2u)*2.-1.,0.,1.);
}
struct Sample {
 @location(0) color:vec4f,
 @builtin(frag_depth) depth:f32,
}
@fragment fn fs(@builtin(position) pos:vec4f)->Sample {
 let p=vec2i(pos.xy);
 let color=textureLoad(layer,p,0);
 if color.a==0. {discard;}
 return Sample(color,textureLoad(z,p,0));
}

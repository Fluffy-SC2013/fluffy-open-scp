struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
};
@group(0) @binding(0) var previous: texture_2d<f32>;
@group(0) @binding(1) var bilinear: sampler;

@vertex fn full_screen(@builtin(vertex_index) i:u32)->Vertex {
    let uv=vec2f(f32((i<<1u)&2u),f32(i&2u));
    return Vertex(vec4f(uv*vec2f(2.,-2.)+vec2f(-1.,1.),0.,1.),uv);
}
@fragment fn downsample(v:Vertex)->@location(0) vec4f {
    // Source and destination are single-level views. On an sRGB attachment
    // the GPU decodes each tap before filtering and re-encodes on store.
    return textureSampleLevel(previous,bilinear,v.uv,0.);
}

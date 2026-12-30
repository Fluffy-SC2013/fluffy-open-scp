// Screen-facing, depth-independent labels on the same surface as the map.
@group(0) @binding(0) var glyphs: texture_2d<f32>;
@group(0) @binding(1) var filtering: sampler;
struct Label {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}
@vertex fn sprite(@builtin(vertex_index) id: u32, @location(0) rect: vec4f) -> Label {
    let uv = vec2f(f32(id & 1u), f32(id >> 1u));
    let corner = vec2f(2., -2.) * (uv - 0.5);
    return Label(vec4f(rect.xy + rect.zw * corner, 0., 1.), uv);
}
@fragment fn paint(input: Label) -> @location(0) vec4f {
    return textureSample(glyphs, filtering, input.uv);
}

struct Params {
    reprojection: mat4x4f,
    focus: vec4f,
    clip: vec4f,
}
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var depth: texture_depth_multisampled_2d;
@group(0) @binding(2) var linearSampler: sampler;
@group(0) @binding(3) var<uniform> params: Params;

@vertex fn screen(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2. - 1., 0., 1.);
}
fn colorAt(uv: vec2f) -> vec4f {
    return textureSampleLevel(image, linearSampler, uv, 0.);
}
fn depthAt(uv: vec2f) -> f32 {
    let size = vec2f(textureDimensions(image));
    return textureLoad(depth, vec2i(clamp(uv * size, vec2f(0.), size - 1.)), 0);
}
fn circle(uv: vec2f) -> f32 {
    let z = params.clip.xy;
    let focus = params.focus;
    let linearDepth = z.x * z.y / mix(z.y, z.x, depthAt(uv));
    let offset = linearDepth - focus.x;
    return clamp(max((-offset - focus.y) / focus.z, (offset - focus.y) / focus.w), 0., 1.);
}
@fragment fn effect(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(image));
    let uv = p.xy / size;
    if params.clip.w == 0. {
        var color = colorAt(uv);
        let radius = circle(uv) * min(size.x, size.y) * 0.0025 / size;
        var total = 1.;
        for (var i = 0; i < 16; i++) {
            let angle = f32(i) * 2.39996323;
            let tap = uv + vec2f(cos(angle), sin(angle)) * sqrt((f32(i) + 0.5) / 16.) * radius;
            let weight = smoothstep(0., 0.2, circle(tap));
            color += colorAt(tap) * weight;
            total += weight;
        }
        return color / total;
    }
    if params.clip.z <= 0. { return colorAt(uv); }
    let previous = params.reprojection * vec4f(uv * vec2f(2., -2.) + vec2f(-1., 1.), depthAt(uv), 1.);
    if previous.w <= 0. { return colorAt(uv); }
    let prior = clamp(previous.xy / previous.w * vec2f(0.5, -0.5) + 0.5, vec2f(0.), vec2f(1.));
    let shift = 0.04 * params.clip.z * (prior - uv);
    var color = vec4f(0.);
    for (var i = -3; i <= 3; i++) {
        color += colorAt(uv + f32(i) * shift);
    }
    return color / 7.;
}

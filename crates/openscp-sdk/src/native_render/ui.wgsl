// Standalone HUD plane. The scene can be lower resolution, but each
// straight-alpha sRGB interface texel maps to exactly one output pixel.
@group(0) @binding(2) var hud:texture_2d<f32>;
@fragment fn composite(p:Screen) -> @location(0) vec4f {
    let ui=textureLoad(hud,vec2i(p.pos.xy),0);
    let background=filtered(p);
    return vec4f(mix(background.rgb,ui.rgb,ui.a),1.);
}

// Edge-directed FXAA. Clamp at the viewport, sample explicitly at mip zero.
@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var linearClamp: sampler;

struct Screen { @builtin(position) pos:vec4f, @location(0) uv:vec2f }
@vertex fn vs(@builtin(vertex_index) i:u32) -> Screen {
    let xy=vec2f(f32(i & 2u)*2.-1., f32(i & 1u)*4.-1.);
    return Screen(vec4f(xy,0.,1.),xy*vec2f(.5,-.5)+.5);
}
fn rgb(uv:vec2f) -> vec3f {
    return textureSampleLevel(scene, linearClamp, uv, 0.).rgb;
}
fn luma(c:vec3f) -> f32 {
    return sqrt(max(dot(c,vec3f(.2126,.7152,.0722)),0.));
}
@fragment fn fs(p:Screen) -> @location(0) vec4f {
    return filtered(p);
}
fn filtered(p:Screen) -> vec4f {
    let px=1./vec2f(textureDimensions(scene));
    let uv=p.uv;
    let center=textureSampleLevel(scene,linearClamp,uv,0.);
    let mid=luma(center.rgb);
    let nw=luma(rgb(uv-px));
    let ne=luma(rgb(uv+px*vec2f(1.,-1.)));
    let sw=luma(rgb(uv+px*vec2f(-1.,1.)));
    let se=luma(rgb(uv+px));
    let lo=min(mid,min(min(nw,ne),min(sw,se)));
    let hi=max(mid,max(max(nw,ne),max(sw,se)));
    if hi-lo < max(.03125,hi*.125) { return center; }
    let dir=vec2f(sw+se-nw-ne,nw+sw-ne-se);
    let bias=max((nw+ne+sw+se)/32.,1./128.);
    let stepUV=clamp(dir/(min(abs(dir.x),abs(dir.y))+bias),vec2f(-8.),vec2f(8.))*px;
    let inner=.5*(rgb(uv-stepUV/6.)+rgb(uv+stepUV/6.));
    let outer=.5*inner+.25*(rgb(uv-stepUV*.5)+rgb(uv+stepUV*.5));
    let y=luma(outer);
    return vec4f(select(outer,inner,y<lo || y>hi),center.a);
}

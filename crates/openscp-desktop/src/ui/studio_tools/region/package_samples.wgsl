// Read the packed high/low bytes of the region height and the resource array.
@group(0) @binding(3) var elevation: texture_2d<f32>;
@group(0) @binding(4) var ground: texture_2d<f32>;
fn height(uv:vec2f)->f32{
    let rg=textureSampleLevel(elevation,sampleClamp,sample_uv(uv),0.).rg;
    return dot(rg,vec2f(65280.,255.))/u.water.w+u.eye.w;
}
fn ecology(uv:vec2f)->vec3f{
    return textureSampleLevel(ground,sampleClamp,sample_uv(uv),0.).rgb;
}
fn resource_amount(uv:vec2f,eco:vec3f)->f32{
    let layer=i32(u.flags.x);
    let size=vec2i(textureDimensions(state));
    let cell=clamp(vec2i(sample_uv(uv)*vec2f(size)),vec2i(0),size-vec2i(1));
    let city=textureLoad(state,cell,layer,0).rg;
    var amount=0.;
    if layer==1 {amount=eco.b;}
    if layer==0 {amount=eco.r;}
    if layer==3 {amount=eco.g;}
    amount=mix(amount,city.x,city.y);
    return amount;
}

// The editor owns R16Uint heights and an RGBA8Uint ecology texture. Keep
// both bound directly, including in the road/marker pass and on brush edits.
@group(0) @binding(3) var elevation: texture_2d<u32>;
@group(0) @binding(4) var ground: texture_2d<u32>;
fn raw_at(p:vec2i)->f32{
    let last=vec2i(textureDimensions(elevation))-1;
    return f32(textureLoad(elevation,clamp(p,vec2i(0),last),0).r);
}
fn height(uv:vec2f)->f32{
    let p=uv*vec2f(textureDimensions(elevation));
    let i=vec2i(floor(p));
    let f=fract(p);
    let a=mix(raw_at(i),raw_at(i+vec2i(1,0)),f.x);
    let b=mix(raw_at(i+vec2i(0,1)),raw_at(i+vec2i(1,1)),f.x);
    return mix(a,b,f.y)/u.water.w+u.eye.w;
}
fn field_at(p:vec2i)->vec4f{
    let last=vec2i(textureDimensions(ground))-1;
    return vec4f(textureLoad(ground,clamp(p,vec2i(0),last),0))/255.;
}
fn ecology(uv:vec2f)->vec3f{
    let p=uv*vec2f(textureDimensions(ground));
    let i=vec2i(floor(p));
    let f=fract(p);
    let a=mix(field_at(i),field_at(i+vec2i(1,0)),f.x);
    let b=mix(field_at(i+vec2i(0,1)),field_at(i+vec2i(1,1)),f.x);
    return mix(a,b,f.y).rgb;
}
fn resource_amount(uv:vec2f,eco:vec3f)->f32{
    return field_at(vec2i(uv*vec2f(textureDimensions(ground))))[u32(u.flags.x)];
}

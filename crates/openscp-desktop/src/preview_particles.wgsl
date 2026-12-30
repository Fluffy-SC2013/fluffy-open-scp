// property-editor-next/effects/renderer.ts. Each instance carries the
// transformed half-axes, so billboards and emitter-plane particles can batch.
struct Camera { vp: mat4x4f }
@group(0) @binding(0) var<uniform> camera:Camera;
@group(1) @binding(0) var atlas:texture_2d<f32>;
@group(1) @binding(1) var filtering:sampler;

struct Pixel {
    @builtin(position) pos:vec4f,
    @location(0) uv:vec2f,
    @location(1) @interpolate(flat) color:vec4f,
    @location(2) @interpolate(flat) frames:vec4f,
    @location(3) @interpolate(flat) sheet:vec3f,
}
@vertex fn vertex(
    @builtin(vertex_index) i:u32,
    @location(0) center:vec4f,
    @location(1) right:vec4f,
    @location(2) up:vec4f,
    @location(3) color:vec4f,
    @location(4) frames:vec4f,
)->Pixel{
    let uv=vec2f(select(0.,1.,i==1u || i>=4u),select(0.,1.,i==2u || i==3u || i==5u));
    let corner=uv*2.-1.;
    let pos=center.xyz+right.xyz*corner.x+up.xyz*corner.y;
    return Pixel(camera.vp*vec4f(pos,1.),uv,color,frames,vec3f(right.w,up.w,center.w));
}
fn coords(frame:f32,tiles:vec2f,uv:vec2f)->vec2f{
    let row=floor(frame/tiles.x);
    let value=(vec2f(frame-row*tiles.x,row)+uv)/tiles;
    return vec2f(value.x,1.-value.y);
}
@fragment fn fragment(v:Pixel)->@location(0) vec4f{
    let edge=1.-smoothstep(0.42,0.5,length(v.uv-0.5));
    let a=textureSample(atlas,filtering,coords(v.frames.x,v.sheet.xy,v.uv));
    let b=textureSample(atlas,filtering,coords(v.frames.y,v.sheet.xy,v.uv));
    let texel=select(vec4f(1.,1.,1.,edge),mix(a,b,v.frames.z),v.sheet.z>0.);
    let c=v.color*texel;
    // Modes 4, 5 and 6 add src.rgb*src.a without attenuating destination.
    return vec4f(c.rgb*c.a,select(c.a,0.,v.frames.w>0.));
}

// Same clip position and depth as the geometry pass. Interpolate previous
// homogeneous coordinates before division to retain perspective under rotation.
struct Matrices {
    current:mat4x4f,
    previous:mat4x4f,
    extent:vec4f,
}
@group(0) @binding(0) var<uniform> frame:Matrices;
struct Vertex {
    @builtin(position) clip:vec4f,
    @location(0) previous:vec4f,
}
@vertex fn vs(@location(0) p:vec3f,
              @location(1) x:vec4f,@location(2) y:vec4f,
              @location(3) z:vec4f,@location(4) t:vec4f,
              @location(5) px:vec4f,@location(6) py:vec4f,
              @location(7) pz:vec4f,@location(8) pt:vec4f)->Vertex {
    let world=mat4x4f(x,y,z,t)*vec4f(p,1.);
    let old=mat4x4f(px,py,pz,pt)*vec4f(p,1.);
    return Vertex(frame.current*world,frame.previous*old);
}
@fragment fn fs(v:Vertex)->@location(0) vec2f {
    // Zero previous matrix denotes a birth or mesh replacement.
    if v.previous.w<=1e-6 {return vec2f(0.);}
    let old=(v.previous.xy/v.previous.w*vec2f(.5,-.5)+.5)*frame.extent.xy;
    return clamp(old-v.clip.xy+frame.extent.zw,vec2f(-65504.),vec2f(65504.));
}

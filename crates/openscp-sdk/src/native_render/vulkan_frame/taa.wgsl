// Exposure-adjusted linear HDR before the tilt-shift lens. The history
// alpha stores log2(view metres), also used by the lens for focus.
struct Params {
    // Previous eye-space depth as a function of current ray and distance.
    plane:vec4f,
    // Current raster shift (UV), history weight, unused.
    control:vec4f,
}
@group(0) @binding(0) var color:texture_2d<f32>;
@group(0) @binding(1) var history:texture_2d<f32>;
@group(0) @binding(2) var velocity:texture_2d<f32>;
@group(0) @binding(3) var depth:texture_depth_2d;
@group(0) @binding(4) var<uniform> params:Params;
@vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f {
    return vec4f(f32(i&2u)*2.-1.,f32(i&1u)*4.-1.,0.,1.);
}
fn decorrelate(c:vec3f)->vec3f {
    return vec3f(dot(c,vec3f(.25,.5,.25)),.5*(c.r-c.b),.25*(2.*c.g-c.r-c.b));
}
fn restore(v:vec3f)->vec3f {
    return vec3f(v.x+v.y-v.z,v.x+v.z,v.x-v.y-v.z);
}
@fragment fn fs(@builtin(position) pos:vec4f)->@location(0) vec4f {
    let p=vec2i(pos.xy);
    let dims=vec2i(textureDimensions(color));
    let current=textureLoad(color,p,0).rgb;
    let z=textureLoad(depth,p,0);
    let distance=1./mix(1./50000.,1.,z);
    let raw=vec4f(current,log2(distance));
    if params.control.z<=0. {return raw;}
    // Motion excludes the sample pattern. History already estimates the
    // unjittered pixel, so no previous raster shift is added to this lookup.
    let motion=textureLoad(velocity,p,0).xy;
    let lookup=vec2f(p)+motion;
    if any(lookup<vec2f(0.)) || any(lookup>vec2f(dims-1)) {return raw;}
    let uv=pos.xy/vec2f(dims)-params.control.xy;
    let ndc=(uv-.5)*vec2f(2.,-2.);
    let expected=select(dot(params.plane,vec4f(vec3f(ndc,1.)*distance,1.)),50000.,z==0.);
    if expected<=0. {return raw;}
    let oldZ=log2(expected);
    // Reject depth discontinuities per tap before interpolation to avoid
    // carrying a foreground window into newly visible background pixels.
    let start=vec2i(floor(lookup));
    let t=fract(lookup);
    var sum=vec3f(0.);
    var valid=0.;
    for(var i=0;i<4;i++){
        let offset=vec2i(i&1,i>>1);
        let w=select(1.-t,t,offset==vec2i(1));
        let old=textureLoad(history,min(start+offset,dims-1),0);
        let weight=w.x*w.y*(1.-smoothstep(.018,.06,abs(old.a-oldZ)));
        sum+=weight*old.rgb;
        valid+=weight;
    }
    if valid<.01 {return raw;}
    var lo=decorrelate(current);
    var hi=lo;
    for(var j=-1;j<=1;j++){
        for(var i=-1;i<=1;i++){
            let tap=clamp(p+vec2i(i,j),vec2i(0),dims-1);
            let sample=decorrelate(textureLoad(color,tap,0).rgb);
            lo=min(lo,sample);
            hi=max(hi,sample);
        }
    }
    let old=decorrelate(sum/valid);
    let clipped=max(vec3f(0.),restore(clamp(old,lo,hi)));
    let confidence=1.-smoothstep(.1,.6,abs(old.x-clamp(old.x,lo.x,hi.x))/max(.05,hi.x));
    let weight=params.control.z*valid*confidence*(1.-.6*smoothstep(1.,24.,length(motion)));
    return vec4f(mix(current,clipped,weight),raw.a);
}

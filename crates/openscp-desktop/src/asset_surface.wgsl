// Same prefix as view.wgsl. Geometry arrives in lot-space metres.
struct Camera {
    vp:mat4x4f, dims:vec4f, settings:vec4f, brush:vec4f, lot:array<vec4f,4>,
    period:vec4f,borders:array<vec4f,4>,style:array<vec4f,4>,
    sun:vec4f,sunlight:vec4f,zenith:vec4f,horizon:vec4f,ground:vec4f,
    lot_frame:array<vec4f,3>,visibility:vec4f,eye:vec4f,
}
struct Material {
    colors:array<vec4f,4>,info:vec4f,x:vec4f,y:vec4f,z:vec4f
}
@group(0) @binding(0) var<uniform> camera:Camera;
@group(1) @binding(0) var raster:texture_2d<f32>;
@group(1) @binding(1) var filtering:sampler;
@group(1) @binding(2) var<uniform> m:Material;
@group(1) @binding(3) var<uniform> clock:vec4f;
struct Vary{
    @builtin(position) position:vec4f,
    @location(0) uv:vec2f,
    @location(1) depth:f32,
    @location(2) world:vec3f,
}
@vertex fn vertex(@location(0) pos:vec3f,@location(1) uv:vec2f,@location(2) depth:f32)->Vary{
    let world=pos/camera.dims.w;
    return Vary(camera.vp*vec4f(world,1.),uv,depth,world);
}
fn layers(w:vec4f)->vec3f{
    return m.colors[0].rgb*w.x + m.colors[1].rgb*w.y + m.colors[2].rgb*w.z + m.colors[3].rgb*w.w;
}
// decalEngineMaterials.ts transposes the four routes. Only the fourth
// (animation) column is divided by two. It stores axis, chunk count and phase.
fn sweep(uv:vec2f,phase:vec4f)->vec4f{
    let a=abs(phase)+0.0001;
    let chunks=max(vec4f(1.),floor(a));
    let time=fract(clock.x*m.info.y+0.9999);
    let edge=floor((time*3.-fract(a))*chunks)/chunks;
    return select(vec4f(1.-uv.y),vec4f(uv.x),phase>vec4f(0.))-edge;
}
// render/exec/three/holeDecal.ts. The receiver and the exit position
// on the far side of the volume are independent in a perspective view.
fn interior(v:Vary,base:vec4f,night:f32)->vec4f{
    let cube=vec3f(1.-v.uv.x*2.,v.uv.y*2.-1.,v.depth);
    let view=select(-camera.eye.xyz,v.world-camera.eye.xyz,camera.eye.w>0.);
    let ray=vec3f(dot(m.x.xyz,view),dot(m.y.xyz,view),dot(m.z.xyz,view))/vec3f(m.x.w,m.y.w,m.z.w);
    let exits=select(vec3f(1e20),(sign(ray)-cube)/ray,abs(ray)>vec3f(1e-7));
    let far=clamp(cube+ray*max(0.,min(min(exits.x,exits.y),exits.z)),vec3f(-1.),vec3f(1.));
    let coord=mix(far.xy,far.xy*0.5,0.5+0.5*far.z)*vec2f(-0.5,0.5)+0.5;
    let detail=textureSample(raster,filtering,coord);
    let sun=camera.sunlight.rgb;
    let amount=clamp(dot(vec3f(camera.sun.x,-camera.sun.z,camera.sun.y),m.z.xyz),0.,1.);
    let diffuse=mix(vec3f(0.1,0.11,0.15),sun,amount*camera.sun.w);
    let specular=sun*0.6;
    let lit=(diffuse-amount*sun+specular)*m.colors[0].y+amount*sun*m.colors[0].x;
    let surface=mix(base.rgb*(diffuse+specular),detail.rgb*(lit+detail.a*2.5*night),clamp(base.a*2.-1.,0.,1.));
    let shoulder=select(surface,2.-1./max(surface,vec3f(1.)),surface>=vec3f(1.));
    return vec4f(max(shoulder,vec3f(0.)),clamp(base.a*2.,0.,1.));
}
@fragment fn fragment(v:Vary)->@location(0) vec4f{
    let tex=textureSample(raster,filtering,v.uv);
    let night=0.15+0.85*camera.sun.w;
    let family=i32(m.info.w);
    if family==3{return interior(v,tex,night);}
    if family==5{return vec4f(tex.rgb*night,tex.a);}
    let phase=vec4f(m.colors[0].w,m.colors[1].w,m.colors[2].w,m.colors[3].w)*0.5;
    let delta=sweep(v.uv,phase);
    if family==4{
        // Projected neon-light pass, additive, no alpha or depth write.
        let nus=2./vec3f(m.x.w,m.y.w,m.z.w);
        let ratio=max(1.,nus.z*0.5/max(nus.x,nus.y));
        let distance=clamp(1.-tex*2.,vec4f(0.),vec4f(1.))*ratio;
        let edge=max(delta,vec4f(0.))*clock.y;
        let anim_ratio=vec4f(nus.z*0.5)/select(vec4f(nus.y),vec4f(nus.x),phase>vec4f(0.));
        let d2=distance*distance+v.depth*v.depth+edge*edge*anim_ratio*32.;
        let levels=clamp(1.-sqrt(d2),vec4f(0.),vec4f(1.));
        return vec4f((m.info.x*16.+0.25)*0.5*camera.sunlight.w*layers(levels*levels),0.);
    }
    // SDF and spray masks select the last visible channel (A > B > G > R).
    var slot=0;
    for(var k=1;k<4;k+=1){ if tex[k]>0.5 || (family==2 && tex[k]==0.5){slot=k;} }
    if tex[slot]<0.5{discard;}
    if family==2 {return vec4f(m.colors[slot].rgb*night,tex[slot]);}
    if tex[slot]<=0.5{discard;}
    let tube=mix(1.+m.info.z*8.,0.35,smoothstep(-0.02,0.15,delta[slot]));
    let strength=mix(1.,mix(0.5,tube,camera.sunlight.w),clock.y);
    let color=m.colors[slot].rgb*strength+camera.sunlight.rgb*0.6;
    return vec4f(color/max(1.,max(max(color.r,color.g),color.b)),1.);
}

struct Camera {
    vp: mat4x4<f32>,
    // Width, height, height samples per metre, world extent
    dims: vec4<f32>,
    // Mode, grid resolution, water, channel
    settings: vec4<f32>,
    brush: vec4<f32>,
    lot: array<vec4<f32>, 4>,
};
@group(0) @binding(0) var<uniform> c: Camera;
@group(0) @binding(1) var data: texture_2d<u32>;
@group(0) @binding(2) var ecology: texture_2d<u32>;
struct Vary {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
};
fn sample_raw(p:vec2<i32>)->vec4<u32>{
    return textureLoad(data,clamp(p,vec2<i32>(0),vec2<i32>(c.dims.xy)-1),0);
}
fn altitude(p:vec2<i32>)->f32{
    return f32(sample_raw(p).r)/c.dims.z-1024.;
}
// One strip per row. Upper then lower preserves the original (0,0) to
// (1,1) diagonal and winding, reusing vertices at every interior edge.
@vertex fn grid(@builtin(vertex_index) idx:u32,@builtin(instance_index) row:u32)->Vary{
    let n=u32(c.settings.y);
    let cell=vec2u(idx/2u,row+1u-(idx%2u));
    let uv=vec2f(cell)/f32(n);
    let p=(uv-0.5)*c.dims.xy/max(c.dims.x,c.dims.y);
    var z=0.;
    if c.settings.x==0. && n>1 {
        z=(altitude(vec2i(uv*c.dims.xy))-c.settings.z)/c.dims.w;
    }
    return Vary(c.vp*vec4f(p,z,1.),vec2f(uv.x,select(uv.y,1.-uv.y,c.settings.x==1.)),vec3f(0.));
}
@vertex fn mesh(@location(0) pos:vec3f,@location(1) normal:vec3f,@location(2) color:vec3f)->Vary{
    let light=0.36+0.64*max(0.,dot(normalize(normal),normalize(vec3f(-0.48,0.32,0.82))));
    let albedo=select(color, vec3f(0.76,0.78,0.8), c.settings.x==4.);
    return Vary(c.vp*vec4f(pos,1.),vec2f(-1.),albedo*light);
}
@fragment fn shade(v:Vary)->@location(0) vec4f{
    if v.uv.x<0. {return vec4f(v.color,1.);}
    let pt=v.uv*c.dims.xy;
    let i=vec2i(pt);
    var color=vec3f(0.);
    if c.settings.x==0. {
        let h=altitude(i)-c.settings.z;
        let dx=altitude(i+vec2i(1,0))-altitude(i-vec2i(1,0));
        let dy=altitude(i+vec2i(0,1))-altitude(i-vec2i(0,1));
        let normal=normalize(vec3f(-dx,-dy,2.*c.dims.w/c.dims.x));
        let light=0.34+0.84*max(0.,dot(normal,normalize(vec3f(-0.6,0.61,0.54))));
        let low=mix(vec3f(0.67,0.55,0.31),vec3f(0.16,0.35,0.19),smoothstep(0.,8.,h));
        var land=mix(low,vec3f(0.75,0.72,0.64),smoothstep(35.,360.,h));
        let ed=textureDimensions(ecology);
        if ed.x>1u {
            let uv=clamp(vec2i(v.uv*vec2f(ed)),vec2i(0),vec2i(ed)-1);
            let fields=vec3f(textureLoad(ecology,uv,0).rgb)/255.;
            // Grass amount follows the terrain sampler, not the forest channel.
            let grass=sqrt(fields.r*fields.b);
            let base=mix(vec3f(0.67,0.55,0.31),vec3f(0.16,0.35,0.19),grass);
            land=mix(land,mix(base,vec3f(0.04,0.18,0.08),fields.g),smoothstep(0.,8.,h));
            if c.settings.w>0. {
                let strength=fields[u32(c.settings.w)-1u];
                return vec4f(mix(vec3f(0.018,0.033,0.075),vec3f(0.2,0.72,0.88),strength)*light,1.);
            }
        }
        let water=mix(vec3f(0.011,0.055,0.12),vec3f(0.055,0.42,0.49),smoothstep(-75.,1.,h));
        color=select(water*(0.66+light*0.4),land*light,h>=0.);
    }else if c.settings.x==3.{
        // Lot masks are authored bottom-up. Use the last enabled mask at 128 or higher
        // before converting the result once for the sRGB render target.
        let weights=sample_raw(i);
        var albedo=vec3f(91.,125.,66.)/255.;
        for(var slot=0u;slot<4u;slot+=1u){
            let layer=c.lot[slot];
            if layer.a>0. && weights[slot]>=128u {albedo=layer.rgb;}
        }
        color=select(pow((albedo+0.055)/1.055,vec3f(2.4)),albedo/12.92,albedo<=vec3f(0.04045));
    }else if c.settings.x==1.{
        let rgba=vec4f(sample_raw(i))/255.;
        let checker=select(0.16,0.26,((u32(v.pos.x/12.)+u32(v.pos.y/12.))&1u)!=0u);
        color=mix(vec3f(checker),pow(rgba.rgb,vec3f(2.2)),rgba.a);
        if c.settings.w>0. {color=vec3f(rgba[u32(c.settings.w)-1u]);}
    }else{
        let lines=abs(fract(v.uv*32.-0.5)-0.5);
        color=mix(vec3f(0.035,0.052,0.068),vec3f(0.11,0.15,0.17),1.-smoothstep(0.,0.05,min(lines.x,lines.y)));
    }
    if c.brush.z>0. && abs(distance(pt,c.brush.xy)-c.brush.z)<c.brush.w {
        color=vec3f(1.,0.85,0.4);
    }
    return vec4f(color,1.);
}

@group(1) @binding(0) var diffuse_map: texture_2d<f32>;
@group(1) @binding(1) var diffuse_sampler: sampler;
@vertex fn diffuse_vertex(@location(0) pos:vec3f, @location(1) normal:vec3f, @location(2) uv:vec2f)->Vary {
    let light=0.36+0.64*max(0.,dot(normalize(normal),normalize(vec3f(-0.48,0.32,0.82))));
    return Vary(c.vp*vec4f(pos,1.),uv,vec3f(light));
}
@fragment fn diffuse_pixel(v:Vary)->@location(0) vec4f {
    let albedo=textureSample(diffuse_map,diffuse_sampler,v.uv);
    return vec4f(albedo.rgb*v.color,1.);
}

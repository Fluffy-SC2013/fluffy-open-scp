struct Camera {
    vp: mat4x4<f32>,
    // Width, height, height samples per metre, world extent
    dims: vec4<f32>,
    // Mode, grid resolution, water, channel
    settings: vec4<f32>,
    brush: vec4<f32>,
    lot: array<vec4<f32>, 4>,
    period: vec4f,
    borders: array<vec4f, 4>,
    style: array<vec4f, 4>,
    sun: vec4f,
    sunlight: vec4f,
    zenith: vec4f,
    horizon: vec4f,
    ground: vec4f,
    lot_frame: array<vec4f,3>,
    visibility:vec4f,
};
@group(0) @binding(0) var<uniform> c: Camera;
@group(0) @binding(1) var data: texture_2d<u32>;
@group(0) @binding(2) var ecology: texture_2d<u32>;
struct Vary {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) @interpolate(flat) prop: i32,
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
    if c.settings.x==5. {
        let world=c.lot_frame[2].xyz+c.lot_frame[0].xyz*(uv.x-0.5)+c.lot_frame[1].xyz*(uv.y-0.5);
        return Vary(c.vp*vec4f(world/c.dims.w,1.),uv,vec3f(0.),0);
    }
    let p=(uv-0.5)*c.dims.xy/max(c.dims.x,c.dims.y);
    var z=0.;
    if c.settings.x==0. && n>1 {
        z=(altitude(vec2i(uv*c.dims.xy))-c.settings.z)/c.dims.w;
    }
    return Vary(c.vp*vec4f(p,z,1.),vec2f(uv.x,select(uv.y,1.-uv.y,c.settings.x==1.)),vec3f(0.),0);
}
@vertex fn mesh(@location(0) pos:vec3f,@location(1) normal:vec3f,@location(2) color:vec3f,
                @builtin(instance_index) instance:u32)->Vary{
    let p=place(instance,pos,normal);
    let light=0.36+0.64*max(0.,dot(normalize(p.normal),normalize(vec3f(-0.48,0.32,0.82))));
    let albedo=select(color, vec3f(0.76,0.78,0.8), c.settings.x==4.);
    let intensity=select(1.,mix(0.22,1.,c.sun.w),c.zenith.w>0.);
    return Vary(c.vp*vec4f(p.pos,1.),vec2f(-1.),albedo*light*intensity,0);
}
// Reproduce edgeMask and lotRegion on the visible pixels. Restrict the
// shoulder to the original mask and preserve single-pixel stripes.
fn lot_id(p:vec2i)->i32{
    let raw=sample_raw(p);
    let size=vec2i(c.dims.xy);
    for(var i=3;i>=0;i-=1){
        if c.lot[i].a==0. {continue;}
        let width=c.borders[i].a;
        var w=f32(raw[i]);
        if w==255. && c.style[i].y>0. && width>0. {
            let limit=min(8,i32(ceil(width*32.)));
            for(var d=1;d<=limit;d+=1){
                let x=vec2i(d,0);
                let y=vec2i(0,d);
                let l=p.x>=d && sample_raw(p-x)[i]==0u;
                let r=p.x+d<size.x && sample_raw(p+x)[i]==0u;
                let a=p.y>=d && sample_raw(p-y)[i]==0u;
                let b=p.y+d<size.y && sample_raw(p+y)[i]==0u;
                if l||r||a||b {
                    if !((l&&r)||(a&&b)){w=f32(128+8*(d-1));}
                    break;
                }
            }
        }
        if w/255.>0.5-width {return i*2+select(0,1,w/255.<=0.5+width);}
    }
    return -1;
}
fn relief(p:vec2i)->f32{
    let region=lot_id(p);
    if region<0{return 0.;}
    return c.style[region/2][2+region%2];
}
fn lot_color(p:vec2i)->vec3f{
    let region=lot_id(p);
    let slot=max(region/2,0);
    var color=vec3f(91.,125.,66.)/255.;
    var index=i32(c.period.z);
    if region>=0{
        color=c.lot[slot].rgb;
        index=i32(c.style[slot].x);
    }
    let cell=vec2i(textureDimensions(ecology))/4;
    if region>=0 && region%2==1 {
        color=c.borders[slot].rgb;
    }else if cell.x>0 {
        let at=vec2f(f32(p.x)+0.5,c.dims.y-f32(p.y)-0.5);
        let tile=vec2i(index%4,index/4)*cell;
        let q=vec2i(fract(at*c.period.xy)*vec2f(cell));
        let texel=vec3f(textureLoad(ecology,tile+q,0).rgb);
        if region<0 {color=texel/255.;}
        else {color=min(color*texel/128.,vec3f(1.));}
    }
    if c.period.w>0. && all(p>vec2i(0)) && all(p<vec2i(c.dims.xy)-1) {
        let x=vec2i(1,0);
        let y=vec2i(0,1);
        // Raster rows are top-down in the web editor and bottom-up here.
        let slope=relief(p+x)-relief(p-x)+relief(p+y)-relief(p-y);
        let level=i32(floor(clamp(slope*3.,-2.,2.)+0.5));
        let alpha=array<f32,5>(85.,43.,0.,51.,102.);
        color=mix(color,vec3f(select(0.,1.,level>0)),alpha[level+2]/255.);
    }
    return color;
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
    }else if c.settings.x==3. || c.settings.x==5.{
        let albedo=lot_color(i);
        color=select(pow((albedo+0.055)/1.055,vec3f(2.4)),albedo/12.92,albedo<=vec3f(0.04045));
        // Refined scene surfaces share scNightDim. Keep the standalone
        // paint editor and the white inspection view at neutral exposure.
        if c.settings.x==5. && c.visibility.z==0. {
            color *= mix(0.22,1.,c.sun.w);
        }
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
@vertex fn diffuse_vertex(@location(0) pos:vec3f, @location(1) normal:vec3f, @location(2) uv:vec2f,
                          @builtin(instance_index) instance:u32)->Vary {
    let p=place(instance,pos,normal);
    // RW4 coordinates are already native. In the old GLB path the exporter
    // negates V, then getTreeModelObject flips the texture back.
    return Vary(c.vp*vec4f(p.pos,1.),uv,p.normal,select(i32(p.paint),-1,p.tree>0.));
}
// Same linear paint strip and alpha semantics as getPropModelObject.
const paint_strip=array(
    vec3f(.92,.92,.9), vec3f(.75,.76,.78), vec3f(.16,.17,.19),
    vec3f(.55,.57,.6), vec3f(.72,.16,.14), vec3f(.38,.1,.1),
    vec3f(.16,.28,.55), vec3f(.1,.14,.32), vec3f(.2,.45,.2),
    vec3f(.14,.36,.34), vec3f(.78,.6,.14), vec3f(.65,.34,.12)
);
@fragment fn diffuse_pixel(v:Vary)->@location(0) vec4f {
    let albedo=textureSample(diffuse_map,diffuse_sampler,v.uv);
    if v.prop<0 && albedo.a<0.5 { discard; }
    var color=albedo.rgb;
    if v.prop>0 { color=mix(paint_strip[v.prop-1],color,albedo.a); }
    // Studio key, sky and rim in linear light. The diffuse input and frame
    // are both sRGB. Do not alpha-test vehicle glass or embedded prop maps.
    let eye=-normalize(vec3f(c.vp[0].z,c.vp[1].z,c.vp[2].z));
    let n=normalize(v.color+1e-7*eye);
    let key=max(0.,dot(n,normalize(vec3f(-0.48,0.32,0.82)+eye)));
    let rim=pow(1.-min(1.,abs(dot(n,eye))),3.);
    let linear=color*(1.6+2.2*key+rim+0.3*n.z)*mix(0.22,1.,c.sun.w);
    // Hejl filmic curve gives headroom for the key and lifts dark props.
    // The curve returns a display value, so undo its built-in gamma here.
    let x=max(linear-0.004,vec3f(0.));
    let display=x*(6.2*x+0.5)/(x*(6.2*x+1.7)+0.06);
    return vec4f(pow(display,vec3f(2.2)),1.);
}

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
    eye:vec4f,
    preview:vec4f,
};
@group(0) @binding(0) var<uniform> c: Camera;
@group(0) @binding(1) var data: texture_2d<u32>;
@group(0) @binding(2) var ecology: texture_2d<u32>;
struct ShadowCamera {
    clip:mat4x4f,
    params:vec4f,
};
@group(0) @binding(4) var sun_depth:texture_depth_2d;
@group(0) @binding(5) var sun_compare:sampler_comparison;
@group(0) @binding(6) var<uniform> shadow_camera:ShadowCamera;
fn scene_shadow(world:vec3f)->f32 {
    if c.visibility.z!=0. || c.sun.y<=0. || (c.visibility.x==0. && c.visibility.w==0.) ||
       textureDimensions(sun_depth).x<2u {return 1.;}
    let up=normalize(cross(c.lot_frame[0].xyz,c.lot_frame[1].xyz));
    let clip=shadow_camera.clip*vec4f(world+up*shadow_camera.params.x,1.);
    let q=clip.xy*vec2f(0.5,-0.5)+0.5;
    if any(q<vec2f(0.))||any(q>vec2f(1.))||clip.z<=0.||clip.z>=1. {return 1.;}
    let texel=1./vec2f(textureDimensions(sun_depth));
    let ref_z=clip.z-0.0003;
    // Four bilinear comparison taps cover the penumbra around the projected texel.
    let offsets=array(vec2f(-0.5,-0.5),vec2f(0.5,-0.5),vec2f(0.5,0.5),vec2f(-0.5,0.5));
    var light=0.;
    for(var j=0;j<4;j++){
        light+=textureSampleCompareLevel(sun_depth,sun_compare,q+texel*offsets[j],ref_z);
    }
    return light*0.25;
}

struct Vary {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) @interpolate(flat) prop: i32,
    @location(3) world:vec3f,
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
    let cut=row>=n;
    var cell=vec2u(idx/2u,row+1u-(idx%2u));
    if cut {cell=cut_cell(row-n,idx/2u,n);}
    let uv=vec2f(cell)/f32(n);
    if c.settings.x==5. {
        // The scene pass uses the brush slot for ground margins. Extrapolate
        // both position and UV so parking lines never move or stretch.
        let ground_uv=uv*(vec2f(1.)+c.brush.xy+c.brush.zw)-c.brush.xy;
        let world=c.lot_frame[2].xyz+c.lot_frame[0].xyz*(ground_uv.x-0.5)+c.lot_frame[1].xyz*(ground_uv.y-0.5);
        return Vary(c.vp*vec4f(world/c.dims.w,1.),ground_uv,vec3f(0.),0,world/c.dims.w);
    }
    let p=(uv-0.5)*c.dims.xy/max(c.dims.x,c.dims.y);
    var z=0.;
    if c.settings.x==0. && n>1 {
        let h=altitude(vec2i(uv*c.dims.xy));
        if cut {
            let upper=(idx%2u)==0u;
            z=(cut_height(h,-1024.,c.settings.z,upper)-c.settings.z)/c.dims.w;
            return Vary(c.vp*vec4f(p,z,1.),uv,cut_color(row-n,upper),-2,vec3f(p,z));
        }
        z=(h-c.settings.z)/c.dims.w;
    }
    return Vary(c.vp*vec4f(p,z,1.),vec2f(uv.x,select(uv.y,1.-uv.y,c.settings.x==1.)),vec3f(0.),0,vec3f(p,z));
}
@vertex fn mesh(@location(0) pos:vec3f,@location(1) normal:vec3f,@location(2) color:vec3f,
                @builtin(instance_index) instance:u32)->Vary{
    if c.settings.x==0. && pos.z< -10.5 {
        var projected=c.vp*vec4f(pos.xy,normal.z,1.);
        projected.z=projected.w*.001;
        return Vary(projected,vec2f(-1.),color,-2,vec3f(pos.xy,normal.z));
    }
    if c.settings.x==0. && pos.z< -9. {
        var height=0.;
        if c.settings.y>1. {
            height=(altitude(vec2i((pos.xy+0.5)*c.dims.xy))-c.settings.z)/c.dims.w;
        }
        var clip=c.vp*vec4f(pos.xy,height,1.);
        clip.z-=0.0003*clip.w;
        return Vary(clip,vec2f(-1.),color,-2,vec3f(pos.xy,height));
    }
    let p=place(instance,pos,normal);
    let key=select(normalize(vec3f(-0.48,0.32,0.82)),vec3f(c.sun.x,-c.sun.z,c.sun.y),c.preview.z>0.);
    // White previews draw both sides, including imported coplanar shells
    // with opposite normals. Light the visible side consistently.
    let toward_eye=c.eye.xyz-p.pos*c.eye.w;
    let n=select(p.normal,-p.normal,c.settings.x==4. && dot(p.normal,toward_eye)<0.);
    let light=0.36+0.64*max(0.,dot(normalize(n),key));
    let albedo=select(color, vec3f(0.76,0.78,0.8), c.settings.x==4.);
    let intensity=select(1.,mix(0.22,1.,c.sun.w),c.zenith.w>0.);
    return Vary(c.vp*vec4f(p.pos,1.),vec2f(-1.),albedo*light*intensity,0,p.pos);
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
// Atlas texels are bytes, not linearized RGB. Wrap each tile separately so
// bilinear taps on the seam never bleed from a neighbouring 4x4 sheet cell.
fn lot_texel(p:vec2i,tint:vec3f)->vec3f{
    return min(floor(vec3f(textureLoad(ecology,p,0).rgb)*tint+0.5),vec3f(255.));
}
fn lot_tile(origin:vec2i,cell:vec2i,index:i32,repeat_uv:vec2f,tint:vec3f)->vec3f{
    let base=origin+vec2i(index%4,index/4)*cell;
    let q=fract(repeat_uv)*vec2f(cell)-0.5;
    let a=vec2i(floor(q))+cell;
    let lo=base+a%cell;
    let hi=base+(a+vec2i(1))%cell;
    let t=fract(q);
    let top=mix(lot_texel(lo,tint),lot_texel(vec2i(hi.x,lo.y),tint),t.x);
    let bottom=mix(lot_texel(vec2i(lo.x,hi.y),tint),lot_texel(hi,tint),t.x);
    return mix(top,bottom,t.y);
}
fn lot_linear(s:vec3f)->vec3f{
    return select(pow((s+0.055)/1.055,vec3f(2.4)),s/12.92,s<=vec3f(0.04045));
}
// Standalone paintPreview.ts is anchored at the canvas upper left. Tint is
// applied to the pattern pixels before filtering. Borders are solid swatches.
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
        let tint=select(vec3f(1.),color*(255./128.),region>=0);
        color=lot_tile(vec2i(0),cell,index,at*c.period.xy,tint)/255.;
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
// groundCompose.ts: interpolate all four raw weights BEFORE selecting
// the first winning channel, even for borders or masks with zero alpha.
fn lot_weights(pt:vec2f)->vec4f{
    let q=clamp(pt-0.5,vec2f(0.),c.dims.xy-1.);
    let a=vec2i(q);
    let t=fract(q);
    let row0=mix(vec4f(sample_raw(a)),vec4f(sample_raw(a+vec2i(1,0))),t.x);
    let row1=mix(vec4f(sample_raw(a+vec2i(0,1))),vec4f(sample_raw(a+vec2i(1,1))),t.x);
    return mix(row0,row1,t.y)/255.;
}
fn lot_smooth(center:f32,w:f32)->f32{
    let lo=max(center-c.period.w,0.05);
    let hi=min(center+c.period.w,0.95);
    let t=clamp((w-lo)/max(hi-lo,1e-6),0.,1.);
    return t*t*(3.-2.*t);
}
fn lot_height(pt:vec2f)->f32{
    let weights=lot_weights(pt);
    var h=0.;
    for(var i=0;i<4;i+=1){
        if c.lot[i].a==0. {continue;}
        let width=c.borders[i].a;
        let cover=lot_smooth(0.5-width,weights[i]);
        let border=1.-lot_smooth(0.5+width,weights[i]);
        h=mix(h,mix(c.style[i].z,c.style[i].w,border),cover);
    }
    return h;
}
// Three MeshPhongMaterial: Lambert + BRDF_BlinnPhong with shininess 8,
// specular 0x111111, no distance attenuation for directional lights.
fn lot_light(n:vec3f,eye:vec3f,light:vec3f,radiance:vec3f,albedo:vec3f)->vec3f{
    let h=normalize(light+eye);
    let vh=max(dot(eye,h),0.);
    let f=mix(lot_linear(vec3f(17./255.)).x,1.,exp2((-5.55473*vh-6.98316)*vh));
    let spec=f*1.25*pow(max(dot(n,h),0.),8.);
    return radiance*max(dot(n,light),0.)*(albedo+spec);
}
fn lot_phong(albedo:vec3f,normal:vec3f,world:vec3f)->vec3f{
    let tangent=normalize(c.lot_frame[0].xyz);
    let bitangent=normalize(c.lot_frame[1].xyz);
    let n=normalize((normal.x*tangent+normal.y*bitangent)*1.8
        +normal.z*normalize(cross(tangent,bitangent)));
    let eye=normalize(c.eye.xyz-world*c.eye.w);
    // three-viewer.ts rotates game Z-up to Three Y-up around X by -pi/2.
    let key=vec3f(c.sun.x,-c.sun.z,c.sun.y);
    let fill=normalize(vec3f(-1.,0.8,0.4));
    let rim=normalize(vec3f(0.4,1.,-0.6));
    var result=albedo*0.38;
    result+=lot_light(n,eye,key,c.sunlight.rgb*2.2,albedo)*scene_shadow(world);
    result+=lot_light(n,eye,fill,lot_linear(vec3f(221.,230.,255.)/255.)*0.5,albedo);
    result+=lot_light(n,eye,rim,vec3f(0.65),albedo);
    result*=mix(0.22,1.,c.sun.w)/3.141592653589793;
    result+=albedo*asset_incident(world*c.dims.w,n,c.preview.x);
    // hejlTonemapping.ts. The render attachment performs final sRGB encoding.
    let x=max(vec3f(0.),result*1.12-0.004);
    return pow(x*(6.2*x+0.5)/(x*(6.2*x+1.7)+0.06),vec3f(2.2));
}
// Build the projected texel pitch from the screen-space footprint; the
// right column is a separate mip pyramid for each sheet, down to 1px/cell.
fn lot_level(origin:vec2i,cell:vec2i,index:i32,uv:vec2f,lod:i32,right:i32)->vec3f{
    let divisor=1i<<u32(lod);
    let start=select(origin,origin+vec2i(right,4*cell.y-8*cell.y/divisor),lod>0);
    return lot_tile(start,cell/divisor,index,uv,vec3f(1.));
}
fn lot_filtered(origin:vec2i,cell:vec2i,index:i32,uv:vec2f,dx:vec2f,dy:vec2f)->vec3f{
    let right=i32(max(c.lot_frame[0].w,c.lot_frame[2].w));
    let dims=4*cell;
    if i32(textureDimensions(ecology).x)<=right || any((dims&(dims-1))!=vec2i(0)){
        return lot_tile(origin,cell,index,uv,vec3f(1.));
    }
    let scale=c.period.xy*vec2f(cell);
    let pitch=max(length(dx*scale),length(dy*scale));
    let level=min(log2(max(1.,pitch)),log2(f32(min(cell.x,cell.y))));
    let a=lot_level(origin,cell,index,uv,i32(level),right);
    if fract(level)==0. {return a;}
    return mix(a,lot_level(origin,cell,index,uv,i32(ceil(level)),right),fract(level));
}
// Legacy package_service::compose_lot_albedo_rgba builds the flat white
// preview at source resolution. Three's sRGB texture filters in linear space.
fn lot_flat_pixel(p:vec2i,cell:vec2i)->vec3f{
    let weights=vec4f(sample_raw(p))/255.;
    for(var i=3;i>=0;i-=1){
        let width=c.borders[i].a;
        if weights[i]>0.5-width {
            return lot_linear(select(c.lot[i].rgb,c.borders[i].rgb,weights[i]<=0.5+width));
        }
    }
    if cell.x==0 {return lot_linear(vec3f(92.,113.,100.)/255.);}
    let uv=(vec2f(p)+0.5)/c.dims.xy;
    let at=min(vec2i(vec2f(1.-uv.x,uv.y)*vec2f(cell)),cell-1);
    let index=i32(c.period.z);
    return lot_linear(vec3f(textureLoad(ecology,vec2i(index%4,index/4)*cell+at,0).rgb)/255.);
}
fn lot_source_white(pt:vec2f,cell:vec2i)->vec3f{
    let f=clamp(pt-0.5,vec2f(0.),c.dims.xy-1.);
    let a=vec2i(f);
    let b=min(a+1,vec2i(c.dims.xy)-1);
    let t=fract(f);
    let top=mix(lot_flat_pixel(a,cell),lot_flat_pixel(vec2i(b.x,a.y),cell),t.x);
    let bottom=mix(lot_flat_pixel(vec2i(a.x,b.y),cell),lot_flat_pixel(b,cell),t.x);
    return mix(top,bottom,t.y);
}
// Ground with geometry but without an editable four-channel weight map.
// Three's albedo fallback is already row-flipped by package_service.
fn lot_flat_source(uv:vec2f)->vec3f{
    let p=clamp(uv*c.dims.xy-0.5,vec2f(0.),c.dims.xy-1.);
    let lo=vec2i(p);
    let hi=min(lo+1,vec2i(c.dims.xy)-1);
    let t=fract(p);
    let a=lot_linear(vec3f(sample_raw(lo).rgb)/255.);
    let b=lot_linear(vec3f(sample_raw(vec2i(hi.x,lo.y)).rgb)/255.);
    let d=lot_linear(vec3f(sample_raw(vec2i(lo.x,hi.y)).rgb)/255.);
    let e=lot_linear(vec3f(sample_raw(hi).rgb)/255.);
    return mix(mix(a,b,t.x),mix(d,e,t.x),t.y);
}
fn lot_package_fallback(v:Vary,dx:vec2f,dy:vec2f)->vec4f{
    let pixel=max(sqrt(dx*dx+dy*dy),vec2f(1e-7));
    let edge=min(v.uv,1.-v.uv)/pixel;
    if min(edge.x,edge.y)<1. {return vec4f(lot_linear(vec3f(154.,164.,184.)/255.),1.);}
    if c.lot[0].a==4. {
        let up=normalize(cross(c.lot_frame[0].xyz,c.lot_frame[1].xyz));
        let lighting=asset_incident(v.world*c.dims.w,up,c.preview.x);
        return vec4f(lot_flat_source(v.uv)*(1.+lighting),1.);
    }
    return vec4f(lot_linear(vec3f(107.,118.,137.)/255.),0.08);
}
fn lot_scene(v:Vary,dx:vec2f,dy:vec2f)->vec3f{
    let pt=v.uv*c.dims.xy;
    let surface_size=vec2i(vec2f(c.lot_frame[0].w,c.lot_frame[1].w));
    let outside=any(v.uv<vec2f(0.)) || any(v.uv>vec2f(1.));
    if outside {
        var base=vec3f(92.,113.,100.)/255.;
        if surface_size.x>0 {
            let repeat=vec2f(v.uv.x-0.5,0.5-v.uv.y)*c.period.xy;
            base=lot_filtered(vec2i(0),surface_size/4,i32(c.period.z),repeat,dx,dy)/255.;
        }
        if c.visibility.z>0. {return lot_linear(base);}
        return lot_phong(lot_linear(base),vec3f(0.,0.,1.),v.world);
    }
    if c.visibility.z>0. && c.lot[0].a==2. {
        return lot_source_white(pt,surface_size/4);
    }
    let weights=lot_weights(pt);
    let normal_width=i32(c.lot_frame[2].w);
    // World-centred repeat; only the atlas's Y axis is inverted. The raw
    // mask already has the row order of decode_lot_mask_entry (flipY=false).
    let uv=vec2f(v.uv.x-0.5,0.5-v.uv.y)*c.period.xy;
    var index=i32(c.period.z);
    var color=vec3f(1.);
    var covered=false;
    for(var i=3;i>=0;i-=1){
        if c.lot[i].a==0. {continue;}
        let width=c.borders[i].a;
        if weights[i]>0.5-width {
            let border=weights[i]<=0.5+width;
            color=select(c.lot[i].rgb,c.borders[i].rgb,border);
            index=i32(select(c.style[i].x,c.style[i].y,border));
            covered=true;
            break;
        }
    }
    // authoredAlbedoDataUrl uses no atlas.
    if c.visibility.z>0. {return lot_linear(color);}
    // Never multiply the diffuse sheet into an already coloured area.
    if !covered && surface_size.x>0 {
        color=round(lot_filtered(vec2i(0),surface_size/4,index,uv,dx,dy))/255.;
    }
    if normal_width==0 && surface_size.x==0 && c.period.w==0. {
        let up=normalize(cross(c.lot_frame[0].xyz,c.lot_frame[1].xyz));
        let lighting=asset_incident(v.world*c.dims.w,up,c.preview.x);
        return lot_linear(color)*(mix(0.22,1.,c.sun.w)+lighting);
    }
    var n=vec3f(0.,0.,1.);
    if normal_width>0 {
        let normal_size=vec2i(normal_width,i32(textureDimensions(ecology).y)-surface_size.y);
        n=lot_filtered(vec2i(0,surface_size.y),normal_size/4,index,uv,dx,dy)/127.5-0.9985;
    }
    if covered && c.period.w>0. {
        let x=vec2f(0.25,0.);
        let y=vec2f(0.,0.25);
        n.x+=lot_height(pt-x)-lot_height(pt+x);
        n.y+=lot_height(pt-y)-lot_height(pt+y);
    }
    // Quantise once, matching the normal map's Uint8ClampedArray and
    // groundTintDetail.ts. Its coverage test is deliberately nearest.
    n=round((n/max(length(n),1e-7)*0.5+0.5)*255.)/127.5-1.;
    if normal_width>0 && any(sample_raw(vec2i(pt))>=vec4u(128u)) {
        let detail=clamp(1.-0.55*(n.x+n.y),0.6,1.4);
        color=min(floor(color*255.*detail+0.5),vec3f(255.))/255.;
    }
    return lot_phong(lot_linear(color),n,v.world);
}
// The mesh entry point always emits uv = (-1,-1). Keep route overlays and
// untextured meshes independent of the much larger Lot sampling program.
@fragment fn shade_mesh(v:Vary)->@location(0) vec4f{
    let face=cross(dpdy(v.world),dpdx(v.world));
    if v.prop == -2 {return vec4f(v.color,1.);}
    let n=face*inverseSqrt(max(dot(face,face),1e-24));
    let lighting=asset_incident(v.world*c.dims.w,n,c.preview.x);
    return vec4f(v.color*(1.+lighting),1.);
}
@fragment fn shade(v:Vary)->@location(0) vec4f{
    let dx_uv=dpdx(v.uv);
    let dy_uv=dpdy(v.uv);
    if v.prop == -2 {return vec4f(v.color,1.);}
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
            let fields=vec4f(textureLoad(ecology,uv,0))/255.;
            // Grass amount follows the terrain sampler, not the forest channel.
            let grass=sqrt(fields.r*fields.b);
            let base=mix(vec3f(0.67,0.55,0.31),vec3f(0.16,0.35,0.19),grass);
            land=mix(land,mix(base,vec3f(0.04,0.18,0.08),fields.g*c.lot[0].z),smoothstep(0.,8.,h));
        }
        let water=mix(vec3f(0.011,0.055,0.12),vec3f(0.055,0.42,0.49),smoothstep(-75.,1.,h));
        color=select(water*(0.66+light*0.4),land*light,h>=0. || c.lot[0].y<0.5);
        if ed.x>1u && c.settings.w>0. {
            let uv=clamp(vec2i(v.uv*vec2f(ed)),vec2i(0),vec2i(ed)-1);
            let strength=f32(textureLoad(ecology,uv,0)[u32(c.settings.w)-1u])/255.;
            if c.settings.w==4. {
                color=mix(color*0.7,vec3f(1.,0.68,0.075),strength);
            }else{
                color=mix(vec3f(0.018,0.033,0.075),vec3f(0.2,0.72,0.88),strength)*light;
            }
        }
    }else if c.settings.x==3. {
        color=lot_linear(lot_color(i));
    }else if c.settings.x==5. {
        if c.lot[0].a>=3. {return lot_package_fallback(v,dx_uv,dy_uv);}
        color=lot_scene(v,dx_uv,dy_uv);
    }else if c.settings.x==1.{
        let rgba=vec4f(sample_raw(i))/255.;
        let checker=select(0.16,0.26,((u32(v.pos.x/12.)+u32(v.pos.y/12.))&1u)!=0u);
        color=mix(vec3f(checker),pow(rgba.rgb,vec3f(2.2)),rgba.a);
        if c.settings.w>0. {color=vec3f(rgba[u32(c.settings.w)-1u]);}
    }else{
        let lines=abs(fract(v.uv*32.-0.5)-0.5);
        color=mix(vec3f(0.035,0.052,0.068),vec3f(0.11,0.15,0.17),1.-smoothstep(0.,0.05,min(lines.x,lines.y)));
    }
    if c.settings.x!=5. && c.brush.z>0. && abs(distance(pt,c.brush.xy)-c.brush.z)<c.brush.w {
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
    return Vary(c.vp*vec4f(p.pos,1.),uv,p.normal,select(i32(p.paint),-1,p.tree>0.),p.pos);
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
    if c.preview.w>0. && albedo.a<0.3 { discard; }
    if v.prop<0 && albedo.a<0.5 { discard; }
    var color=albedo.rgb;
    if v.prop>0 { color=mix(paint_strip[v.prop-1],color,albedo.a); }
    // Studio key, sky and rim in linear light. The diffuse input and frame
    // are both sRGB. Do not alpha-test vehicle glass or embedded prop maps.
    let eye=normalize(c.eye.xyz-v.world*c.eye.w);
    let n=normalize(v.color+1e-7*eye);
    let direction=select(normalize(vec3f(-0.48,0.32,0.82)+eye),vec3f(c.sun.x,-c.sun.z,c.sun.y),c.preview.z>0.);
    let key=max(0.,dot(n,direction));
    let rim=pow(1.-min(1.,abs(dot(n,eye))),3.);
    let source=asset_incident(v.world*c.dims.w,n,c.preview.x);
    let linear=color*(1.6+2.2*key+rim+0.3*n.z)*mix(0.22,1.,c.sun.w)+color*source;
    // Hejl filmic curve gives headroom for the key and lifts dark props.
    // The curve returns a display value, so undo its built-in gamma here.
    let x=max(linear-0.004,vec3f(0.));
    let display=x*(6.2*x+0.5)/(x*(6.2*x+1.7)+0.06);
    return vec4f(pow(display,vec3f(2.2)),1.);
}

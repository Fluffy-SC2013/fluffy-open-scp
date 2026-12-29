// building4 material preview. The source slot order and formulas follow
// property-editor/refinedRender.ts (loadTintTextures, injectTintShader)
// and render/exec/three/reliefShader.ts. All lighting runs in linear space.
struct Camera {
    vp: mat4x4f,
    dims: vec4f,
}
@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var tint_map: texture_2d<f32>;
@group(1) @binding(1) var linear: sampler;
@group(1) @binding(2) var params: texture_2d<f32>;
@group(1) @binding(3) var normals: texture_2d<f32>;
@group(1) @binding(4) var control: texture_2d<f32>;
@group(1) @binding(5) var palette: texture_2d<f32>;
@group(1) @binding(6) var rooms: texture_2d<f32>;

struct Surface {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec4f,
    @location(1) material: vec2f,
    @location(2) model: vec3f,
    @location(3) normal: vec3f,
}

@vertex fn facade_vertex(@location(0) pos:vec3f, @location(1) normal:vec3f,
                         @location(2) uv:vec4f, @location(3) material:vec2f) -> Surface {
    return Surface(camera.vp*vec4f(pos,1.), uv, material, pos*camera.dims.w, normal);
}

// Guard against adjacent atlas tiles, including negative-scale mirrored windows.
fn atlas(tex:texture_2d<f32>, uv:vec2f, region:vec4f) -> vec4f {
    let inset=min(0.5/vec2f(textureDimensions(tex)),abs(region.xy)*0.5);
    let lo=min(region.zw,region.zw+region.xy)+inset;
    let hi=max(region.zw,region.zw+region.xy)-inset;
    return textureSampleLevel(tex,linear,clamp(uv,lo,hi),0.);
}

fn cubic(t:f32) -> vec4f {
    let t2=t*t;
    let t3=t2*t;
    return vec4f(-0.5*t+t2-0.5*t3,1.-2.5*t2+1.5*t3,0.5*t+2.*t2-1.5*t3,-0.5*t2+0.5*t3);
}

// scSampleFacade: combine the two central weights into one bilinear tap.
// Clamp the reconstructed control channels to the four central texels so
// magnification cannot invent palette selectors or cut-outs at the edges.
fn base_tint(uv:vec2f, region:vec4f, dx:vec2f, dy:vec2f) -> vec4f {
    let size=vec2f(textureDimensions(tint_map));
    let footprint=max(length(dx*size),length(dy*size));
    let bilinear=atlas(tint_map,uv,region);
    if footprint>=1. {return bilinear;}
    let p=uv*size-0.5;
    let xw=cubic(fract(p.x));
    let yw=cubic(fract(p.y));
    let wx=vec3f(xw.x,xw.y+xw.z,xw.w);
    let wy=vec3f(yw.x,yw.y+yw.z,yw.w);
    let u=floor(p.x)+vec3f(-0.5,0.5+xw.z/wx.y,2.5);
    let v=floor(p.y)+vec3f(-0.5,0.5+yw.z/wy.y,2.5);
    var sum=vec4f(0.);
    for(var y=0;y<3;y++){
        for(var x=0;x<3;x++){
            sum+=atlas(tint_map,vec2f(u[x],v[y])/size,region)*wx[x]*wy[y];
        }
    }
    var low=vec4f(1.);
    var high=vec4f(0.);
    for(var y=0;y<2;y++){
        for(var x=0;x<2;x++){
            let tap=(floor(p)+vec2f(f32(x),f32(y))+0.5)/size;
            let data=atlas(tint_map,tap,region);
            low=min(low,data);
            high=max(high,data);
        }
    }
    return mix(bilinear,clamp(sum,low,high),1.-smoothstep(0.5,1.,footprint));
}

// The 512x16 table stores 2x2 subpixels for each of 256x8 logical entries.
// Variation row zero for standalone buildings, row seven for surface data.
fn pal(controls:vec4f, origin:vec2f) -> vec4f {
    let uv=origin+(controls.rg+0.5)/vec2f(512.,16.);
    return textureLoad(palette,vec2i(fract(uv)*vec2f(textureDimensions(palette))),0);
}

// Use the derivatives of each layer independently. The sign of the determinant
// must survive on mirrored windows. Degenerate projection disables parallax.
fn tangent_frame(n:vec3f, px:vec3f, py:vec3f, ux:vec2f, uy:vec2f)->mat3x3f {
    let det=ux.x*uy.y-uy.x*ux.y;
    let t=(px*uy.y-py*ux.y)*sign(det);
    let b=(py*ux.x-px*uy.x)*sign(det);
    if abs(det)<1e-10 || dot(t,t)<1e-18 || dot(b,b)<1e-18 {
        return mat3x3f(vec3f(0.),vec3f(0.),n);
    }
    return mat3x3f(normalize(t),normalize(b),n);
}

fn relief(source:vec2f, eye:vec3f, region:vec4f) -> vec2f {
    let ray=-eye.xy*0.16/(max(abs(region.xy),vec2f(1e-4))*max(eye.z,1e-4));
    let ds=vec3f(ray,1.);
    let ratio=length(ray*region.xy);
    var p=vec3f(source-ray*(23./255.),0.);
    var last=0.;
    for(var i=0;i<8;i++){
        let uv=saturate(p.xy)*region.xy+region.zw;
        let value=atlas(control,uv,region);
        let cone=value.g*0.5;
        let height=saturate(value.r-p.z);
        let step=cone*height/max(ratio+cone,1e-5);
        if height>0. {last=step;}
        p+=ds*step;
    }
    var delta=ds*last;
    p-=delta;
    for(var j=0;j<2;j++){
        delta*=0.5;
        let uv=saturate(p.xy)*region.xy+region.zw;
        p+=select(-delta,delta,atlas(control,uv,region).r>=p.z);
    }
    return p.xy;
}

fn noise(seed:vec3f)->f32 {
    let v=seed*vec3f(78.233,12.9898,43758.5453)+0.819*vec3f(78.233,12.9898,43758.5453);
    return fract(v.z*fract(v.x*fract(v.y)));
}

fn interior(eye:vec3f,uv:vec2f,position:vec3f,seed:f32,selection:vec2f)->vec4f {
    // Clip a view ray against the interior box. Parallel axes do not
    // constrain the intersection (notably on front-facing camera angles).
    let dir=eye*vec3f(1.,1.,0.5);
    let pos=vec3f(1.-2.*fract(uv),0.);
    let k=select(vec3f(1e8),(1.-sign(dir)*pos)/max(abs(dir),vec3f(1e-8)),abs(dir)>vec3f(1e-8));
    let hit=pos+dir*min(k.x,min(k.y,k.z));
    let projected=0.5-hit.xy*mix(0.9,0.5,hit.z)*0.5;
    let q=floor(position.xy*2.)+floor(position.zz*2.);
    let key=select(seed,noise(vec3f(q,seed)),seed<0.5);
    let room=noise(vec3f(floor(uv),key))*4.;
    let variant=floor(room)*4.+floor(fract(room)*4.);
    return textureSampleLevel(rooms,linear,projected*selection.x+vec2f(variant*selection.x,selection.y),0.);
}

@fragment fn facade_pixel(v:Surface)->@location(0) vec4f {
    // Interpolate the *column address*, not its transforms. This is important
    // for mixed-column triangles and has to happen in the fragment stage.
    let col=clamp(i32(v.material.x),0,i32(textureDimensions(params).x)-1);
    let origin=textureLoad(params,vec2i(col,0),0);
    let base=textureLoad(params,vec2i(col,1),0);
    let top=textureLoad(params,vec2i(col,2),0);
    let padding=textureLoad(params,vec2i(col,3),0);
    let eye=-normalize(vec3f(camera.vp[0].z,camera.vp[1].z,camera.vp[2].z));
    let n=normalize(v.normal+eye*1e-7);
    let forward=select(-n,n,dot(n,eye)>=0.);
    let px=dpdx(v.model);
    let py=dpdy(v.model);
    let ux=dpdx(v.uv);
    let uy=dpdy(v.uv);
    let frame=tangent_frame(forward,px,py,ux.xy,uy.xy);
    let base_uv=fract(v.uv.xy)*base.xy+base.zw;
    let tint=base_tint(base_uv,base,ux.xy*base.xy,uy.xy*base.xy);
    if tint.a<0.5 {discard;}
    var normal=atlas(normals,base_uv,base);
    var shader=atlas(control,base_uv,base);
    var color=pal(tint,vec2f(origin.x,0.));
    var surface=pal(tint,vec2f(origin.x,0.875));
    var brightness=tint.b;
    if all(abs(top.xy)>vec2f(1e-6)) {
        var tile=fract(v.uv.zw)*(1.+padding.xy)-padding.xy*0.5;
        if textureDimensions(control).x>1u {
            let layer=tangent_frame(forward,px,py,ux.zw,uy.zw);
            tile=relief(tile,eye*layer,top);
        }
        if all(tile>=vec2f(0.)) && all(tile<=vec2f(1.)) {
            let uv=tile*top.xy+top.zw;
            let overlay=atlas(tint_map,uv,top);
            let a=overlay.a;
            color=mix(color,pal(overlay,vec2f(origin.y,0.)),a);
            surface=mix(surface,pal(overlay,vec2f(origin.y,0.875)),a);
            brightness=mix(brightness,overlay.b,a);
            if a>0.001 {
                normal=mix(normal,atlas(normals,uv,top),a);
                shader=mix(shader,atlas(control,uv,top),a);
            }
        }
    }
    brightness*=2.;
    let direction=frame*(normal.rgb*2.-0.9985);
    let mapped=select(forward,normalize(direction),dot(direction,direction)>1e-10);
    let sun=normalize(vec3f(-0.48,0.32,0.82));
    let sky=mix(vec3f(0.14,0.12,0.1),vec3f(0.57,0.74,0.94),saturate(mapped.z+0.5));
    let light=0.25+sky*0.58+max(0.,dot(mapped,sun))*0.9;
    let exterior=color.rgb*brightness*normal.a;
    let spec=select(shader.b,shader.g,shader.a>=0.5)*2.;
    let gloss=color.a*brightness;
    let shine=pow(saturate(dot(mapped,normalize(eye+sun))),gloss*gloss*gloss*2048.+1.);
    let specular=spec*brightness*(surface.a*shine+surface.g*sky*0.3);
    var diffuse=exterior;
    var emission=exterior*surface.r*brightness;
    if textureDimensions(rooms).x>1u && shader.a<0.999 && origin.z>0. {
        let uv=v.uv.xy*base.xy*padding.zw;
        let room=interior((eye*frame)*padding.zwz,uv,v.model,v.material.y,origin.zw);
        diffuse=mix(room.rgb,exterior,shader.a);
        emission=mix(room.rgb*(room.a*16.),emission,shader.a);
    }
    return vec4f(light*diffuse+emission+specular,1.);
}

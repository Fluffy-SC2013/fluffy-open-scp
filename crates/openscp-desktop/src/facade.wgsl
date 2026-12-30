// building4 material preview. The source slot order and formulas follow
// property-editor/refinedRender.ts (loadTintTextures, injectTintShader)
// and render/exec/three/reliefShader.ts. All lighting runs in linear space.
struct Camera {
    vp: mat4x4f,
    dims: vec4f,
    // view.wgsl settings, brush, Lot and atlas controls occupy 15 vectors.
    reserved: array<vec4f,15>,
    sun: vec4f,      // direction + day factor
    sunlight: vec4f, // color + power
    zenith: vec4f,   // color + spherical average luminance
    horizon: vec4f,  // color + relief
    ground: vec4f,
    lot_and_visibility: array<vec4f,4>,
    eye: vec4f, // orthographic direction or perspective origin, in scene units
    preview: vec4f, // local light visibility, magnification, reserved
}
override footprint_scale: f32 = 1.;
@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var tint_map: texture_2d<f32>;
@group(1) @binding(1) var linear: sampler;
@group(1) @binding(2) var params: texture_2d<f32>;
@group(1) @binding(3) var normals: texture_2d<f32>;
@group(1) @binding(4) var control: texture_2d<f32>;
@group(1) @binding(5) var palette: texture_2d<f32>;
@group(1) @binding(6) var rooms: texture_2d<f32>;
@group(1) @binding(7) var<uniform> capabilities:vec4u;

struct Surface {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(perspective, sample) uv: vec4f,
    @location(1) @interpolate(perspective, sample) material: vec2f,
    @location(2) @interpolate(perspective, sample) model: vec3f,
    @location(3) @interpolate(perspective, sample) normal: vec3f,
    @location(4) @interpolate(perspective, sample) tangent: vec3f,
    @location(5) @interpolate(flat) object_origin:vec3f,
    @location(6) @interpolate(flat) relief_enabled:u32,
}

@vertex fn facade_vertex(@location(0) pos:vec3f, @location(1) normal:vec3f,
                         @location(2) uv:vec4f, @location(3) material:vec2f,
                         @location(4) tangent:vec3f,
                         @builtin(instance_index) instance:u32) -> Surface {
    let p=place(instance,pos,normal);
    // refinedRender.ts vModelPos is modelMatrix * (0,0,0,1), never the
    // interpolated surface position. Re-centering a standalone RW4 is a
    // framing operation, not a different placement for every window.
    var world=vec3f(0.);
    var t=tangent;
    if instance!=0u {
        let m=placements[instance];
        world=m[3].xyz*camera.dims.w;
        let local=mat3x3f(m[0].xyz,m[1].xyz,m[2].xyz)*tangent;
        t=select(tangent,normalize(local),dot(local,local)>1e-20);
    }
    // One zoom-adjusted distance per placement. A per-fragment cutoff can
    // split an entire facade at the 126 m boundary, even across one door.
    let offset=camera.eye.xyz*camera.dims.w-world;
    let near=camera.eye.w==0. || dot(offset,offset)<=16000.*camera.preview.y*camera.preview.y;
    let origin=vec3f(world.x,world.z,-world.y);
    return Surface(camera.vp*vec4f(p.pos,1.), uv, material, p.pos*camera.dims.w, p.normal,t,origin,
                   u32(near && camera.horizon.w>0.));
}

// Guard against adjacent atlas tiles, including negative-scale mirrored windows.
fn atlas(tex:texture_2d<f32>, uv:vec2f, region:vec4f, gradient:mat2x2f) -> vec4f {
    let inset=min(0.5/vec2f(textureDimensions(tex)),abs(region.xy)*0.5);
    let lo=min(region.zw,region.zw+region.xy)+inset;
    let hi=max(region.zw,region.zw+region.xy)-inset;
    return textureSampleGrad(tex,linear,clamp(uv,lo,hi),gradient[0],gradient[1]);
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
    let bilinear=atlas(tint_map,uv,region,mat2x2f(dx,dy));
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
            sum+=atlas(tint_map,vec2f(u[x],v[y])/size,region,mat2x2f())*wx[x]*wy[y];
        }
    }
    var low=vec4f(1.);
    var high=vec4f(0.);
    for(var y=0;y<2;y++){
        for(var x=0;x<2;x++){
            let tap=(floor(p)+vec2f(f32(x),f32(y))+0.5)/size;
            let data=atlas(tint_map,tap,region,mat2x2f());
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

// reliefShader.ts scReliefEyeDir. WebGPU's framebuffer Y runs down,
// so negate dpdy for both geometry and Top UV before deriving handedness.
// A sheared or mirrored Top island must not shear the depth axis.
fn relief_eye(eye:vec3f,n:vec3f,px:vec3f,py:vec3f,ux:vec2f,uy:vec2f)->vec3f {
    // A raw UV area per pixel shrinks with zoom, render resolution and
    // Building4's often very different U/V tile padding. Normalize each
    // axis independently before checking for collinearity. Positive scales
    // preserve the tangent direction and the sign of mirrored islands.
    let scale=max(abs(ux),abs(uy));
    if any(scale==vec2f(0.)) {return vec3f(0.,0.,1.);}
    let dx=ux/scale;
    let dy=uy/scale;
    let det=dx.x*dy.y-dy.x*dx.y;
    if abs(det)<1e-6 {return vec3f(0.,0.,1.);}
    let face=cross(px,py);
    let front=select(eye,face,dot(face,face)>1e-16);
    let normal=select(-n,n,dot(n,front)>=0.);
    let tangent=(px*dy.y-py*dx.y)*sign(det);
    let ortho=tangent-normal*dot(tangent,normal);
    if dot(ortho,ortho)<1e-20 {return vec3f(0.,0.,1.);}
    let u=normalize(ortho);
    let v=cross(normal,u)*sign(det);
    return normalize(eye*mat3x3f(u,v,normal));
}

fn relief(source:vec2f, eye:vec3f, region:vec4f, gradient:mat2x2f) -> vec2f {
    let safe_z=select(eye.z,select(-1e-4,1e-4,eye.z>=0.),abs(eye.z)<1e-4);
    let ray=-eye.xy*0.16/(max(abs(region.xy),vec2f(1e-4))*safe_z);
    let ds=vec3f(ray,1.);
    let ratio=length(ray*region.xy);
    var p=vec3f(source-ray*(23./255.),0.);
    var last=0.;
    // building4ClipAndReliefMapPS high-quality permutation (40212002:3).
    // A zero advance would sample the exact same point for all later steps.
    for(var i=0;i<12;i++){
        let uv=saturate(p.xy)*region.xy+region.zw;
        let value=atlas(control,uv,region,gradient);
        let cone=value.g*0.5;
        let height=saturate(value.r-p.z);
        let step=cone*height/max(ratio+cone,1e-5);
        if height>0. {last=step;}
        if step==0. {break;}
        p+=ds*step;
    }
    if last==0. {return p.xy;}
    var delta=ds*last;
    p-=delta;
    for(var j=0;j<4;j++){
        delta*=0.5;
        let uv=saturate(p.xy)*region.xy+region.zw;
        p+=select(-delta,delta,atlas(control,uv,region,gradient).r>=p.z);
    }
    return p.xy;
}

fn noise(seed:vec3f)->f32 {
    let v=seed*vec3f(78.233,12.9898,43758.5453)+0.819*vec3f(78.233,12.9898,43758.5453);
    return fract(v.z*fract(v.x*fract(v.y)));
}

fn interior(eye:vec3f,uv:vec2f,position:vec3f,seed:f32,selection:vec2f,gradient:mat2x2f)->vec4f {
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
    let coord=projected*selection.x+vec2f(variant*selection.x,selection.y);
    return textureSampleGrad(rooms,linear,coord,gradient[0],gradient[1]);
}

fn sky_radiance(dir:vec3f)->vec3f {
    let up=clamp(dir.z,-1.,1.);
    let glow=pow(saturate(dot(dir,camera.sun.xyz)),8.)*0.30;
    let sky=mix(camera.horizon.rgb,camera.zenith.rgb,pow(saturate(up),0.45));
    return mix(camera.ground.rgb,sky+camera.sunlight.rgb*glow,smoothstep(-0.15,0.05,up));
}

@fragment fn facade_pixel(v:Surface)->@location(0) vec4f {
    // Interpolate the *column address*, not its transforms. This is important
    // for mixed-column triangles and has to happen in the fragment stage.
    let col=clamp(i32(v.material.x),0,i32(textureDimensions(params).x)-1);
    let origin=textureLoad(params,vec2i(col,0),0);
    let base=textureLoad(params,vec2i(col,1),0);
    let top=textureLoad(params,vec2i(col,2),0);
    let padding=textureLoad(params,vec2i(col,3),0);
    let view=camera.eye.xyz*camera.dims.w-v.model;
    let eye=select(camera.eye.xyz,normalize(view),camera.eye.w>0.);
    let n=normalize(v.normal+eye*1e-7);
    let forward=select(-n,n,dot(n,eye)>=0.);
    let px=dpdx(v.model);
    let py=dpdy(v.model);
    let ux=dpdx(v.uv);
    let uy=dpdy(v.uv);
    let frame=tangent_frame(forward,px,py,ux.xy,uy.xy);
    let base_uv=fract(v.uv.xy)*base.xy+base.zw;
    // Differentiate the unwrapped coordinates. Tile boundaries and large
    // padding must not trigger coarse atlas levels or blur the window motif.
    // Derivatives are measured a full pixel apart, even in sample-rate
    // shaders. Four equal-area samples each integrate a half-width footprint.
    let base_grad=mat2x2f(ux.xy*base.xy,uy.xy*base.xy)*footprint_scale;
    let top_grad=mat2x2f(ux.zw*top.xy,uy.zw*top.xy)*footprint_scale;
    let tint=base_tint(base_uv,base,base_grad[0],base_grad[1]);
    if tint.a<0.5 {discard;}
    var normal=atlas(normals,base_uv,base,base_grad);
    var shader=atlas(control,base_uv,base,base_grad);
    var color=pal(tint,vec2f(origin.x,0.));
    var surface=pal(tint,vec2f(origin.x,0.875));
    var brightness=tint.b;
    if all(abs(top.xy)>vec2f(1e-6)) {
        var tile=fract(v.uv.zw)*(1.+padding.xy)-padding.xy*0.5;
        if v.relief_enabled!=0u && capabilities.x!=0u {
            let ray=relief_eye(eye,n,px,-py,ux.zw,-uy.zw);
            tile=relief(tile,ray,top,base_grad);
        }
        if all(tile>=vec2f(0.)) && all(tile<=vec2f(1.)) {
            let uv=tile*top.xy+top.zw;
            let overlay=atlas(tint_map,uv,top,top_grad);
            let a=overlay.a;
            color=mix(color,pal(overlay,vec2f(origin.y,0.)),a);
            surface=mix(surface,pal(overlay,vec2f(origin.y,0.875)),a);
            brightness=mix(brightness,overlay.b,a);
            if a>0.001 {
                normal=mix(normal,atlas(normals,uv,top,top_grad),a);
                shader=mix(shader,atlas(control,uv,top,top_grad),a);
            }
        }
    }
    brightness*=2.;
    // ApplyNormalMap: RW4 TANGENT0 has implicit positive handedness.
    // Orthogonalize after interpolation, preserving the derivative frame
    // separately for the interior boxes and the independent Top UVs.
    var normal_frame=frame;
    let bitangent=cross(n,v.tangent);
    if dot(bitangent,bitangent)>1e-10 {
        let b=normalize(bitangent);
        let face=select(-1.,1.,dot(n,eye)>=0.);
        normal_frame=mat3x3f(cross(b,n)*face,b*face,forward);
    }
    let direction=normal_frame*(normal.rgb*2.-0.9985);
    let mapped=select(forward,normalize(direction),dot(direction,direction)>1e-10);
    // ThreeViewer rotates the Z-up model by -90 degrees around X. Convert
    // its key, fill and rim directions back into native scene space.
    let sun=vec3f(camera.sun.x,-camera.sun.z,camera.sun.y);
    let sky_lum=dot(sky_radiance(mapped),vec3f(0.2126,0.7152,0.0722));
    let factor=mix(1.,clamp(sky_lum/camera.zenith.w,0.25,2.5),0.6);
    let daylight=mix(0.22,1.,camera.sun.w);
    let sun_mod=saturate(dot(sun,mapped));
    let fill=saturate(dot(mapped,normalize(vec3f(-1.,0.8,0.4))));
    let rim=saturate(dot(mapped,normalize(vec3f(0.4,1.,-0.6))));
    let diffuse_lights=0.38*factor+2.2*sun_mod*camera.sunlight.rgb+
        0.5*fill*vec3f(0.723055,0.791298,1.)+0.65*rim;
    let light=daylight*(diffuse_lights/3.14159265);
    let exterior=color.rgb*brightness*normal.a;
    // effectiveSpecMode() selects B. Sun follows building4DeferredPS:
    // normalized Blinn-Phong with Schlick, plus independent glass reflection.
    let spec=shader.b*2.;
    let alpha=color.a*brightness;
    let exponent=alpha*alpha*alpha*2048.+1.;
    let half_dir=normalize(sun-eye+mapped*1e-7);
    let shine=pow(saturate(dot(mapped,half_dir)),exponent)*((exponent+2.)/8.);
    let reflectance=surface.a*brightness;
    let schlick=mix(reflectance,1.,exp2(-8.656170*saturate(dot(sun,half_dir))));
    let direct=shine*schlick*sun_mod*camera.sunlight.rgb;
    var bent=eye;
    bent.z+=2.*saturate(-bent.z)*(1.-saturate(mapped.z));
    let gloss=saturate(alpha*spec);
    let reflected=normalize(mix(mapped,reflect(normalize(bent),mapped),gloss*0.75));
    let specular=spec*(direct+sky_radiance(reflected)*(surface.g*brightness*0.3));
    var diffuse=exterior;
    let power=camera.sunlight.w;
    var emission=exterior*surface.r*brightness*power;
    if textureDimensions(rooms).x>1u && shader.a<0.999 && origin.z>0. {
        let uv=v.uv.xy*base.xy*padding.zw;
        let scale=padding.zw*origin.z;
        let room_grad=mat2x2f(base_grad[0]*scale,base_grad[1]*scale);
        // D3DCOLOR.b is a UNORM8 seed. Remove perspective interpolation
        // round-off before nested FastNoise amplifies it into salt-and-pepper.
        let seed=round(v.material.y*255.)/255.;
        let room=interior((eye*frame)*padding.zwz,uv,v.object_origin,seed,origin.zw,room_grad);
        diffuse=mix(room.rgb,exterior,shader.a);
        // Interior light is additive after ambient dimming. A blackout keeps
        // room geometry and glass intact and removes only powered emission.
        let glow=room.rgb*(room.a*16.*power*(1.-shader.a));
        let shoulder=select(glow,2.-1./max(glow,vec3f(1.)),glow>vec3f(1.));
        emission=shoulder+emission*shader.a;
    }
    let local=asset_incident(v.model,mapped,camera.preview.x);
    return vec4f((light+local)*diffuse+emission+specular,1.);
}

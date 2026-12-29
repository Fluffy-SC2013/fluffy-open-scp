// Same eye offset as view.wgsl and gpu.rs (params[116..120]).
struct View { vp:mat4x4f, parameters:array<vec4f,25>, eye:vec4f };
@group(0) @binding(0) var<uniform> view:View;

struct Pixel {
    @builtin(position) pos:vec4f,
    @location(0) color:vec3f,
}
@vertex fn guide(@location(0) p:vec3f,@location(1) color:vec3f)->Pixel{
    return Pixel(view.vp*vec4f(p,1.),color);
}
// Per-instance marker axes are in scene units. The topology matches
// buildPathPoint (20x14 sphere) and buildMarkerCone (24-sided cylinder).
@vertex fn symbol(@builtin(vertex_index) i:u32, @location(0) p:vec4f,
                  @location(1) x:vec4f,@location(2) y:vec4f,@location(3) z:vec4f)->Pixel{
    let basis=mat3x3f(x.xyz,y.xyz,z.xyz);
    let color=vec3f(x.w,y.w,z.w);
    if p.w==3. {
        // lightMarkers.ts: the emitter is a 1 x length x 1 box along +Y.
        let face=i/6u;
        let k=i%6u;
        let axis=face/2u;
        let face_point=vec3f(f32(face%2u),select(0.,1.,k==1u||k==2u||k==4u),
                             select(0.,1.,k==2u||k>=4u));
        let q=select(select(face_point,face_point.zxy,axis==1u),face_point.yzx,axis==2u);
        return Pixel(view.vp*vec4f(p.xyz+basis*(q-vec3f(0.5,0.,0.5)),1.),color);
    }
    let sphere=p.w>0.;
    let column=select(24u,select(20u,16u,p.w==2.),sphere);
    let section=i/6u;
    let k=i%6u;
    let axis=f32(section%column+u32(k==1u||k==2u||k==4u));
    let upper=k==2u||k>=4u;
    let a=axis*6.2831853/f32(column);
    let ring=vec2f(cos(a),sin(a));
    var local=vec3f(ring*select(0.001,1.,upper),select(0.,2.5,upper));
    var normal=vec3f(ring,-0.4);
    if sphere {
        let v=f32(section/column+u32(upper))/select(14.,12.,p.w==2.);
        let lat=(v-0.5)*3.14159265;
        local=vec3f(cos(lat)*ring,sin(lat));
        normal=local;
    }
    let n=normalize(basis*normal+vec3f(0.,0.,1e-9));
    let lit=0.36+0.64*max(0.,dot(n,normalize(vec3f(-0.48,0.32,0.82))));
    return Pixel(view.vp*vec4f(p.xyz+basis*local,1.),select(color*lit,color,p.w==2.));
}
@fragment fn decal(input:Pixel,@builtin(front_facing) front:bool)->@location(0) vec4f{
    return select(vec4f(input.color,0.4),vec4f(1.,1.,1.,0.06),front);
}
@fragment fn paint(input:Pixel)->@location(0) vec4f{
    return vec4f(input.color,1.);
}

// lightVolume.ts: integrate falloff on the segment inside a truncated
// local +Y cone. Transform the ray, not its length, into authored metres.
struct BeamPixel {
    @builtin(position) pos:vec4f,
    @location(0) local:vec3f,
    @location(1) @interpolate(flat) eye:vec3f,
    @location(2) @interpolate(flat) color:vec3f,
    @location(3) @interpolate(flat) params:vec3f,
}
@vertex fn beam(@builtin(vertex_index) i:u32, @location(0) p:vec4f,
                @location(1) x:vec4f,@location(2) y:vec4f,@location(3) z:vec4f,
                @location(4) opts:vec4f)->BeamPixel{
    let angle=f32(i/3u+u32(i%3u==2u))*6.2831853/select(24.,32.,opts.y>0.);
    let local=select(vec3f(cos(angle)*opts.x,p.w,sin(angle)*opts.x),vec3f(0.),i%3u==0u);
    let world=p.xyz+mat3x3f(x.xyz,y.xyz,z.xyz)*local;
    let cof=mat3x3f(cross(y.xyz,z.xyz),cross(z.xyz,x.xyz),cross(x.xyz,y.xyz));
    let det=dot(cof[0],x.xyz);
    let ray=(view.eye.xyz-view.eye.w*p.xyz)*cof/select(det,1.,det==0.);
    return BeamPixel(view.vp*vec4f(world,1.),local,ray,vec3f(x.w,y.w,z.w),vec3f(p.w,opts.xy));
}
@fragment fn volume(v:BeamPixel)->@location(0) vec4f{
    if v.params.z==0. { return vec4f(v.color*0.16,0.16); }
    let height=v.params.x;
    let radius=v.params.y;
    let delta=v.eye-v.local*view.eye.w;
    let dir=normalize(delta);
    let slope2=radius*radius/(height*height);
    // Trace from the back shell toward the eye. Using the interpolated
    // surface point as the origin avoids subtracting distant roots.
    let a=dot(dir.xz,dir.xz)-slope2*dir.y*dir.y;
    let b=dot(v.local.xz,dir.xz)-slope2*v.local.y*dir.y;
    if b>=0. {discard;}
    let c=dot(v.local.xz,v.local.xz)-slope2*v.local.y*v.local.y;
    var span=select(1e20,length(delta),view.eye.w>0.);
    if a>1e-7 { span=min(span,(-b+sqrt(max(0.,b*b-a*c)))/a); }
    if dir.y>1e-7 {span=min(span,(height-v.local.y)/dir.y);}
    if dir.y< -1e-7 {span=min(span,-v.local.y/dir.y);}
    if span<=0. {discard;}
    var atten=0.;
    let far2=radius*radius+height*height;
    for(var j=0;j<6;j++){
        let point=v.local+dir*(span*(f32(j)+0.5)/6.);
        atten+=clamp(1.-dot(point,point)/far2,0.,1.);
    }
    let power=clamp(sqrt(span)*v.params.z*atten/6.,0.,1.);
    if power<=0.001 {discard;}
    return vec4f(v.color*power,0.);
}

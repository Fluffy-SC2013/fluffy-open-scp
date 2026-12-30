// RW4 shader-def 38869BDA. The normal is DXT5nm (A/G), not the
// building's RGB normal. The car paint palette and cabin are sRGB.
@group(1) @binding(2) var vehicle_normal: texture_2d<f32>;
@group(1) @binding(3) var vehicle_specular: texture_2d<f32>;
@group(1) @binding(4) var vehicle_control: texture_2d<f32>;
@group(1) @binding(5) var vehicle_cabin: texture_2d<f32>;
@group(1) @binding(6) var vehicle_palette: texture_2d<f32>;

fn vehicle_surface(v:Vary,n:vec3f,xy:vec2f)->vec3f {
    // Derive a cotangent frame from the actual D3D UVs, including mirrored islands.
    let a=cross(dpdy(v.world),n);
    let b=cross(n,dpdx(v.world));
    let u=dpdx(v.uv);
    let w=dpdy(v.uv);
    let t=a*u.x+b*w.x;
    let s=a*u.y+b*w.y;
    let inv=inverseSqrt(max(1e-24,max(dot(t,t),dot(s,s))));
    return normalize(n*sqrt(max(1e-5,1.-dot(xy,xy)))+(t*xy.x+s*xy.y)*inv);
}

@fragment fn vehicle_pixel(v:Vary)->@location(0) vec4f {
    let diffuse=textureSample(diffuse_map,diffuse_sampler,v.uv);
    let control=textureSample(vehicle_control,diffuse_sampler,v.uv);
    let gloss=textureSample(vehicle_specular,diffuse_sampler,v.uv).r;
    let xy=textureSample(vehicle_normal,diffuse_sampler,v.uv).ag*2.-1.;
    let eye=normalize(c.eye.xyz-v.world*c.eye.w);
    let n=vehicle_surface(v,normalize(v.color+eye*1e-7),xy);
    let r=reflect(-eye,n);

    // Preserve the per-placement paint variant, but use the model's own strip
    // in place of the generic preview swatches when the resource is present.
    let variant=max(v.prop-1,0);
    let width=i32(textureDimensions(vehicle_palette).x);
    let swatch=textureLoad(vehicle_palette,vec2i(variant%width,0),0);
    let paint=select(paint_strip[variant],swatch.rgb,swatch.a>0.);
    let body=mix(paint,diffuse.rgb,diffuse.a);
    // On CA265D8B slot 0 alpha is zero on *both* glass and sheet metal.
    // Slot 3 blue marks the body, including at the minified window edges.
    let cabin=textureSample(vehicle_cabin,diffuse_sampler,r.xy*0.5+0.5).rgb;
    let glass=1.-control.b;
    let color=mix(body,diffuse.rgb+cabin,glass);

    // Match the Lot's linear directional/ambient lighting and exposure. The
    // previous camera-aligned studio key clipped even the midtone swatches.
    let key=vec3f(c.sun.x,-c.sun.z,c.sun.y);
    let light=vec3f(0.38)
        +max(0.,dot(n,key))*c.sunlight.rgb*2.2*scene_shadow(v.world)
        +max(0.,dot(n,normalize(vec3f(-1.,0.8,0.4))))*lot_linear(vec3f(221.,230.,255.)/255.)*0.5
        +max(0.,dot(n,normalize(vec3f(0.4,1.,-0.6))))*0.65;
    let incident=light*(mix(0.22,1.,c.sun.w)/3.14159265)
        +asset_incident(v.world*c.dims.w,n,c.preview.x);
    let sky=mix(c.horizon.rgb,c.zenith.rgb,pow(max(0.,r.z),0.45));
    let env=mix(c.ground.rgb,sky,smoothstep(-0.15,0.05,r.z));
    let fresnel=0.04+0.96*pow(1.-clamp(dot(n,eye),0.,1.),5.);
    let linear=color*incident+env*fresnel*gloss;
    let x=max(linear*1.12-0.004,vec3f(0.));
    return vec4f(pow(x*(6.2*x+0.5)/(x*(6.2*x+1.7)+0.06),vec3f(2.2)),1.);
}

struct View { vp:mat4x4f };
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
    let sphere=p.w>0.;
    let column=select(24u,20u,sphere);
    let section=i/6u;
    let k=i%6u;
    let axis=f32(section%column+u32(k==1u||k==2u||k==4u));
    let upper=k==2u||k>=4u;
    let a=axis*6.2831853/f32(column);
    let ring=vec2f(cos(a),sin(a));
    var local=vec3f(ring*select(0.001,1.,upper),select(0.,2.5,upper));
    var normal=vec3f(ring,-0.4);
    if sphere {
        let v=f32(section/column+u32(upper))/14.;
        let lat=(v-0.5)*3.14159265;
        local=vec3f(cos(lat)*ring,sin(lat));
        normal=local;
    }
    let basis=mat3x3f(x.xyz,y.xyz,z.xyz);
    let n=normalize(basis*normal+vec3f(0.,0.,1e-9));
    let lit=0.36+0.64*max(0.,dot(n,normalize(vec3f(-0.48,0.32,0.82))));
    return Pixel(view.vp*vec4f(p.xyz+basis*local,1.),vec3f(x.w,y.w,z.w)*lit);
}
@fragment fn decal(input:Pixel,@builtin(front_facing) front:bool)->@location(0) vec4f{
    return select(vec4f(input.color,0.4),vec4f(1.,1.,1.,0.06),front);
}
@fragment fn paint(input:Pixel)->@location(0) vec4f{
    return vec4f(input.color,1.);
}

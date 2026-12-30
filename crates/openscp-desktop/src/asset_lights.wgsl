// overlays.ts buildRealLightUnit + lineLightPass.ts. Positions, lengths
// and radii are in authored metres. All receiver colors are linear RGB.
@group(0) @binding(7) var<storage,read> light_grid:array<vec4f>;

fn asset_incident(world:vec3f,n:vec3f,enabled:f32)->vec3f {
    if enabled<0.5 {return vec3f(0.);}
    let grid=light_grid[0];
    if grid.x<1. {return vec3f(0.);}
    let cell=vec2u(clamp(world.xy*grid.y+0.5*grid.x,vec2f(0.),vec2f(grid.x-1.)));
    let bin=light_grid[1u+cell.y*u32(grid.x)+cell.x];
    var light=vec3f(0.);
    for(var j=0u;j<u32(bin.y);j++){
        let base=u32(light_grid[u32(bin.x)+j/4u][j%4u]);
        let origin=light_grid[base];
        let axis=light_grid[base+1u];
        let rgb=light_grid[base+2u];
        let rel=world-origin.xyz;
        var toward=-rel;
        var attenuation=0.;
        if rgb.w==2. {
            let axial=dot(rel,axis.xyz);
            if axial<=0. || axial>=axis.w {continue;}
            toward=axis.xyz*axial-rel;
            let r2=dot(toward,toward);
            if r2>=origin.w || r2<=1e-12 {continue;}
            let radii=light_grid[base+3u];
            let radial=saturate((radii.x-r2)/max(radii.x-radii.y,1e-6));
            let half_len=axis.w*0.5;
            let cap=saturate((half_len-abs(half_len-axial))/(half_len*0.35));
            attenuation=radial*radial*cap*sqrt(cap);
            toward*=inverseSqrt(r2);
        } else {
            let d2=dot(rel,rel);
            if d2>=origin.w || d2<=1e-12 {continue;}
            // Three cutoffDistance with decay=0: no second inverse square
            // multiplier on the source's already-normalized diffuse value.
            let ratio=d2/origin.w;
            let window=1.-ratio*ratio;
            attenuation=window*window;
            toward*=inverseSqrt(d2);
            if rgb.w==1. {
                let cone=light_grid[base+3u];
                let ray=dot(-toward,axis.xyz);
                attenuation*=smoothstep(cone.x,max(cone.y,cone.x+1e-6),ray);
            }
        }
        light+=rgb.xyz*(attenuation*max(0.,dot(n,toward)));
    }
    return light/3.14159265;
}

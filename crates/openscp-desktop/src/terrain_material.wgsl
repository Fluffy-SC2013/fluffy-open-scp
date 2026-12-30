// terrain-material.ts. Decode using the source-resolution field at all LODs.
// The triplanar texture weights use the game Z-up normal.
fn hash_at(p:vec2f)->f32 {
    return fract(sin(dot(p,vec2f(127.1,311.7)))*43758.5453);
}
fn noise_at(p:vec2f)->f32 {
    let i=floor(p);
    let t=fract(p);
    let f=t*t*(vec2f(3.)-2.*t);
    return mix(mix(hash_at(i),hash_at(i+vec2f(1.,0.)),f.x),
               mix(hash_at(i+vec2f(0.,1.)),hash_at(i+vec2f(1.,1.)),f.x),f.y);
}
fn terrain_material(p:vec3f,n:vec3f,eco:vec3f,water:f32,gain:f32,forest:vec4f)->vec3f{
    let up=clamp(n.z,0.,1.);
    let flatness=pow(up,16.);
    let above=p.z-water;
    let beach=noise_at(p.xy/30.)*2.75-.3875;
    let patchy=(noise_at(p.xy/96.)-.5)*.16;
    let moist=sqrt(max(0.,eco.r*eco.b));
    let amountGrass=sign(moist)*clamp(moist+patchy,0.,1.)*flatness*clamp(above-1.-beach,0.,1.);
    let uv=(p.xy+vec2f(16384.))/64.;
    let soil=mix(textureSample(dirtMap,wrap,uv).rgb,textureSample(grassMap,wrap,uv).rgb,amountGrass);
    let sandy=mix(soil,textureSample(sandMap,wrap,uv).rgb,clamp(.3+beach-above,0.,1.));
    let dry=sandy*(1.-clamp(-1.+beach-above,0.,1.)/1.8);
    let cliffX=textureSample(cliffMap,wrap,(p.yz+vec2f(16384.))/128.).rgb;
    let cliffY=textureSample(cliffMap,wrap,(p.xz+vec2f(16384.))/128.).rgb;
    let weights=max(abs(n)-vec3f(.15),vec3f(0.));
    var rgb=(dry*weights.z+cliffX*weights.x+cliffY*weights.y)/max(dot(weights,vec3f(1.)),.0001);
    let crowns=smoothstep(.40,.72,noise_at(p.xy/23.));
    let trees=eco.g*crowns*flatness*smoothstep(2.,8.,above);
    rgb=mix(rgb*gain,forest.rgb,trees*forest.w);
    rgb*=.95+noise_at(p.xy/8.)*.10;
    return rgb;
}
fn terrain_light(rgb:vec3f,n:vec3f)->vec3f{
    let sun=max(0.,dot(n,normalize(vec3f(9.,8.,22.))));
    let hemi=mix(vec3f(.03,.021,.012),vec3f(.337,.479,.687),.5+.5*n.z);
    return rgb*((vec3f(.62+1.35*sun)+.5*hemi)/3.14159265);
}

// map-vegetation.ts uses one 32 m lattice for both map views.
fn tree_random(cell:vec2i, salt:u32)->f32 {
    var seed=bitcast<u32>(cell.x)*374761393u ^ bitcast<u32>(cell.y)*668265263u ^ salt;
    seed=(seed ^ (seed >> 13u))*1274126177u;
    return f32(seed ^ (seed >> 16u))/4294967296.;
}
struct Crown { point:vec3f, normal:vec3f };
fn distant_crown(i:u32)->Crown{
    let angle=(f32(i/3u)+select(0.,1.,i%3u==1u))*1.5707963;
    let axis=vec2f(cos(angle),sin(angle));
    let pt=select(vec3f(axis*6.,2.),vec3f(0.,0.,19.),i%3u==2u);
    return Crown(pt,vec3f(axis,.6));
}
fn crown_color(n:vec3f, tint:vec3f)->vec3f {
    return tint*(.75+.36*dot(n,normalize(vec3f(.5,.6,1.))));
}

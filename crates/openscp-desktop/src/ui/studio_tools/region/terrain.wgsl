// Coordinates stay in game meters (X,Y horizontal, Z elevation).
struct Params {
    matrix: mat4x4f,
    eye: vec4f,          // world eye, height bias
    map: vec4f,          // world origin, span and water elevation
    flags: vec4f,        // selected resource, opacity, tile count, vegetation
    color: vec4f,        // resource color and biome gain
    water: vec4f,        // time, power, scale, height divisor
    forest: vec4f,
};
@group(0) @binding(0) var<uniform> u: Params;
@group(0) @binding(1) var sampleClamp: sampler;
@group(0) @binding(2) var wrap: sampler;
@group(0) @binding(3) var elevation: texture_2d<f32>;
@group(0) @binding(4) var ground: texture_2d<f32>;
@group(0) @binding(5) var state: texture_2d_array<f32>;
@group(0) @binding(6) var dirtMap: texture_2d<f32>;
@group(0) @binding(7) var grassMap: texture_2d<f32>;
@group(0) @binding(8) var cliffMap: texture_2d<f32>;
@group(0) @binding(9) var sandMap: texture_2d<f32>;
@group(0) @binding(10) var foamMap: texture_2d<f32>;
@group(1) @binding(0) var diffuse: texture_2d<f32>;

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) p: vec3f,
    @location(1) uv: vec2f,
    @location(2) normal: vec3f,
};
fn position(p:vec3f, uv:vec2f, normal:vec3f)->Out{
    return Out(u.matrix * vec4f(p,1.),p,uv,normal);
}
fn sample_uv(uv:vec2f)->vec2f{
    return uv + vec2f(0.5) / vec2f(textureDimensions(elevation));
}
fn height(uv:vec2f)->f32{
    let rg=textureSampleLevel(elevation,sampleClamp,sample_uv(uv),0.).rg;
    return dot(rg,vec2f(65280.,255.))/u.water.w+u.eye.w;
}
fn fog(p:vec3f,c:vec3f)->vec4f{
    return vec4f(mix(c, vec3f(.003347,.004777,.008568),smoothstep(42000.,90000.,distance(p,u.eye.xyz))),1.);
}
fn tile_uv(cell:vec2u,tile:u32)->vec2f{
    let n=u32(u.flags.z);
    return (vec2f(f32(tile%n),f32(tile/n))+vec2f(cell)/256.)/f32(n);
}
fn stitch_coord(i:u32, neighbours:u32, side:u32)->u32{
    let level=(neighbours>>(side*2u))&3u;
    let stride=1u<<(level*2u);
    return ((i+stride/2u)/stride)*stride;
}
@vertex fn terrain(@builtin(vertex_index) vertexId:u32,@builtin(instance_index) tile:u32)->Out{
    let index=vertexId&131071u;
    let neighbours=vertexId>>17u;
    var cell=vec2u(index%257u,index/257u);
    if neighbours!=0u {
        if cell.y==0u {cell.x=stitch_coord(cell.x,neighbours,0u);}
        else if cell.x==256u {cell.y=stitch_coord(cell.y,neighbours,1u);}
        else if cell.y==256u {cell.x=stitch_coord(cell.x,neighbours,2u);}
        else if cell.x==0u {cell.y=stitch_coord(cell.y,neighbours,3u);}
    }
    let uv=tile_uv(cell,tile);
    return position(vec3f(u.map.xy+uv*u.map.z,height(uv)),uv,vec3f(0.,0.,1.));
}
@vertex fn edge(@builtin(vertex_index) i:u32,@builtin(instance_index) instance:u32)->Out{
    let count=u32(u.flags.z)*u32(u.flags.z);
    let side=instance/count;
    let upper=(i%2u)==0u;
    let uv=tile_uv(cut_cell(side,i/2u,256u),instance%count);
    let h=cut_height(height(uv),u.eye.w,u.map.w,upper);
    return position(vec3f(u.map.xy+uv*u.map.z,h),uv,cut_color(side,upper));
}
@fragment fn cut_face(v:Out)->@location(0) vec4f{
    return fog(v.p,v.normal);
}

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
@fragment fn land(v:Out)->@location(0) vec4f{
    let texel=1./f32(textureDimensions(elevation).x);
    let dx=vec2f(texel,0.);
    let n=normalize(vec3f(height(v.uv-dx)-height(v.uv+dx),
        height(v.uv-dx.yx)-height(v.uv+dx.yx), 2.*u.map.z*texel));
    let eco=textureSampleLevel(ground,sampleClamp,sample_uv(v.uv),0.).rgb;
    let up=clamp(n.z,0.,1.);
    let flatness=pow(up,16.);
    let above=v.p.z-u.map.w;
    let beach=noise_at(v.p.xy/30.)*2.75-.3875;
    let patchy=(noise_at(v.p.xy/96.)-.5)*.16;
    let moist=sqrt(max(0.,eco.r*eco.b));
    let amountGrass=sign(moist)*clamp(moist+patchy,0.,1.)*flatness*clamp(above-1.-beach,0.,1.);
    let uv=(v.p.xy+vec2f(16384.))/64.;
    let soil=mix(textureSample(dirtMap,wrap,uv).rgb,textureSample(grassMap,wrap,uv).rgb,amountGrass);
    let sandy=mix(soil,textureSample(sandMap,wrap,uv).rgb,clamp(.3+beach-above,0.,1.));
    let dry=sandy*(1.-clamp(-1.+beach-above,0.,1.)/1.8);
    let cliffX=textureSample(cliffMap,wrap,(v.p.yz+vec2f(16384.))/128.).rgb;
    let cliffY=textureSample(cliffMap,wrap,(v.p.xz+vec2f(16384.))/128.).rgb;
    let weights=max(abs(n)-vec3f(.15),vec3f(0.));
    var rgb=(dry*weights.z+cliffX*weights.x+cliffY*weights.y)/max(dot(weights,vec3f(1.)),.0001);
    let crowns=smoothstep(.40,.72,noise_at(v.p.xy/23.));
    let trees=eco.g*crowns*flatness*smoothstep(2.,8.,above);
    rgb=mix(rgb*u.color.w,u.forest.rgb,trees*u.forest.w);
    rgb*=.95+noise_at(v.p.xy/8.)*.10;
    if u.flags.x>=0.{
        let layer=i32(u.flags.x);
        let size=vec2i(textureDimensions(state));
        let cell=clamp(vec2i(sample_uv(v.uv)*vec2f(size)),vec2i(0),size-vec2i(1));
        let city=textureLoad(state,cell,layer,0).rg;
        var amount=0.;
        if layer==1 {amount=eco.b;}
        if layer==0 {amount=eco.r;}
        if layer==3 {amount=eco.g;}
        amount=mix(amount,city.x,city.y);
        let band=floor(clamp(amount,0.,.999)*4.)/3.;
        let heat=mix(vec3f(.85),u.color.xyz,.25+band*.75);
        rgb=mix(rgb,heat,u.flags.y*smoothstep(0.,.035,amount));
    }
    let sun=max(0.,dot(n,normalize(vec3f(9.,8.,22.))));
    let hemi=mix(vec3f(.03,.021,.012),vec3f(.337,.479,.687),.5+.5*n.z);
    return fog(v.p,rgb*((vec3f(.62+1.35*sun)+.5*hemi)/3.14159265));
}
@vertex fn lake(@builtin(vertex_index) i:u32)->Out{
    let uv=array<vec2f,6>(vec2f(0.,0.),vec2f(1.,0.),vec2f(1.,1.),vec2f(0.,0.),vec2f(1.,1.),vec2f(0.,1.))[i];
    return position(vec3f(u.map.xy+uv*u.map.z,u.map.w),uv,vec3f(0.,0.,1.));
}

// map-water.ts periodic wave field and terrain-clipped, antialiased shoreline.
fn ripple(uv:vec2f)->vec2f{
    let t=uv*6.2831853;
    let uv3=cos(3.*t.x+2.*t.y)*.32+cos(7.*t.x-5.*t.y)*.13;
    let uv2=cos(2.*t.x-3.*t.y)*.30+cos(5.*t.x+7.*t.y)*.12;
    return vec2f(uv3,uv2)*.5;
}
@fragment fn waves(v:Out)->@location(0) vec4f{
    let depth=u.map.w-height(v.uv);
    let shoreline=max(1.5,fwidth(depth));
    let p=v.p.xy/150.;
    let dt=u.water.x;
    let wave=(ripple(p+dt*vec2f(.0024,.0014))+ripple(p*1.73+dt*vec2f(-.0016,.0018)))*.55;
    let waveLOD=1.-smoothstep(.02,.3,length(fwidth(p)));
    let n=normalize(vec3f(wave*waveLOD,1.));
    let dir=normalize(u.eye.xyz-v.p);
    let nv=max(dot(n,dir),0.);
    let fresnel=clamp(.925-sqrt(sqrt(nv*nv*5.)),.01,1.);
    let sky=vec3f(.34,.48,.62);
    let refraction=mix(vec3f(.055,.22,.20),vec3f(.012,.063,.115),1.-exp(-max(depth,0.)/24.));
    var color=mix(refraction,sky,fresnel);
    let sun=reflect(-normalize(vec3f(.4,.3,.85)),n);
    let specular=pow(max(dot(sun,dir),.00001),u.water.y)*u.water.z;
    let beach=textureSample(foamMap,wrap,v.p.xy/48.+vec2f(dt*.0004));
    var foam=clamp((3.5-max(0.,depth-1.))/7.75,0.,1.)*beach.a;
    foam*=foam;
    color+=vec3f(.8,.75,.6)*specular*(1.-clamp(foam*2.5,0.,1.));
    foam*=1.-smoothstep(2000.,10000.,1./v.clip.w);
    color=mix(color,beach.rgb*mix(vec3f(1.),sky,.7),foam);
    return vec4f(color,smoothstep(0.,shoreline,depth)*.94);
}
struct Asset {
    @location(0) point: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) placement: vec4f,
};
@vertex fn model(v:Asset)->Out{
    // Authored road geometry is already in world space. Tree assets use
    // map-native-assets.ts's local X quarter-turn followed by cellRandom(gx,gy,8).
    if all(v.placement.xyz == vec3f(0.)) {
        return position(v.point, v.uv, v.normal);
    }
    let cell=vec2i(floor(v.placement.xy / 32.));
    var seed=bitcast<u32>(cell.x)*374761393u ^ bitcast<u32>(cell.y)*668265263u ^ 8u;
    seed=(seed ^ (seed >> 13u))*1274126177u;
    let angle=f32(seed ^ (seed >> 16u))*(6.283185307179586/4294967296.);
    let rot=mat2x2f(cos(angle),-sin(angle),-sin(angle),-cos(angle));
    let p=vec3f(rot*v.point.xy,v.point.z)*v.placement.w+v.placement.xyz;
    return position(p,v.uv,vec3f(rot*v.normal.xy,v.normal.z));
}
@fragment fn texture_color(v:Out)->@location(0) vec4f{
    let col=textureSample(diffuse,wrap,v.uv);
    if col.a<.5 {discard;}
    let n=normalize(v.normal+vec3f(0.,0.,.001));
    return fog(v.p,col.rgb*(.51+.62*max(0.,dot(n,normalize(vec3f(9.,8.,22.))))));
}
// Low-poly distant canopy at the same positions as the near native meshes.
@vertex fn canopy(@builtin(vertex_index) i:u32,@location(3) instance:vec4f)->Out{
    let angle=(f32(i/3u)+select(0.,1.,i%3u==1u))*1.5707963;
    let axis=vec2f(cos(angle),sin(angle));
    let pt=select(vec3f(axis*6.,2.),vec3f(0.,0.,19.),i%3u==2u);
    let p=pt*instance.w+instance.xyz;
    return position(p,vec2f(0.),vec3f(axis,.6));
}
@fragment fn leaves(v:Out)->@location(0) vec4f{
    let t=dot(v.normal,normalize(vec3f(.5,.6,1.)));
    return fog(v.p,u.forest.rgb*(.75+.36*t));
}

// Coordinates stay in game meters (X,Y horizontal, Z elevation).
struct Params {
    matrix: mat4x4f,
    eye: vec4f,          // world eye, height bias
    map: vec4f,          // world origin, span and water elevation
    flags: vec4f,        // selected resource, opacity, tile count, vegetation
    color: vec4f,        // resource color and biome gain
    water: vec4f,        // time, power, scale, height divisor
    forest: vec4f,
    brush: vec4f,
};
@group(0) @binding(0) var<uniform> u: Params;
@group(0) @binding(1) var sampleClamp: sampler;
@group(0) @binding(2) var wrap: sampler;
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

fn brush_ring(uv:vec2f)->bool{
    let p=uv*vec2f(textureDimensions(elevation));
    return u.brush.z>0. && abs(distance(p,u.brush.xy)-u.brush.z)<u.brush.w;
}
@fragment fn land(v:Out)->@location(0) vec4f{
    let texel=1./f32(textureDimensions(elevation).x);
    let dx=vec2f(texel,0.);
    let n=normalize(vec3f(height(v.uv-dx)-height(v.uv+dx),
        height(v.uv-dx.yx)-height(v.uv+dx.yx), 2.*u.map.z*texel));
    let eco=ecology(v.uv);
    var rgb=terrain_material(v.p,n,eco,u.map.w,u.color.w,u.forest);
    if u.flags.x>=0.{
        let amount=resource_amount(v.uv,eco);
        let band=floor(clamp(amount,0.,.999)*4.)/3.;
        let heat=mix(vec3f(.85),u.color.xyz,.25+band*.75);
        rgb=mix(rgb,heat,u.flags.y*smoothstep(0.,.035,amount));
    }
    if brush_ring(v.uv) {return vec4f(1.,.85,.4,1.);}
    return fog(v.p,terrain_light(rgb,n));
}
@vertex fn lake(@builtin(vertex_index) i:u32,@builtin(instance_index) instance:u32)->Out{
    let layer=instance%2u;
    let corner=array<vec2u,6>(vec2u(0,0),vec2u(1,0),vec2u(1,1),vec2u(0,0),vec2u(1,1),vec2u(0,1))[i];
    let uv=tile_uv(corner*256u,instance/2u);
    return position(vec3f(u.map.xy+uv*u.map.z,u.map.w-select(0.,6.,layer==0u)),uv,vec3f(0.,0.,f32(layer)));
}

@fragment fn waves(v:Out)->@location(0) vec4f{
    let grid=map_bed_grid(v.uv,u.map.z);
    if v.normal.z<.5 {return grid;}
    let col=water_color(v.p.xy,u.map.w-height(v.uv),u.eye.xyz-v.p,1./v.clip.w,u.water.xyz);
    if brush_ring(v.uv) {return vec4f(1.,.85,.4,col.a);}
    return col;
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
        var road=position(v.point, v.uv, v.normal);
        // Live projects use the ungraded height field. A 12 cm ribbon lift
        // can round back to the terrain depth at regional camera distances.
        // Bias only these surfaces by four 24-bit depth units.
        if LIVE_TERRAIN {road.clip.z-=road.clip.w*(4./16777216.);}
        return road;
    }
    let cell=vec2i(floor(v.placement.xy / 32.));
    let angle=tree_random(cell,8u)*6.283185307179586;
    let rot=mat2x2f(cos(angle),-sin(angle),-sin(angle),-cos(angle));
    let p=vec3f(rot*v.point.xy,v.point.z)*v.placement.w+v.placement.xyz;
    return position(p,v.uv,vec3f(rot*v.normal.xy,v.normal.z));
}
@fragment fn texture_color(v:Out)->@location(0) vec4f{
    let col=textureSample(diffuse,wrap,v.uv);
    if col.a<.5 {discard;}
    let n=normalize(v.normal+vec3f(0.,0.,.001));
    // MapViewer3D.vue:737–741 (linear RGB, Lambert diffuse / pi).
    let sky=vec3f(.337164,.479320,.686685);
    let soil=vec3f(.029557,.021219,.011612);
    let hemi=mix(soil,sky,n.z*.5+.5)*.5;
    let direct=1.35*max(0.,dot(n,normalize(vec3f(9.,8.,22.))));
    return fog(v.p,col.rgb*(vec3f(.62+direct)+hemi)*.318309886);
}
// Low-poly distant canopy at the same positions as the near native meshes.
@vertex fn canopy(@builtin(vertex_index) i:u32,@location(3) instance:vec4f)->Out{
    let crown=distant_crown(i);
    let p=crown.point*instance.w+instance.xyz;
    return position(p,vec2f(0.),crown.normal);
}
@fragment fn leaves(v:Out)->@location(0) vec4f{
    return fog(v.p,crown_color(v.normal,u.forest.rgb));
}

// map-native-assets.ts::nativeTreeAssets (orthographic tree, linear RGBA8).
@vertex fn tree_bake(v:Asset)->Out{
    let xy=vec2f((v.point.x+v.point.y)*.707106781,v.point.z);
    let pos=(xy-v.placement.xy)*v.placement.zw;
    let depth=(141.421356-(v.point.x-v.point.y)*.707106781-.1)/999.9;
    return Out(vec4f(pos,depth,1.),v.point,v.uv,vec3f(v.normal.x,v.normal.z,-v.normal.y));
}
@fragment fn tree_light(v:Out,@builtin(front_facing) front:bool)->@location(0) vec4f{
    let col=textureSample(diffuse,wrap,v.uv);
    if col.a<.5 {discard;}
    let normal=normalize(v.normal)*select(-1.,1.,front);
    let light=1.2+1.3*max(0.,dot(normal,normalize(vec3f(1.,2.,1.))));
    return vec4f(col.rgb*(light*.318309886),1.);
}
@vertex fn billboard(v:Asset)->Out{
    let m=u.matrix;
    let scale=vec2f(length(vec3f(m[0].x,m[1].x,m[2].x)),length(vec3f(m[0].y,m[1].y,m[2].y)));
    var result=position(v.placement.xyz,v.uv,v.normal);
    result.clip+=vec4f(v.point.xy*scale*v.placement.w,0.,0.);
    return result;
}
@fragment fn tree_atlas(v:Out)->@location(0) vec4f{
    let col=textureSample(diffuse,sampleClamp,v.uv);
    if col.a<.35 {discard;}
    return fog(v.p,col.rgb);
}

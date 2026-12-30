// Same biome textures and lighting as region preview. Height changes and
// resource stamps are sampled from the live GPU textures on every frame.
@group(1) @binding(2) var dirtMap:texture_2d<f32>;
@group(1) @binding(3) var grassMap:texture_2d<f32>;
@group(1) @binding(4) var cliffMap:texture_2d<f32>;
@group(1) @binding(5) var sandMap:texture_2d<f32>;
@group(1) @binding(6) var wrap:sampler;
struct Biome { forest:vec4f,gain:vec4f };
@group(1) @binding(7) var<uniform> biome:Biome;
@fragment fn authored_land(v:Vary)->@location(0) vec4f{
    let pt=v.uv*c.dims.xy;
    let i=vec2i(pt);
    let dx=altitude(i+vec2i(1,0))-altitude(i-vec2i(1,0));
    let dy=altitude(i+vec2i(0,1))-altitude(i-vec2i(0,1));
    let n=normalize(vec3f(-dx,-dy,2.*c.dims.w/c.dims.x));
    let ed=vec2i(textureDimensions(ecology));
    let cell=clamp(vec2i(v.uv*vec2f(ed)),vec2i(0),ed-1);
    let fields=vec4f(textureLoad(ecology,cell,0))/255.;
    let eco=fields.rgb*vec3f(1.,c.lot[0].z,1.);
    let p=vec3f((v.uv-.5)*c.dims.w,altitude(i));
    let soil=terrain_material(p,n,eco,c.settings.z,biome.gain.x,biome.forest);
    var color=soil;
    if v.prop == -2 {return vec4f(v.color,1.);}
    if c.settings.w>0. {
        let amount=fields[u32(c.settings.w)-1u];
        let band=floor(clamp(amount,0.,.999)*4.)/3.;
        let heat=mix(vec3f(.85),c.lot[1].rgb,.25+band*.75);
        color=mix(color,heat,.8*smoothstep(0.,.035,amount));
    }
    color=terrain_light(color,n);
    if c.brush.z>0. && abs(distance(pt,c.brush.xy)-c.brush.z)<c.brush.w {color=vec3f(1.,.85,.4);}
    return vec4f(color,1.);
}

// One 12-vertex distant crown per 32 m lattice cell. Compute placement from
// live texture values, so painting, erosion, water and undo never invalidate
// or upload scene-wide CPU instance buffers.
struct TreeVertex { @builtin(position) clip:vec4f, @location(0) normal:vec3f };
@vertex fn live_canopy(@builtin(vertex_index) i:u32,@builtin(instance_index) instance:u32)->TreeVertex {
    let side=u32(c.dims.w/32.);
    let cell=vec2i(i32(instance%side),i32(instance/side))-i32(side/2u);
    let position=vec2f(cell)*32.+4.+vec2f(tree_random(cell,1u),tree_random(cell,2u))*24.;
    let uv=position/c.dims.w+.5;
    let coord=vec2i(uv*vec2f(textureDimensions(ecology)));
    let density=f32(textureLoad(ecology,coord,0).g)/255.;
    let hidden=TreeVertex(vec4f(2.,2.,2.,1.),vec3f(0.));
    if density<=0. || tree_random(cell,3u)>density {return hidden;}
    let grid=vec2i(uv*c.dims.xy);
    let height=altitude(grid)-c.settings.z;
    if height<3. {return hidden;}
    let dx=altitude(grid+vec2i(2,0))-altitude(grid-vec2i(2,0));
    let dy=altitude(grid+vec2i(0,2))-altitude(grid-vec2i(0,2));
    if length(vec2f(dx,dy))>32.*.65 {return hidden;}
    let crown=distant_crown(i);
    let world=vec3f(position,height)+crown.point*(.7+tree_random(cell,9u)*.5);
    return TreeVertex(c.vp*vec4f(world/c.dims.w,1.),crown.normal);
}
@fragment fn live_leaves(v:TreeVertex)->@location(0) vec4f{
    return vec4f(crown_color(v.normal,biome.forest.rgb),1.);
}

// Match MapViewer3D's horizontal water plane. Fetch the same four live height
// samples used by the terrain, so a stamp/undo moves the shore immediately.
@group(1) @binding(8) var foamMap:texture_2d<f32>;
struct LiveWater { @builtin(position) pos:vec4f, @location(0) uv:vec2f, @location(1) @interpolate(flat) layer:u32 };
@vertex fn live_lake(@builtin(vertex_index) i:u32,@builtin(instance_index) layer:u32)->LiveWater{
    let uv=vec2f(f32(i&1u),f32(i>>1u));
    return LiveWater(c.vp*vec4f(uv-.5,select(0.,-6./c.dims.w,layer==0u),1.),uv,layer);
}
@fragment fn live_waves(v:LiveWater)->@location(0) vec4f{
    let grid=map_bed_grid(v.uv,c.dims.w);
    if v.layer==0u {return grid;}
    let p=v.uv*c.dims.xy;
    let base=vec2i(floor(p));
    let f=fract(p);
    let ground_height=mix(
        mix(altitude(base),altitude(base+vec2i(1,0)),f.x),
        mix(altitude(base+vec2i(0,1)),altitude(base+vec2i(1,1)),f.x),f.y);
    let xy=(v.uv-.5)*c.dims.w;
    let eye=c.eye.xyz*c.dims.w-vec3f(xy,0.);
    let color=water_color(xy,c.settings.z-ground_height,eye,c.dims.w/v.pos.w,vec3f(c.lot[1].w,500.,11.));
    if c.brush.z>0. && abs(distance(p,c.brush.xy)-c.brush.z)<c.brush.w {return vec4f(1.,.85,.4,color.a);}
    return color;
}

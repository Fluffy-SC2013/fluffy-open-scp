// terrain-skirt.ts:createTerrainSkirtGeometry. The surface and the cut use
// identical lattice points but never share normals, texture or brush UVs.
fn cut_cell(side:u32, i:u32, n:u32)->vec2u {
    return array<vec2u,4>(vec2u(i,0u),vec2u(n,i),vec2u(n-i,n),vec2u(0u,n-i))[side];
}
fn cut_height(surface:f32, bias:f32, sea:f32, upper:bool)->f32 {
    return select(min(surface,min(bias,sea-60.)),surface,upper);
}
fn cut_color(side:u32, upper:bool)->vec3f {
    let normal=array<vec3f,4>(vec3f(0.,-1.,0.),vec3f(1.,0.,0.),
        vec3f(0.,1.,0.),vec3f(-1.,0.,0.))[side];
    // MeshLambertMaterial, linearized #897958 and #42454a. MapViewer3D.vue
    // uses a white directional sun, white ambient and a sky/ground hemisphere.
    let color=select(vec3f(.05448028,.05951124,.06847817),
                     vec3f(.25015828,.19120168,.09758735),upper);
    let sun=max(0.,dot(normal,normalize(vec3f(9.,8.,22.))));
    let hemi=(vec3f(.33716362,.47932018,.68668531)+vec3f(.02955683,.02121901,.01161225))*.5;
    return color*(vec3f(.62+1.35*sun)+.5*hemi)/3.14159265;
}

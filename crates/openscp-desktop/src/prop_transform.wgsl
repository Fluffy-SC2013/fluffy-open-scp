// Index zero is reserved for world-space meshes, markers and standalone views.
// For each prop the xyz columns hold its affine transform, in scene units.
@group(0) @binding(3) var<storage,read> placements: array<mat4x4f>;
struct Placed {
    pos: vec3f,
    normal: vec3f,
    tree: f32,
    paint: u32,
};
fn place(index:u32, pos:vec3f, normal:vec3f)->Placed {
    if index==0u { return Placed(pos,normal,0.,0u); }
    let m=placements[index];
    let x=m[0].xyz;
    let y=m[1].xyz;
    let z=m[2].xyz;
    // Cofactors transform the normal even for mirrored or non-uniform scale.
    let cofactor=mat3x3f(cross(y,z),cross(z,x),cross(x,y));
    let transformed=cofactor*normal*sign(dot(x,cofactor[0]));
    let n=select(normal,normalize(transformed),dot(transformed,transformed)>1e-24);
    return Placed(mat3x3f(x,y,z)*pos+m[3].xyz,n,m[0].w,u32(m[1].w));
}

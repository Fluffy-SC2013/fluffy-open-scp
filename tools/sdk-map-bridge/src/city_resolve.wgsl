// Input and output occupy separate pitched planes in the same GPU allocation.
struct Frame {
    width: u32, height: u32, pitch: u32, split: u32,
}
var<immediate> frame: Frame;
@group(0) @binding(0) var<storage,read_write> surface: array<u32>;

fn output_base() -> u32 {
    // D3D12 placed texture footprints start at a 512-byte boundary.
    return (frame.height*frame.pitch + 127u) & ~127u;
}

fn read_rgb(x: u32, y: u32) -> vec3<f32> {
    return unpack4x8unorm(surface[y * frame.pitch + x]).bgr;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// Pairwise flux across a subpixel highlight. Opposite taps exchange the
// same RGB amount, so a moving light does not leave history or dark trails.
fn flux(c: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let delta = n-c;
    let contrast = abs(luma(delta));
    let bright = max(c,n);
    let peak = max(bright.x,max(bright.y,bright.z));
    return delta * (smoothstep(0.65,0.95,peak)*smoothstep(0.18,0.60,contrast));
}

// Smooth small stair steps along diagonal edges. HUD and fallback frames
// retain the original response even for bright single-pixel text.
fn resolve(pixel: vec4<f32>, a: vec3<f32>, b: vec3<f32>, u: vec3<f32>, d: vec3<f32>) -> u32 {
    let c = pixel.bgr;
    let low = min(min(a,b),min(u,d));
    let high = max(max(a,b),max(u,d));
    let range = luma(high-low);
    let m = (a+b+u+d)*0.25;
    // The AA ramp is zero up to 0.10. Keep the final multiply outside
    // the branch so the driver can retain the original rounding of detail-aa.
    var diagonal = 0.0;
    if (range > 0.10) {
        let g = abs(vec2<f32>(luma(a-b), luma(u-d)));
        diagonal = min(g.x,g.y) / max(0.02,max(g.x,g.y));
    }
    let detail = (1.0-smoothstep(0.065,0.24,range))*0.32;
    let aa = smoothstep(0.10,0.31,range)*diagonal*0.55;
    var base = clamp(c + (c-m)*(detail-aa), min(low,c), max(high,c));
    // Below the peak threshold every pair has exactly zero flux. Test
    // all five colors together before computing the contrast and four taps.
    if (frame.split>=2u && any(max(c,high)>vec3<f32>(0.65)) &&
        max(luma(high-c),luma(c-low))>0.18) {
        // At full contrast a point keeps 3/4 of its center value. Filter
        // instead of sharpening this peak. Depth-rejected taps equal c.
        let delta = (flux(c,a)+flux(c,b)+flux(c,u)+flux(c,d))*0.0625;
        let amount = smoothstep(0.0,0.0625,abs(luma(delta)));
        base = clamp(mix(base,c,amount)+delta, min(low,c), max(high,c));
    }
    // Slight midtone lift with soft shoulders. High-contrast HUD edges,
    // black, white and saturated neon retain their original headroom.
    let y0 = luma(base);
    let lift = 0.19*y0*(1.0-y0)*smoothstep(0.01,0.22,y0);
    let protect = 1.0-smoothstep(0.30,0.75,range);
    let color = base + (vec3<f32>(1.0)-base)*lift*protect;
    return pack4x8unorm(vec4<f32>(color.bgr,pixel.a));
}

// Mode bits: 0 split, 1 pre-UI color, 2 D24 or 2+1 float depth.
// The depth plane follows both pitched colors. D24S8 contributes plane 0 only.
fn z_at(x: u32, y: u32) -> f32 {
    let pitch=(frame.pitch+127u)&~127u;
    let word=surface[2u*output_base()+y*pitch+x];
    if ((frame.split & 6u)==6u) { return bitcast<f32>(word); }
    return f32(word & 0xffffffu) / 16777215.0;
}

fn same_surface(z: f32, neighbor: f32) -> bool {
    // Test the two endpoints symmetrically. Preserve coplanar detail,
    // reject taps across disjoint surfaces including the sky clear value.
    let span=min(min(z,1.0-z),min(neighbor,1.0-neighbor));
    return abs(z-neighbor)<=max(2.0/16777215.0,span*0.025);
}
fn adjacent(x: u32,y: u32,c: vec3<f32>,z: f32) -> vec3<f32> {
    return select(c,read_rgb(x,y),same_surface(z,z_at(x,y)));
}

// Ultra scene variants 10/11 (color), 12/13 (D24), 14/15 (float).
// March in projected inverse depth. Perspective planes are affine in
// 1-z. Comparing against the local tangent, rather than a constant z,
// prevents a sloping roof or road from shadowing itself. No camera
// near/far or world-space data is available at this point in the frame.
fn slope(before: f32, center: f32, after: f32) -> f32 {
    let a=before-center;
    let b=center-after;
    return select(b,a,abs(a)<abs(b));
}

fn trace_city(x:u32,y:u32,z:f32,base:vec3f,left:u32) -> vec3f {
    if (!(z>0.0 && z<0.9999998) || x<=left+1u) { return base; }
    let origin=vec2i(i32(x),i32(y));
    let inv_z=max(1.0-z,0.000001);
    let tangent=vec2f(slope(z_at(x-1u,y),z,z_at(x+1u,y)),
                      slope(z_at(x,y-1u),z,z_at(x,y+1u)));
    let scale=clamp(f32(frame.height)/1080.,0.65,2.5);
    let eps=1.5/16777215.0;
    let directions=array<vec2f,8>(
        vec2f(1,0),vec2f(0,1),vec2f(-1,0),vec2f(0,-1),
        vec2f(.707,.707),vec2f(-.707,.707),vec2f(-.707,-.707),vec2f(.707,-.707));
    let distances=array<f32,7>(1.,2.5,5.,9.,16.,27.,44.);
    var occlusion=0.;
    var incoming=vec3f(0);
    // Each azimuth has a low and a high elevation. The first crossing
    // of each projected ray supplies the radiance. A thickness limit
    // rejects unrelated foreground silhouettes. Rays stop at the viewport.
    for (var j=0u; j<8u; j++) {
        var hit=vec2f(0);
        var horizon=0.;
        var previous=vec2f(-eps);
        for (var k=0u; k<7u; k++) {
            let dist=distances[k]*scale;
            let offset=vec2i(round(directions[j]*dist));
            let q=origin+offset;
            if(q.x<=i32(left) || q.y<0 || q.x>=i32(frame.width) || q.y>=i32(frame.height)){break;}
            let sample_z=z_at(u32(q.x),u32(q.y));
            if (!(sample_z>0. && sample_z<.9999998)) { break; }
            let plane=inv_z+dot(tangent,vec2f(offset));
            if(plane<=0.) { continue; }
            let gap=1.-sample_z-plane;
            let span=dist*inv_z/f32(frame.height);
            // Smooth thickness falloff instead of a hard break avoids sudden
            // AO cliffs on close zoom-in and oblique facade viewing angles.
            let thick=1.-smoothstep(inv_z*.18+span*2.5,inv_z*.55+span*6.,abs(gap));
            if(thick<=0.) { continue; }
            let facing=max(0.,gap-eps)*thick;
            let falloff=1.-distances[k]/56.;
            horizon=max(horizon,falloff*facing/(facing+span*.95+eps));
            let delta=vec2f(gap-eps)-vec2f(.32,1.6)*span;
            let crossed=select(vec2f(0),vec2f(1),previous<vec2f(0))*
                          select(vec2f(0),vec2f(1),delta>=vec2f(0))*(1.-hit);
            if(any(crossed>vec2f(0))) {
                let emitter=read_rgb(u32(q.x),u32(q.y));
                let weight=dot(crossed,vec2f(.62,.38))*falloff*thick;
                incoming+=emitter*emitter*weight;
                hit+=crossed;
            }
            previous=delta;
            if(all(hit>=vec2f(1))){break;}
        }
        occlusion+=horizon;
    }
    let receiver=1.-smoothstep(.52,.96,luma(base));
    // Concentrate contact shade near the receiver. A single grazing
    // occluder should be visible under a sill without turning an entire
    // enclosed street black. Limit bounced light behind the occluder.
    let ao=.68*(1.-exp(-.49*occlusion));
    let diffuse=base*(1.-ao*receiver);
    let radiance=incoming*.125;
    let bounced=sqrt(diffuse*diffuse+radiance*(.10+base*.56)*(1.-ao));
    return mix(diffuse,bounced,receiver);
}

// Two band-limited scales of local illumination, read from the original
// pre-HUD scene. Reject unrelated surfaces (and sky), hard color edges,
// bright light sources and samples outside this half of a split frame.
// The color-only fallback never addresses the depth plane.
fn local_light(x:u32,y:u32,left:u32,base:vec3f) -> vec3f {
    let depth=(frame.split & 4u)!=0u;
    var z=0.;
    if(depth) {
        z=z_at(x,y);
        if(!(z>0. && z<.9999998)){return base;}
    }
    let center=luma(read_rgb(x,y));
    let weight=smoothstep(.025,.14,center)*(1.-smoothstep(.63,.91,center));
    if(weight<=0.){return base;}
    let scale=clamp(f32(frame.height)/1080.,.8,3.);
    let axes=array<vec2i,8>(vec2i(1,0),vec2i(-1,0),vec2i(0,1),vec2i(0,-1),
        vec2i(1,1),vec2i(-1,1),vec2i(-1,-1),vec2i(1,-1));
    var local=vec2f(0);
    for(var k=0u;k<2u;k++){
        let r=i32(round(select(2.,7.,k==1u)*scale));
        for(var i=0u;i<8u;i++){
            let q=vec2i(i32(x),i32(y))+axes[i]*r;
            if(q.x<=i32(left)||q.y<0||q.x>=i32(frame.width)||q.y>=i32(frame.height)){continue;}
            let a=u32(q.x);
            let b=u32(q.y);
            if(depth && !same_surface(z,z_at(a,b))){continue;}
            let d=center-luma(read_rgb(a,b));
            local[k]+=d*(1.-smoothstep(.055,.21,abs(d)));
        }
    }
    let detail=clamp(dot(local,vec2f(.132,.080)),-.049,.042);
    // Preserve neutral grays and avoid amplifying chromatic fringes.
    let gain=1.+weight*detail/max(luma(base),.14);
    return base*gain;
}

fn light_scene(x:u32,y:u32,packed:u32) -> u32 {
    let color=unpack4x8unorm(packed);
    let left=select(0u,frame.width/2u,(frame.split & 1u)!=0u);
    var c=local_light(x,y,left,color.bgr);
    if((frame.split & 4u)!=0u) {
        c=trace_city(x,y,z_at(x,y),c,left);
    }
    // Pre-HUD only. Retain the highlight shoulder and keep saturated
    // emitters intact. Color-only scenes never read a third plane.
    let y0=luma(c);
    let separation=smoothstep(.09,.68,y0);
    let balance=mix(vec3f(.80,.90,1.05),vec3f(1.12,1.055,.99),separation);
    c*=mix(balance,vec3f(1),smoothstep(.68,.98,y0));
    return pack4x8unorm(vec4f(c.bgr,color.a));
}

// Preserve the frame border and the divider. In split mode no reads can
// cross the divider into the stale half of the shared input plane.
fn edge(x: u32, y: u32) {
    if (x>=frame.width || y>=frame.height) { return; }
    let i=y*frame.pitch+x;
    let original=surface[i];
    var pixel=original;
    if ((frame.split & 1u)!=0u && x==frame.width/2u) {
        pixel=(original & 0xff000000u) | 0x00ffbc42u;
    } else if (x>0u && y>0u && x+1u<frame.width && y+1u<frame.height) {
        if ((frame.split & 4u)!=0u) {
            let value=unpack4x8unorm(original);
            let c=value.bgr;
            let z=z_at(x,y);
            pixel=resolve(value,adjacent(x-1u,y,c,z),adjacent(x+1u,y,c,z),
                          adjacent(x,y-1u,c,z),adjacent(x,y+1u,c,z));
        } else {
            pixel=resolve(unpack4x8unorm(original), read_rgb(x-1u,y), read_rgb(x+1u,y),
                          read_rgb(x,y-1u), read_rgb(x,y+1u));
        }
        if(frame.split>=8u){ pixel=light_scene(x,y,pixel); }
    }
    // The 1031 comparison marker is composited before the real interface.
    if (frame.split>=2u && x<42u && y<4u && (frame.split & 1u)==0u) {
        pixel=(original & 0xff000000u) | select(0xffbc42u,0x00ffffu,(frame.split & 4u)!=0u);
    }
    surface[i+output_base()]=pixel;
}

// One group still writes 16x16 pixels. Four adjacent crosses need only
// twelve source texels, with no workgroup barriers or scratch allocation.
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let left=select(0u,frame.width/2u,(frame.split & 1u)!=0u);
    let x=left+2u*id.x;
    let y=2u*id.y;
    if (x>=frame.width || y>=frame.height) { return; }
    if (frame.split>=8u || (frame.split>=2u && x<42u && y<4u) || x==left || y==0u || x+2u>=frame.width || y+2u>=frame.height) {
        edge(x,y);
        edge(x+1u,y);
        edge(x,y+1u);
        edge(x+1u,y+1u);
        return;
    }

    let p=frame.pitch;
    let i=y*p+x;
    let dst=i+output_base();
    let tl=unpack4x8unorm(surface[i]);
    let tr=unpack4x8unorm(surface[i+1u]);
    let bl=unpack4x8unorm(surface[i+p]);
    let br=unpack4x8unorm(surface[i+p+1u]);
    if (frame.split>=4u) {
        // Share both depth and color within the quad. Twelve reads per
        // plane instead of twenty and one symmetric test per internal edge.
        let z0=z_at(x,y);
        let z1=z_at(x+1u,y);
        let z2=z_at(x,y+1u);
        let z3=z_at(x+1u,y+1u);
        let top=same_surface(z0,z1);
        let bottom=same_surface(z2,z3);
        let west=same_surface(z0,z2);
        let east=same_surface(z1,z3);
        surface[dst] = resolve(tl,adjacent(x-1u,y,tl.bgr,z0),select(tl.bgr,tr.bgr,top),
                                adjacent(x,y-1u,tl.bgr,z0),select(tl.bgr,bl.bgr,west));
        surface[dst+1u] = resolve(tr,select(tr.bgr,tl.bgr,top),adjacent(x+2u,y,tr.bgr,z1),
                                   adjacent(x+1u,y-1u,tr.bgr,z1),select(tr.bgr,br.bgr,east));
        surface[dst+p] = resolve(bl,adjacent(x-1u,y+1u,bl.bgr,z2),select(bl.bgr,br.bgr,bottom),
                                  select(bl.bgr,tl.bgr,west),adjacent(x,y+2u,bl.bgr,z2));
        surface[dst+p+1u] = resolve(br,select(br.bgr,bl.bgr,bottom),adjacent(x+2u,y+1u,br.bgr,z3),
                                     select(br.bgr,tr.bgr,east),adjacent(x+1u,y+2u,br.bgr,z3));
        return;
    }
    surface[dst] = resolve(tl,read_rgb(x-1u,y),tr.bgr,read_rgb(x,y-1u),bl.bgr);
    surface[dst+1u] = resolve(tr,tl.bgr,read_rgb(x+2u,y),read_rgb(x+1u,y-1u),br.bgr);
    surface[dst+p] = resolve(bl,read_rgb(x-1u,y+1u),br.bgr,tl.bgr,read_rgb(x,y+2u));
    surface[dst+p+1u] = resolve(br,bl.bgr,read_rgb(x+2u,y+1u),tr.bgr,read_rgb(x+1u,y+2u));
}

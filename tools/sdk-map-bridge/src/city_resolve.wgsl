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
    if (frame.split>=6u) { return bitcast<f32>(word); }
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
        if (frame.split>=4u) {
            let value=unpack4x8unorm(original);
            let c=value.bgr;
            let z=z_at(x,y);
            pixel=resolve(value,adjacent(x-1u,y,c,z),adjacent(x+1u,y,c,z),
                          adjacent(x,y-1u,c,z),adjacent(x,y+1u,c,z));
        } else {
        pixel=resolve(unpack4x8unorm(original), read_rgb(x-1u,y), read_rgb(x+1u,y),
                      read_rgb(x,y-1u), read_rgb(x,y+1u));
        }
    }
    // The 1031 comparison marker is composited before the real interface.
    if (frame.split>=2u && x<42u && y<4u && (frame.split & 1u)==0u) {
        pixel=(original & 0xff000000u) | select(0xffbc42u,0x00ffffu,frame.split>=4u);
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
    if ((frame.split>=2u && x<42u && y<4u) || x==left || y==0u || x+2u>=frame.width || y+2u>=frame.height) {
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

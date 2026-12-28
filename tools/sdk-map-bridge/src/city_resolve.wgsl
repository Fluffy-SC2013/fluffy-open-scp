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

// Smooth small stair steps along diagonal edges. Do not widen isolated
// one-pixel lights, text or high contrast orthogonal outlines.
fn resolve(pixel: vec4<f32>, a: vec3<f32>, b: vec3<f32>, u: vec3<f32>, d: vec3<f32>) -> u32 {
    let c = pixel.bgr;
    let low = min(min(a,b),min(u,d));
    let high = max(max(a,b),max(u,d));
    let range = luma(high-low);
    let m = (a+b+u+d)*0.25;
    let g = abs(vec2<f32>(luma(a-b), luma(u-d)));
    let diagonal = min(g.x,g.y) / max(0.02,max(g.x,g.y));
    let detail = (1.0-smoothstep(0.065,0.24,range))*0.32;
    let aa = smoothstep(0.10,0.31,range)*diagonal*0.55;
    let base = clamp(c + (c-m)*(detail-aa), min(low,c), max(high,c));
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

fn adjacent(x: u32,y: u32,c: vec3<f32>,z: f32) -> vec3<f32> {
    let neighbor=z_at(x,y);
    // Test the two endpoints symmetrically. Preserve coplanar detail,
    // reject taps across disjoint surfaces including the sky clear value.
    let span=min(min(z,1.0-z),min(neighbor,1.0-neighbor));
    let same=abs(z-neighbor)<=max(2.0/16777215.0,span*0.025);
    return select(c,read_rgb(x,y),same);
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
    if (frame.split>=4u || (frame.split>=2u && x<42u && y<4u) || x==left || y==0u || x+2u>=frame.width || y+2u>=frame.height) {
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
    surface[dst] = resolve(tl,read_rgb(x-1u,y),tr.bgr,read_rgb(x,y-1u),bl.bgr);
    surface[dst+1u] = resolve(tr,tl.bgr,read_rgb(x+2u,y),read_rgb(x+1u,y-1u),br.bgr);
    surface[dst+p] = resolve(bl,read_rgb(x-1u,y+1u),br.bgr,tl.bgr,read_rgb(x,y+2u));
    surface[dst+p+1u] = resolve(br,bl.bgr,read_rgb(x+2u,y+1u),tr.bgr,read_rgb(x+1u,y+2u));
}

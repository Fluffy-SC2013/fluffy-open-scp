// Input and output occupy separate pitched planes in the same GPU allocation.
struct Frame {
    width: u32, height: u32, pitch: u32, split: u32,
}
var<immediate> frame: Frame;
@group(0) @binding(0) var<storage,read_write> surface: array<u32>;

fn read_rgb(x: u32, y: u32) -> vec3<f32> {
    return unpack4x8unorm(surface[y * frame.pitch + x]).bgr;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// Smooth small stair steps along diagonal edges. Do not widen isolated
// one-pixel lights, text or high contrast orthogonal outlines.
fn resolve(x: u32, y: u32, c: vec3<f32>) -> vec3<f32> {
    let a = read_rgb(x-1u,y);
    let b = read_rgb(x+1u,y);
    let u = read_rgb(x,y-1u);
    let d = read_rgb(x,y+1u);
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
    return base + (vec3<f32>(1.0)-base)*lift*protect;
}

@compute @workgroup_size(16,16)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    // Left of the divider the game surface is never overwritten. The
    // corresponding shared memory is not refreshed and must not be sampled.
    let middle=frame.width/2u;
    let x=id.x+select(0u,middle,frame.split!=0u);
    let y=id.y;
    if (x>=frame.width || y>=frame.height) { return; }
    let i=y*frame.pitch+x;
    let original=surface[i];
    var pixel=original;
    if (frame.split!=0u && x==middle) {
        pixel=(original & 0xff000000u) | 0x00ffbc42u;
    } else if (x>0u && y>0u && x+1u<frame.width && y+1u<frame.height) {
        let c=unpack4x8unorm(original);
        let color=resolve(x,y,c.bgr);
        pixel=pack4x8unorm(vec4<f32>(color.bgr,c.a));
    }
    surface[i+frame.height*frame.pitch]=pixel;
}

// Linear Rec.709 FP16 on plane zero, opaque DXGI R10G10B10A2 on plane one.
// One unit is diffuse white. Never reinterpret the SDR BGRA back buffer.
// FP16 input pitch is a multiple of 128 words. The RGB10A2 result
// uses half that pitch, still aligned to 256 bytes per row.
struct Display {
    width: u32, height: u32, pitch: u32, white: f32, limit: f32,
}
var<immediate> display: Display;
@group(0) @binding(0) var<storage,read_write> surface: array<u32>;

fn encode(rgb: vec3f) -> vec3u {
    // Same primaries, peak shoulder and ST 2084 as the SDK HDR output.
    // Input is already exposed, without the offline sunlight pass's gain.
    let bt2020 = mat3x3f(.627404,.069097,.016391,
                        .329283,.919540,.088013,
                        .043313,.011363,.895596);
    var nits = bt2020 * clamp(rgb,vec3f(0.),vec3f(65504.)) * display.white;
    let peak = max(nits.r,max(nits.g,nits.b));
    if peak > display.white {
        let headroom = display.limit - display.white;
        let t = (peak - display.white) / headroom;
        nits *= (display.white + headroom * (t / (1. + t))) / peak;
    }
    let x = pow(saturate(nits / 10000.),vec3f(2610./16384.));
    let pq = pow((3424./4096. + (2413./128.)*x) / (1. + (2392./128.)*x),vec3f(2523./32.));
    return vec3u(round(1023. * saturate(pq)));
}

@compute @workgroup_size(16,16)
fn main(@builtin(global_invocation_id) id:vec3u) {
    if id.x >= display.width || id.y >= display.height { return; }
    let row = id.y * display.pitch;
    let i = row + id.x*2u;
    let c = encode(vec3f(unpack2x16float(surface[i]),unpack2x16float(surface[i+1u]).x));
    surface[display.height * display.pitch + row/2u + id.x] =
        c.x | (c.y << 10u) | (c.z << 20u) | 0xc0000000u;
}

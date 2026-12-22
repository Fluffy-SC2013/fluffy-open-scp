// Retail 0469a3f7/40212004, PS 3.0. Offsets are DWORDs after the matched
// instruction, measured from the first non-comment token. Unknown builds
// keep their exact program. No register uploads or texture changes.
#[derive(Clone, Copy)]
enum Pass {
    Water,
    Shallow,
    Facade,
    Glass,
    Film,
}
fn profile(body: &[u32]) -> Option<(usize, Pass)> {
    use Pass::*;
    let mut hash = 14695981039346656037u64;
    for word in body {
        for byte in word.to_le_bytes() {
            hash = (hash ^ byte as u64).wrapping_mul(1099511628211);
        }
    }
    Some(match (body.len(), hash) {
        (1107, 0x19ec793e692ef587) => (1097, Facade),
        (1107, 0x2174880da4f70a83) => (1097, Facade),
        (1303, 0x26dee297ed5aa440) => (1293, Facade),
        (1268, 0x2d65e1e517331b0d) => (1258, Facade),
        (1186, 0x4af9166ddcb0a379) => (1176, Facade),
        (1148, 0x55b8e1b94690c939) => (1138, Facade),
        (1148, 0x66e9320faeba40a3) => (1138, Facade),
        (1268, 0x6c5e01b3191b6aef) => (1258, Facade),
        (1186, 0x86046f85fddef10d) => (1176, Facade),
        (1268, 0x8bc96a770bd8ea28) => (1258, Facade),
        (1233, 0x9cfb3077b14b6227) => (1223, Facade),
        (1268, 0xa87de63b3a7f3b04) => (1258, Facade),
        (1303, 0xa88f6b6ae723e864) => (1293, Facade),
        (653, 0xb1d9f5c7157db4cd) => (260, Glass),
        (353, 0xb3a0fd9eaa64bec2) => (328, Shallow),
        (1145, 0xc084c3c06e90ac3b) => (1135, Facade),
        (118, 0xc0e7c1cfbf393144) => (92, Film),
        (688, 0xc1fc03f06bc14219) => (665, Water),
        (1151, 0xd96ed73719cb960b) => (1141, Facade),
        (1233, 0xe13f0a8822b99100) => (1223, Facade),
        _ => return None,
    })
}
pub fn material(body: &[u32], out: &mut [u32]) -> usize {
    use Pass::*;
    let Some((offset, pass)) = profile(body) else {
        return 0;
    };
    if out.len() < body.len() + 40 {
        return 0;
    }
    // c220 and c221 are unused in every profiled stream. Water RGB is
    // packed in xyw before the native foam blend. Leave foam and alpha alone.
    let gains: [f32; 4] = match pass {
        Water => [0.66, 0.94, 1., 1.13],
        Shallow => [0.72, 0.96, 1.12, 1.],
        Facade => [1.22, 1.32, 1.44, 1.],
        Glass => [1.15, 1.24, 1.36, 1.],
        Film => [0.2126, 0.7152, 0.0722, 0.86],
    };
    let mut n = 0;
    let mut emit = |a: &[u32]| {
        out[n..n + a.len()].copy_from_slice(a);
        n += a.len();
    };
    emit(&[0xffff0300, 0x05000051, 0xa00f00dc]);
    emit(&gains.map(f32::to_bits));
    if matches!(pass, Film) {
        emit(&[0x05000051, 0xa00f00dd]);
        emit(&[1.045f32, -0.007, 0.55, -0.20].map(f32::to_bits));
    }
    emit(&body[..offset]);
    if matches!(pass, Film) {
        // Linear before gamma. Mix toward luminance, modest contrast,
        // then compress the high end smoothly with a quadratic shoulder.
        emit(&[
            0x03000008, 0x8007001e, 0x80e40000, 0xa0e400dc, 0x04000012, 0x80070000, 0xa0ff00dc,
            0x80e40000, 0x80e4001e, 0x04000004, 0x80170000, 0x80e40000, 0xa00000dd, 0xa05500dd,
            0x03000002, 0x8017001f, 0x80e40000, 0xa1aa00dd, 0x03000005, 0x8007001f, 0x80e4001f,
            0x80e4001f, 0x04000004, 0x80070000, 0x80e4001f, 0xa0ff00dd, 0x80e40000,
        ]);
    } else {
        // Change only the cube sample, before the native specular mask.
        let reg = match pass {
            Facade => 2,
            Glass => 7,
            _ => 0,
        };
        let mask = if matches!(pass, Water) {
            0xb0000
        } else {
            0x70000
        };
        emit(&[
            0x03000005,
            0x80000000 | mask | reg,
            0x80e40000 | reg,
            0xa0e400dc,
        ]);
    }
    emit(&body[offset..]);
    n
}
#[test]
fn unknown_material_is_untouched() {
    let mut out = [1; 64];
    assert_eq!(material(&[0x0000ffff], &mut out), 0);
    assert_eq!(out, [1; 64]);
}

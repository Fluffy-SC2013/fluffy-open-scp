//! Display-only contour shader adaptation plus far-LOD city height-stamp fix.
//! Original 16 m simulation cells stay unchanged: the current texture size
//! determines the world extent (128/512 cells), while `regionStampHeightFromControlPS`
//! samples the 16-bit `1024×1024` strata height target with a ridge-preserving
//! footprint filter instead of the coarse `A8R8G8B8` `controlMap` min-height mips.

fn words(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .collect()
}
fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}
fn word(b: &[u8], p: usize) -> Result<u32, String> {
    b.get(p..p + 4)
        .map(|s| u32::from_le_bytes(s.try_into().unwrap()))
        .ok_or("Truncated contour shader".into())
}
fn has(b: &[u8], s: &[u8]) -> bool {
    b.windows(s.len()).any(|w| w == s)
}
fn fnv1a64(data: &[u8]) -> u64 {
    let mut hash = 14_695_981_039_346_656_037u64;
    for &b in data {
        hash = (hash ^ u64::from(b)).wrapping_mul(1_099_511_628_211);
    }
    hash
}

const STAMP_RETAIL_HASH: u64 = 0xcd70_9736_38f5_f396;

// Mirror probes/runtime/native_map_runtime/contour_shader.h STAMP_PS[1..].
const STAMP_BODY: [u32; 363] = [
    0x05000051, 0xa00f0000, 0x40000000, 0x3f800000, 0x44800000, 0xbf933333, 0x05000051, 0xa00f0003,
    0x3f59999a, 0x3e99999a, 0x3f800000, 0x00000000, 0x05000051, 0xa00f0004, 0x00000000, 0x4e6e6b28,
    0x3e800000, 0x3f000000, 0x05000051, 0xa00f0005, 0xbf800000, 0xc0400000, 0xc0000000, 0x3f800000,
    0x05000051, 0xa00f0006, 0x3d800000, 0x3e000000, 0xbac00000, 0x432aaaab, 0x05000030, 0xf00f0000,
    0x00000004, 0x00000000, 0x00000000, 0x00000000, 0x0200001f, 0x80000005, 0x90030000, 0x0200001f,
    0x80000000, 0x90031000, 0x0200001f, 0x90000000, 0xa00f0800, 0x03000002, 0x80030000, 0xa0000000,
    0x90e41000, 0x03000002, 0x80130000, 0x80e40000, 0xa1e40002, 0x03000002, 0x801c0000, 0xa0550000,
    0x91441000, 0x03000002, 0x80030000, 0x81ee0000, 0x80e40000, 0x0200005b, 0x800c0000, 0x90440000,
    0x0300000b, 0x80010001, 0x8baa0000, 0x8bff0000, 0x0200005c, 0x80060001, 0x90d00000, 0x0300000b,
    0x80010002, 0x8b550001, 0x8baa0001, 0x0300000b, 0x80010003, 0x80000001, 0x80000002, 0x04000004,
    0x80010001, 0x80000003, 0xa0aa0000, 0xa0ff0000, 0x03000005, 0x80110001, 0x80000001, 0xa0000003,
    0x03000005, 0x80010001, 0x80000001, 0xa0550003, 0x03000002, 0x80080001, 0x8b550000, 0x8b000000,
    0x04000058, 0x80080001, 0x81ff0001, 0xa0aa0003, 0xa0ff0003, 0x03000005, 0x80030002, 0x80000001,
    0x80e90001, 0x04000004, 0x800c0002, 0x80e40000, 0x80000001, 0x81440002, 0x03000005, 0x80030003,
    0x80ee0000, 0x80000001, 0x04000004, 0x800c0003, 0x80e40000, 0x80000001, 0x80440002, 0x02000001,
    0x800c0004, 0xa0ff0003, 0x02000001, 0x800c0005, 0xa0ff0003, 0x02000001, 0x800c0006, 0xa0ff0003,
    0x02000001, 0x800c0007, 0xa0ff0003, 0x02000001, 0x800c0008, 0xa0ff0003, 0x02000001, 0x80010001,
    0xa0550004, 0x02000001, 0x80010009, 0xa0ff0003, 0x01000026, 0xf0e40000, 0x04000058, 0x80020009,
    0x81000009, 0xa0ff0003, 0x80ff0001, 0x02050029, 0x80550009, 0x81550009, 0x0205002d, 0xa0550000,
    0xa1550000, 0x0000002b, 0x03000002, 0x800e0009, 0x80000009, 0xa0900005, 0x04000058, 0x80080009,
    0x80ff0009, 0x80550000, 0xa0ff0003, 0x04000058, 0x80020009, 0x8c550009, 0xa0aa0003, 0xa0ff0003,
    0x04000058, 0x80040009, 0x80aa0009, 0xa0aa0003, 0xa0ff0003, 0x03000002, 0x80020009, 0x80aa0009,
    0x80550009, 0x04000058, 0x80020009, 0x81550009, 0xa0ff0003, 0x80000000, 0x04000004, 0x80060009,
    0x80f80000, 0x80550009, 0x90d00000, 0x04000004, 0x80030004, 0x80e90001, 0x80ff0009, 0x80e90009,
    0x0300005f, 0x800f000a, 0x80e40004, 0xa0e40800, 0x03000005, 0x80020009, 0x8000000a, 0xa0aa0004,
    0x02000001, 0x8001000b, 0x80550009, 0x02000001, 0x8002000b, 0x8000000a, 0x02000001, 0x8004000b,
    0xa0ff0003, 0x02000001, 0x80040009, 0xa0ff0003, 0x01000026, 0xf0e40000, 0x03000002, 0x800e000a,
    0x80aa0009, 0xa0e00005, 0x04000058, 0x8003000c, 0x8caa000a, 0x80ee0003, 0x80ee0002, 0x04000058,
    0x8003000c, 0x8c55000a, 0x80e40002, 0x80e4000c, 0x04000058, 0x8003000c, 0x81aa0009, 0x80e40003,
    0x80e4000c, 0x03000002, 0x80030006, 0x80e40004, 0x80e4000c, 0x03000002, 0x80030008, 0x80e4000c,
    0x80e40006, 0x0300005f, 0x800f000d, 0x80e40008, 0xa0e40800, 0x0300005f, 0x800f000e, 0x80e40006,
    0xa0e40800, 0x03000002, 0x80030005, 0x80e40004, 0x81e4000c, 0x03000002, 0x80030007, 0x81e4000c,
    0x80e40005, 0x0300005f, 0x800f000c, 0x80e40007, 0xa0e40800, 0x0300005f, 0x800f000f, 0x80e40005,
    0xa0e40800, 0x03000002, 0x80010005, 0x8000000a, 0x8000000d, 0x04000004, 0x80010005, 0x80000005,
    0xa1ff0004, 0x8000000e, 0x03000002, 0x80020005, 0x8000000a, 0x8000000c, 0x04000004, 0x80020005,
    0x80550005, 0xa1ff0004, 0x8000000f, 0x0300000b, 0x80010006, 0x80550005, 0x80000005, 0x04000058,
    0x80010005, 0x80aa000a, 0xa0000006, 0xa0550006, 0x03000002, 0x80020005, 0x8000000e, 0x8000000f,
    0x04000004, 0x8001000c, 0x80000005, 0x80550005, 0x8000000b, 0x04000004, 0x80010005, 0x80550005,
    0xa1ff0004, 0x8000000a, 0x0300000b, 0x80010007, 0x80000005, 0x80000006, 0x0300000b, 0x8004000c,
    0x80aa000b, 0x80000007, 0x0300000b, 0x80010005, 0x8000000f, 0x8000000e, 0x0300000b, 0x8002000c,
    0x8055000b, 0x80000005, 0x02000001, 0x8007000b, 0x80e4000c, 0x02000001, 0x80040009, 0x80ff000a,
    0x00000027, 0x03000002, 0x80010004, 0x80aa000b, 0xa0aa0006, 0x03000005, 0x80110004, 0x80000004,
    0xa0ff0006, 0x04000012, 0x80010005, 0x80000004, 0x8055000b, 0x8000000b, 0x0300000a, 0x80010004,
    0x80000005, 0x80000001, 0x02000001, 0x80010001, 0x80000004, 0x03000002, 0x80010009, 0x80000009,
    0xa0550000, 0x00000027, 0x04000004, 0x80010800, 0x80000001, 0xa0000001, 0xa0550001, 0x02000001,
    0x800e0800, 0xa0ff0003, 0x0000ffff,
];

// Assembled and validated with D3DAssemble (ps_3_0). c223/r31 must be unused.
// texel = worldXY/16 + textureSize/2 - 0.5.
const DEF: [u32; 6] = [
    0x05000051, 0xa00f00df, 0x43000000, 0x3f000000, 0xc2810000, 0x41000000,
];
const UV: [u32; 13] = [
    0x02000001, 0x8003001f, 0xa0e4000a, // mov r31.xy,c10
    0x04000004, 0x8003001f, 0x80e4001f, 0xa05500df, 0xa0aa00df, 0x04000004, 0x80230000, 0x90ee0000,
    0xa00000df, 0x80e4001f,
];
const CLIP: [u32; 8] = [
    0x02000001, 0x8003001f, 0xa0e4000a, 0x04000004, 0x80230000, 0x80e4001f, 0xa1ff00df, 0x9be40001,
];

/// Preserve container lengths, CTAB bindings, and all unrelated shader bytes.
/// Strip only the selected shaders' debugging comments to make room for code.
pub fn patch(library: &[u8]) -> Result<Vec<u8>, String> {
    let mut output = library.to_vec();
    let mut cursor = 0;
    let mut count = 0;
    let mut stamp_count = 0;
    while let Some(rel) = library[cursor..]
        .windows(6)
        .position(|b| b == [0, 3, 255, 255, 254, 255])
    {
        let start = cursor + rel;
        cursor = start + 4;
        let mut p = start + 4;
        let mut ctab = None;
        while word(library, p)? & 65535 == 65534 {
            let n = 4 * (1 + (word(library, p)? >> 16) as usize);
            let comment = library.get(p..p + n).ok_or("Invalid shader comment")?;
            if comment.get(4..8) == Some(b"CTAB".as_slice()) {
                ctab = Some(comment.to_vec());
            }
            p += n;
        }
        let is_stamp = ctab.as_ref().is_some_and(|c| {
            has(c, b"blitInfo\0")
                && has(c, b"controlMap\0")
                && has(c, b"srcMap\0")
                && has(c, b"renderTargetInfo0\0")
        });
        if is_stamp {
            let ctab = ctab.ok_or("Missing stamp CTAB")?;
            let mut q = p;
            loop {
                let op = word(library, q)?;
                if op == 65535 {
                    q += 4;
                    break;
                }
                let opcode = op & 65535;
                let len = ((op >> 24) & 15) as usize;
                let zero_operand = matches!(opcode, 0 | 0x1c | 0x1d | 0x27 | 0x2a | 0x2b | 0x2c);
                if len == 0 && !zero_operand {
                    return Err("Invalid stamp instruction".into());
                }
                q = q.checked_add((1 + len) * 4).ok_or("Truncated stamp instruction")?;
                if q > library.len() {
                    return Err("Truncated stamp instruction".into());
                }
            }
            if fnv1a64(&library[p..q]) != STAMP_RETAIL_HASH {
                return Err("Unsupported or already patched stamp shader".into());
            }
            let mut shader = bytes(&[0xffff0300]);
            shader.extend(ctab);
            let remaining = (q - start)
                .checked_sub(shader.len() + STAMP_BODY.len() * 4)
                .ok_or("Stamp shader padding does not fit")?;
            if remaining < 4 || remaining % 4 != 0 || remaining / 4 > 65536 {
                return Err("Stamp shader padding does not fit".into());
            }
            shader.extend(bytes(&[(((remaining / 4 - 1) as u32) << 16) | 65534]));
            shader.resize(shader.len() + remaining - 4, 0);
            shader.extend(bytes(&STAMP_BODY));
            output[start..q].copy_from_slice(&shader);
            cursor = q;
            stamp_count += 1;
            continue;
        }
        if !has(&library[start..p], b"contourMap\0") {
            continue;
        }
        let ctab = ctab.ok_or("Missing contour CTAB")?;
        if !has(&ctab, b"contourInfo\0") || !has(&ctab, b"mTextureSize\0") {
            return Err("Unsupported contour bindings".into());
        }
        let mut q = p;
        let mut instructions = Vec::new();
        let mut negative_extent = Vec::new();
        loop {
            let op = word(library, q)?;
            if op == 65535 {
                q += 4;
                break;
            }
            let len = 1 + ((op >> 24) & 15) as usize;
            if len < 2 {
                return Err("Invalid contour instruction".into());
            }
            let inst = words(
                library
                    .get(q..q + len * 4)
                    .ok_or("Truncated contour instruction")?,
            );
            if op == 0x05000051 {
                if inst[1] & 2047 == 223 {
                    return Err("Reserved contour constant is occupied".into());
                }
                for (component, value) in inst[2..].iter().enumerate() {
                    if *value == (-1024f32).to_bits() {
                        let swizzle = (component as u32) * 0x55;
                        negative_extent.push(0xa0000000 | (swizzle << 16) | (inst[1] & 2047));
                    }
                }
            } else {
                for token in &inst[1..] {
                    let register_type = ((token >> 28) & 7) | ((token >> 8) & 24);
                    if (register_type == 0 && token & 2047 == 31)
                        || (register_type == 2 && token & 2047 == 223)
                    {
                        return Err("Reserved contour register is occupied".into());
                    }
                }
            }
            instructions.push(inst);
            q += len * 4;
        }
        let mut body = DEF.to_vec();
        let mut uv = 0;
        let mut clip = 0;
        for inst in instructions {
            if inst == [0x04000004, 0x80230000, 0x90ee0000, 0xa0e4000a, 0x80550000] {
                body.extend(UV);
                uv += 1;
            } else if inst.len() == 4
                && inst[0] == 0x03000002
                && inst[1] == 0x80230000
                && negative_extent.contains(&inst[2])
                && inst[3] == 0x9be40001
            {
                body.extend(CLIP);
                clip += 1;
            } else {
                body.extend(inst);
            }
        }
        if uv != 1 || clip != 1 {
            return Err(format!(
                "Unsupported contour instructions: uv={uv}, clip={clip}"
            ));
        }
        body.push(65535);
        let mut shader = bytes(&[0xffff0300]);
        shader.extend(ctab);
        let remaining = (q - start)
            .checked_sub(shader.len() + body.len() * 4)
            .ok_or("Contour shader padding does not fit")?;
        if remaining < 4 || remaining % 4 != 0 || remaining / 4 > 65536 {
            return Err("Contour shader padding does not fit".into());
        }
        shader.extend(bytes(&[(((remaining / 4 - 1) as u32) << 16) | 65534]));
        shader.resize(shader.len() + remaining - 4, 0);
        shader.extend(bytes(&body));
        output[start..q].copy_from_slice(&shader);
        cursor = q;
        count += 1;
    }
    if count != 4 {
        return Err(format!("Expected four contour variants, found {count}"));
    }
    if stamp_count != 1 {
        return Err(format!(
            "Expected one region stamp height shader, found {stamp_count}"
        ));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    #[test]
    fn mapping_preserves_stock_and_aligns_expanded_cell_centres_and_bounds() {
        for size in [128f64, 256., 512.] {
            let width = size * 16.;
            for fraction in [-0.5, -0.375, 0., 0.25, 0.499] {
                let world = width * fraction;
                let original_uv = world / 2048. + 0.5;
                let corrected = original_uv * 128. + size * 0.5 - 64.5;
                assert!((corrected - ((world / width + 0.5) * size - 0.5)).abs() < 1e-8);
                if size == 128. {
                    assert!((corrected - (original_uv * size - 0.5)).abs() < 1e-8);
                }
                assert_eq!(world.abs() < size * 8., world.abs() < width / 2.);
            }
        }
        assert!(super::patch(&[]).is_err());
        assert_eq!(*super::STAMP_BODY.last().unwrap(), 0x0000_ffff);
        assert_ne!(
            super::fnv1a64(&super::bytes(&super::STAMP_BODY)),
            super::STAMP_RETAIL_HASH
        );
    }

    #[test]
    fn patches_all_four_retail_shader_qualities_and_rejects_double_patch() {
        let Some(source) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
            return;
        };
        let app = dbpf::Package::open(std::path::PathBuf::from(source).join("SimCity_App.package"))
            .unwrap();
        for quality in 0..4u32 {
            let entry = app
                .entry(dbpf::ResourceId {
                    type_id: 0x0469_a3f7,
                    group: 0x4021_2004,
                    instance: quality,
                })
                .unwrap();
            let raw = app.read(entry).unwrap();
            let patched = super::patch(&raw).unwrap();
            assert_eq!(patched.len(), raw.len());
            assert_ne!(patched, raw);
            assert!(super::patch(&patched).is_err(), "double patch must fail");
        }
    }
}

//! Display-only contour shader adaptation. Original 16 m simulation cells stay
//! unchanged: the current texture size determines the world extent (128/512 cells).
//! The four stock pixel variants share this ABI; no other shaders are rewritten.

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
    }
}

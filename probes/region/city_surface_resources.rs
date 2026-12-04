//! Offline P0 surface candidates for the audited retail resource revision.
use dbpf::{OverlayEntry, Package, ResourceId};
use sha2::{Digest, Sha256};

pub fn candidate(
    app: &Package,
    meters: u32,
    physics: u32,
) -> Result<Vec<OverlayEntry>, Box<dyn std::error::Error>> {
    if !matches!(meters, 4096 | 8192) {
        return Err("unsupported city side".into());
    }
    let eco = meters / 16;
    let control = if meters == 4096 {
        1024
    } else {
        physics.max(1024)
    };
    if physics < eco || control > 2048 || !physics.is_power_of_two() || control % physics != 0 {
        return Err("invalid physics / eco or control / physics sampling step".into());
    }
    let mut entries = Vec::new();
    for (group, hash) in [
        (
            0x40212015,
            "0775f180d8b0d83e3b5861f6c68b58c4719e712e3e4fce9acd815dfa0b82d9a9",
        ),
        (
            0x40212004,
            "035809139022ad4ce9b023e7179c1e6659ab12dabd6de217546b5b9442c636cb",
        ),
    ] {
        let id = ResourceId {
            type_id: 0x0469a3f7,
            group,
            instance: 2,
        };
        let mut bytes = app.read(app.entry(id).ok_or("missing surface resource")?)?;
        if format!("{:x}", Sha256::digest(&bytes)) != hash {
            return Err(format!("unexpected retail resource {id}").into());
        }
        if group == 0x40212015 {
            // Big-endian dimensions in the v2 named RT records. Preserve size bindings and formats.
            for (offset, side) in [
                (0xc93, eco),
                (0xcd0, eco),
                (0xd05, control),
                (0xd3b, control),
                (0xd73, control),
                (0xdaa, control),
                (0xde4, control / 2),
                (0xe1e, control / 4),
                (0xe58, control / 8),
                (0xe92, control / 16),
                (0xecc, control / 32),
                (0xf09, control / 2),
                (0xf46, control / 4),
                (0xf83, control / 8),
                (0xff0, 1024),
                (0x1027, 1024),
                (0x153d, 2048),
            ] {
                bytes[offset..offset + 4].copy_from_slice(&side.to_be_bytes());
                bytes[offset + 4..offset + 8].copy_from_slice(&side.to_be_bytes());
            }
        } else {
            // 0x521033 is the version field inside CTAB. The program begins at 0x520a6b.
            // Skip DBUG and CTAB using D3D9 comment lengths before reading def c1.
            let word =
                |offset: usize| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
            let mut ip = 0x520a6b;
            if word(ip) != 0xffff0300 {
                return Err("expected ps_3_0".into());
            }
            ip += 4;
            while word(ip) & 0xffff == 0xfffe {
                ip += 4 * (1 + (word(ip) >> 16) as usize);
            }
            if ip != 0x5211b7
                || word(ip) != 0x05000051
                || word(ip + 4) != 0xa00f0001
                || word(ip + 8) != (1.0f32 / 2048.0).to_bits()
            {
                return Err("unexpected control decal def c1.x".into());
            }
            // In this pinned program c2.x duplicates c1.y (0.5). Its only
            // reader is the screen pixel-center add. Move that read to c1.y
            // and dedicate c2.x to the horizontal texkill half extent.
            // c3.z is also the signed height bias, and c1.w is output RGB.
            if word(0x5211d7) != 0.5f32.to_bits()
                || word(0x5211c3) != 0.5f32.to_bits()
                || word(0x52124f) != 0xa0000002
                || word(0x521303) != 0xa0aa0003
            {
                return Err("unexpected decal clip or pixel-center operand".into());
            }
            bytes[0x52124f..0x521253].copy_from_slice(&0xa0550001u32.to_le_bytes());
            bytes[0x5211d7..0x5211db].copy_from_slice(&((meters / 2) as f32).to_le_bytes());
            bytes[0x521303..0x521307].copy_from_slice(&0xa0000002u32.to_le_bytes());
            bytes[ip + 8..ip + 12].copy_from_slice(&(1.0f32 / meters as f32).to_le_bytes());
            // DBUG heightMapUV / topDownUV in the lot and overlay pixel programs.
            // Each offset selects one horizontal DEF component in the pinned library.
            for offset in [
                0x5fdcb7, 0x6002be, 0x60368d, 0x606a64, 0x609be3, 0x60cbea, 0x60fc39, 0x61463e,
                0x618587, 0x6260e1,
            ] {
                let component = &mut bytes[offset..offset + 4];
                if component != (1.0f32 / 2048.0).to_le_bytes() {
                    return Err("unexpected lot world-to-UV component".into());
                }
                component.copy_from_slice(&(1.0f32 / meters as f32).to_le_bytes());
            }
        }
        entries.push(OverlayEntry::new(id, bytes));
    }
    Ok(entries)
}

// Keep the DBPF layout in lockstep with native_map_runtime/map_environments.h.
// The runtime reads the index and a 20-byte header only, never decompresses game data.
pub fn verify_discovery(bytes: &[u8], environment: u32) -> Result<(), String> {
    let invalid = "8K city is not discoverable by the shared runtime";
    let word = |i: usize| -> Result<u32, String> {
        Ok(u32::from_le_bytes(
            bytes.get(i..i + 4).ok_or(invalid)?.try_into().unwrap(),
        ))
    };
    let count = word(36)? as usize;
    let start = word(64)? as usize;
    if bytes.get(..4) != Some(b"DBPF")
        || !(1..=65536).contains(&count)
        || start < 96
        || word(44)? as usize != 8 + 28 * count
        || start + 8 + 28 * count > bytes.len()
        || word(start)? != 4
        || word(start + 4)? != 0
        || environment == 0
    {
        return Err(invalid.into());
    }
    let mut found = false;
    let mut bootstrap = false;
    for n in 0..count {
        let i = start + 8 + 28 * n;
        bootstrap |= word(i)? == 0x08068aed;
        if word(i)? != 0x03e421f0 || word(i + 8)? != 0x8238c400 || word(i + 20)? != 0x200014 {
            continue;
        }
        let offset = word(i + 12)? as usize;
        if found
            || word(i + 4)? != environment
            || word(i + 16)? & 0x7fffffff != 0x200014
            || word(i + 24)? & 0xffff != 0
            || offset < 96
            || offset + 0x200014 > start
            || word(offset + 4)? != 0x40000
            || word(offset + 8)? != 0x40000
            || word(offset + 16)? != 0x2000
        {
            return Err(invalid.into());
        }
        found = true;
    }
    if !found || !bootstrap {
        return Err(invalid.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbpf::{OverlayEntry, ResourceId};
    #[test]
    fn reject_foreign_or_unreadable_height_fields() {
        let mut height = vec![0; 0x200014];
        for (offset, n) in [(4, 1024u32), (8, 1024), (16, 0x200000)] {
            height[offset..offset + 4].copy_from_slice(&n.to_be_bytes());
        }
        let id = ResourceId {
            type_id: 0x03e421f0,
            group: 42,
            instance: 0x8238c400,
        };
        let mut bytes = crate::half_coast::write_overlay(&[
            OverlayEntry::new(id, height),
            OverlayEntry::new(
                ResourceId {
                    type_id: 0x08068aed,
                    ..id
                },
                vec![1],
            ),
        ])
        .unwrap();
        verify_discovery(&bytes, 42).unwrap();
        assert!(verify_discovery(&bytes, 99).is_err());
        let index = u32::from_le_bytes(bytes[64..68].try_into().unwrap()) as usize;
        assert!(verify_discovery(&bytes[..index], 42).is_err());
        bytes[index + 8 + 24] = 1;
        assert!(verify_discovery(&bytes, 42).is_err());
    }
}

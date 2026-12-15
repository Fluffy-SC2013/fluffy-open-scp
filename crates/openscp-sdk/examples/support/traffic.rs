//! Host-only live traffic extension. The underlying SCP1 packet stays unchanged.
use openscp_sdk::native_render::stream::Packet;
use std::io::{self, ErrorKind, Read};

pub type Mesh = (Vec<[f32; 3]>, Vec<u32>);
pub type Placement = (usize, [f32; 16]);

fn block(r: &mut impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = [0; 4];
    r.read_exact(&mut bytes)?;
    let len = u32::from_le_bytes(bytes) as usize;
    if len == 0 || len > limit {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; len];
    r.read_exact(&mut data)?;
    Ok(data)
}

pub fn library(r: &mut impl Read, env: u32) -> io::Result<Vec<Mesh>> {
    let (environment, meshes): (u32, Vec<Mesh>) = serde_json::from_slice(&block(r, 64 << 20)?)?;
    if environment != env || meshes.is_empty() {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "traffic environment or library mismatch",
        ));
    }
    Ok(meshes)
}

pub fn placements(r: &mut impl Read, p: &Packet, count: usize) -> io::Result<Vec<Placement>> {
    let (seq, tick, actors): (u64, u64, Vec<Placement>) =
        serde_json::from_slice(&block(r, 1 << 20)?)?;
    if (seq, tick) != (p.sequence, p.tick)
        || actors.len() > 4096
        || actors
            .iter()
            .any(|(id, m)| *id >= count || !m.iter().all(|v| v.is_finite()))
    {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "invalid or out-of-sync traffic frame",
        ));
    }
    Ok(actors)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn encode(value: serde_json::Value) -> Vec<u8> {
        let data = serde_json::to_vec(&value).unwrap();
        [(data.len() as u32).to_le_bytes().as_slice(), &data].concat()
    }
    #[test]
    fn paired_traffic_requires_exact_packet_and_mesh() {
        let p = Packet {
            environment: 1,
            base_tick: 1,
            sequence: 2,
            tick: 3,
            edits: vec![],
            camera: None,
        };
        for (seq, tick, mesh, ok) in [
            (2, 3, 0, true),
            (1, 3, 0, false),
            (2, 4, 0, false),
            (2, 3, 1, false),
        ] {
            let bytes = encode(serde_json::json!([seq, tick, [[mesh, vec![0.; 16]]]]));
            assert_eq!(placements(&mut bytes.as_slice(), &p, 1).is_ok(), ok);
            assert!(placements(&mut &bytes[..bytes.len() - 1], &p, 1).is_err());
        }
    }
    #[test]
    fn reject_foreign_or_oversized_library() {
        let data = encode(serde_json::json!([1, [[[], []]]]));
        assert!(library(&mut data.as_slice(), 2).is_err());
        assert!(library(&mut u32::MAX.to_le_bytes().as_slice(), 1).is_err());
    }
}

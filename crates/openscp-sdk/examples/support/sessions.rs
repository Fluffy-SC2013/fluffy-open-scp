//! Optional generation envelope for local replay. Only the host supplies paths.
use openscp_sdk::native_render::stream::Packet;
use std::{
    ffi::OsString,
    io::{self, Read},
};

pub struct Scene {
    pub egb: OsString,
    pub map: OsString,
    pub data: OsString,
    pub extras: Vec<OsString>,
}
pub fn catalog(path: &OsString) -> Result<Vec<Scene>, Box<dyn std::error::Error>> {
    let rows: Vec<Vec<String>> = serde_json::from_reader(std::fs::File::open(path)?)?;
    rows.into_iter()
        .map(|row| {
            let mut paths = row.into_iter().map(OsString::from);
            Ok(Scene {
                egb: paths.next().ok_or("missing EGB")?,
                map: paths.next().ok_or("missing map")?,
                data: paths.next().ok_or("missing data directory")?,
                extras: paths.collect(),
            })
        })
        .collect()
}

pub fn read(r: &mut impl Read, framed: bool) -> io::Result<Option<(u64, u32, Packet)>> {
    if !framed {
        return Ok(Packet::read(r)?.map(|p| (0, 0, p)));
    }
    let mut head = [0; 16];
    match r.read_exact(&mut head[..1]) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        result => result?,
    }
    r.read_exact(&mut head[1..])?;
    if &head[..4] != b"SCG1" {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let generation = u64::from_le_bytes(head[4..12].try_into().unwrap());
    let scene = u32::from_le_bytes(head[12..].try_into().unwrap());
    let packet = Packet::read(r)?.ok_or(io::ErrorKind::UnexpectedEof)?;
    Ok(Some((generation, scene, packet)))
}

#[derive(Default)]
pub struct Cursor {
    generation: u64,
    scene: u32,
    next: Option<u64>,
    pub frozen: bool,
}
#[derive(Debug, PartialEq)]
pub enum Action {
    Apply,
    Replace,
    Reject(&'static str),
}
impl Cursor {
    // Reserve a generation before loading. A failed snapshot cannot reopen
    // the previous stream or allow a delayed packet to mutate its image.
    pub fn route(&mut self, generation: u64, scene: u32, sequence: u64) -> Action {
        if generation < self.generation {
            return Action::Reject("stale generation");
        }
        if generation > self.generation {
            self.generation = generation;
            self.scene = scene;
            self.frozen = true;
            if sequence != 0 {
                return Action::Reject("missing snapshot boundary");
            }
            return Action::Replace;
        }
        if self.frozen {
            return Action::Reject("snapshot required");
        }
        if scene != self.scene {
            self.frozen = true;
            return Action::Reject("scene changed without generation");
        }
        let next = self.next.unwrap_or(0);
        if sequence < next {
            return Action::Reject("stale sequence");
        }
        if sequence > next {
            self.frozen = true;
            return Action::Reject("sequence gap");
        }
        Action::Apply
    }
    pub fn accepted(&mut self, seq: u64) {
        self.next = seq.checked_add(1);
        self.frozen = self.next.is_none();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    #[test]
    fn gap_requires_snapshot_and_old_generations_cannot_reopen() {
        let mut c = Cursor::default();
        assert_eq!(c.route(0, 0, 0), Apply);
        c.accepted(0);
        assert_eq!(c.route(0, 0, 0), Reject("stale sequence"));
        assert_eq!(c.route(0, 0, 1), Apply);
        c.accepted(1);
        assert_eq!(c.route(0, 0, 3), Reject("sequence gap"));
        assert_eq!(c.route(0, 0, 2), Reject("snapshot required"));
        assert_eq!(c.route(1, 1, 0), Replace);
        assert_eq!(c.route(1, 1, 1), Reject("snapshot required"));
        assert_eq!(c.route(2, 1, 0), Replace);
        c.accepted(0);
        assert_eq!(c.route(1, 1, 1), Reject("stale generation"));
        assert_eq!(c.route(2, 1, 1), Apply);
        assert_eq!(c.route(2, 0, 1), Reject("scene changed without generation"));
        assert_eq!(c.route(3, 0, 2), Reject("missing snapshot boundary"));
        assert_eq!(c.route(4, 0, 0), Replace);
    }
    #[test]
    fn framing_is_explicit_and_requires_complete_packets() {
        let p = Packet {
            environment: 1,
            base_tick: 7,
            sequence: 0,
            tick: 7,
            camera: None,
            edits: vec![],
        };
        let mut bytes = b"SCG1".to_vec();
        bytes.extend(8u64.to_le_bytes());
        bytes.extend(3u32.to_le_bytes());
        p.write(&mut bytes).unwrap();
        for n in 1..bytes.len() {
            assert!(read(&mut &bytes[..n], true).is_err());
        }
        assert_eq!(
            read(&mut &bytes[16..], false).unwrap(),
            Some((0, 0, p.clone()))
        );
        assert_eq!(read(&mut bytes.as_slice(), true).unwrap(), Some((8, 3, p)));
        assert!(read(&mut &[][..], true).unwrap().is_none());
    }
}

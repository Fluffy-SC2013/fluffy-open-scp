//! OpenSCP preview texture archive. This is not the community SC13HDP1 format.
//! One static model per stream. No paths, game writes or GPU dependencies.
use crate::{
    ResourceId,
    visual::{self, Catalog, Hash, Material, Replacement, Resolution, Role, Scene, Source},
};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom, Write};

const MAGIC: &[u8; 8] = b"OSCPHD01";
const HEADER: usize = 56;
const ROW: usize = 106;
const DIGEST: u64 = 32;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub entries: u32,
    pub texture_bytes: u64,
    pub archive_bytes: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("hdpack.invalid_index")]
    Invalid,
    #[error("hdpack.limit")]
    Limit,
    #[error("hdpack.duplicate_binding")]
    Duplicate,
    #[error("hdpack.digest")]
    Digest,
    #[error("hdpack.io: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Visual(#[from] visual::Error),
}
impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid => "hdpack.invalid_index",
            Self::Limit => "hdpack.limit",
            Self::Duplicate => "hdpack.duplicate_binding",
            Self::Digest => "hdpack.digest",
            Self::Io(_) => "hdpack.io",
            Self::Visual(e) => e.code(),
        }
    }
}

/// Mesh and slot identify a single binding within the pinned model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub mesh: u32,
    pub material: u32,
    pub slot: u8,
    pub role: Role,
    pub original: ResourceId,
    pub original_hash: Hash,
    pub candidate: ResourceId,
    pub candidate_hash: Hash,
    pub offset: u64,
    pub length: u64,
}

fn put_id(out: &mut Vec<u8>, id: ResourceId) {
    for v in [id.type_id, id.group, id.instance] {
        out.extend(v.to_le_bytes());
    }
}

fn take<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N], Error> {
    let (head, tail) = bytes.split_first_chunk::<N>().ok_or(Error::Invalid)?;
    *bytes = tail;
    Ok(*head)
}
fn number(bytes: &mut &[u8]) -> Result<u32, Error> {
    Ok(u32::from_le_bytes(take(bytes)?))
}
fn id(bytes: &mut &[u8]) -> Result<ResourceId, Error> {
    Ok(ResourceId {
        type_id: number(bytes)?,
        group: number(bytes)?,
        instance: number(bytes)?,
    })
}

fn index_size(count: u32, limits: Limits) -> Result<u64, Error> {
    if count == 0 {
        return Err(Error::Invalid);
    }
    let size = HEADER as u64 + u64::from(count) * ROW as u64 + DIGEST;
    if count > limits.entries || size > limits.archive_bytes {
        return Err(Error::Limit);
    }
    Ok(size)
}

fn advance(offset: u64, length: u64, limits: Limits) -> Result<u64, Error> {
    if length == 0 {
        return Err(Error::Invalid);
    }
    let end = offset.checked_add(length).ok_or(Error::Limit)?;
    if length > limits.texture_bytes || end > limits.archive_bytes {
        return Err(Error::Limit);
    }
    Ok(end)
}

/// Write a fresh stream from pinned proposals. Discard the output on any
/// failure. Catalog reads are owned by the host and must be bounded there.
pub fn write(
    mut out: impl Write,
    model: Source,
    host: &impl Catalog,
    proposals: &[Replacement],
    limits: Limits,
) -> Result<u64, Error> {
    let count = u32::try_from(proposals.len()).map_err(|_| Error::Limit)?;
    let mut size = index_size(count, limits)?;
    let mut sorted: Vec<_> = proposals.iter().collect();
    sorted.sort_by_key(|p| (p.mesh, p.slot));
    if sorted
        .windows(2)
        .any(|pair| (pair[0].mesh, pair[0].slot) == (pair[1].mesh, pair[1].slot))
    {
        return Err(Error::Duplicate);
    }
    let scene = visual::scene(model, host)?;
    let mut header = MAGIC.to_vec();
    put_id(&mut header, scene.model.id);
    header.extend(scene.sha256);
    header.extend(count.to_le_bytes());
    out.write_all(&header)?;
    let mut index = Vec::new();
    for p in sorted {
        let (verified, bytes) =
            scene.checked_replacement(host, p.mesh, p.slot, p.candidate.source.clone())?;
        if verified != *p {
            return Err(visual::Error::Changed.into());
        }

        let len = bytes.len() as u64;
        size = advance(size, len, limits)?;
        out.write_all(&bytes)?;
        index.extend(p.mesh.to_le_bytes());
        index.extend(p.material.to_le_bytes());
        index.push(p.slot);
        index.push(match p.original.role {
            Role::Diffuse => 1,
            Role::Normal => 2,
            Role::Interior => 3,
            _ => return Err(Error::Invalid),
        });
        put_id(&mut index, p.original.source.id);
        index.extend(p.original.sha256);
        put_id(&mut index, p.candidate.source.id);
        index.extend(p.candidate.sha256);
        index.extend(len.to_le_bytes());
    }
    out.write_all(&index)?;
    out.write_all(
        &Sha256::new()
            .chain_update(header)
            .chain_update(index)
            .finalize(),
    )?;
    out.flush()?;
    Ok(size)
}

pub struct Archive<R> {
    reader: R,
    model: ResourceId,
    hash: Hash,
    entries: Vec<Entry>,
}

impl<R: Read + Seek> Archive<R> {
    /// Validate index integrity and exact stream coverage without reading payloads.
    pub fn open(mut reader: R, limits: Limits) -> Result<Self, Error> {
        let size = reader.seek(SeekFrom::End(0))?;
        if size > limits.archive_bytes {
            return Err(Error::Limit);
        }
        reader.rewind()?;
        let mut header = [0; HEADER];
        reader.read_exact(&mut header)?;
        let mut h = header.as_slice();
        if &take(&mut h)? != MAGIC {
            return Err(Error::Invalid);
        }
        let model = id(&mut h)?;
        let hash = take(&mut h)?;
        let count = number(&mut h)?;
        let overhead = index_size(count, limits)?;
        if size < overhead || model.type_id != visual::RW4 {
            return Err(Error::Invalid);
        }
        let start = size - overhead + HEADER as u64;
        reader.seek(SeekFrom::Start(start))?;
        let mut digest = Sha256::new().chain_update(header);
        let mut offset = HEADER as u64;
        let mut entries = Vec::new();
        let mut previous = None;
        for _ in 0..count {
            let mut row = [0; ROW];
            reader.read_exact(&mut row)?;
            digest.update(row);
            let mut r = row.as_slice();
            let mesh = number(&mut r)?;
            let material = number(&mut r)?;
            let [slot, role] = take(&mut r)?;
            let role = match role {
                1 => Role::Diffuse,
                2 => Role::Normal,
                3 => Role::Interior,
                _ => return Err(Error::Invalid),
            };
            if slot > 5 || previous.is_some_and(|key| key >= (mesh, slot)) {
                return Err(Error::Invalid);
            }
            previous = Some((mesh, slot));
            let original = id(&mut r)?;
            let original_hash = take(&mut r)?;
            let candidate = id(&mut r)?;
            let candidate_hash = take(&mut r)?;
            let length = u64::from_le_bytes(take(&mut r)?);
            if !matches!(original.type_id, visual::RW4 | visual::RASTER)
                || original.type_id != candidate.type_id
            {
                return Err(Error::Invalid);
            }
            let end = advance(offset, length, limits)?;
            if end > start {
                return Err(Error::Invalid);
            }
            entries.push(Entry {
                mesh,
                material,
                slot,
                role,
                original,
                original_hash,
                candidate,
                candidate_hash,
                offset,
                length,
            });
            offset = end;
        }
        if offset != start {
            return Err(Error::Invalid);
        }
        let mut expected = [0; 32];
        reader.read_exact(&mut expected)?;
        if Hash::from(digest.finalize()) != expected {
            return Err(Error::Digest);
        }
        Ok(Self {
            reader,
            model,
            hash,
            entries,
        })
    }

    pub fn model(&self) -> (ResourceId, Hash) {
        (self.model, self.hash)
    }
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Resolve against a trusted scene from the current host. A missing
    /// override returns None. Stale bindings and corrupt data are errors.
    pub fn texture(
        &mut self,
        scene: &Scene,
        mesh: u32,
        slot: u8,
    ) -> Result<Option<Vec<u8>>, Error> {
        if self.model() != (scene.model.id, scene.sha256) {
            return Err(visual::Error::Changed.into());
        }
        let Ok(i) = self
            .entries
            .binary_search_by_key(&(mesh, slot), |e| (e.mesh, e.slot))
        else {
            return Ok(None);
        };
        let e = &self.entries[i];
        let original = scene
            .manifest
            .iter()
            .find(|item| item.mesh == mesh && item.material == e.material)
            .and_then(|item| match &item.data {
                Material::Known { slots, .. } => slots.get(slot as usize),
                _ => None,
            })
            .and_then(|b| match &b.texture {
                Resolution::Ready(a) => Some(a),
                _ => None,
            })
            .ok_or(visual::Error::Changed)?;
        if original.sha256 != e.original_hash
            || original.source.id != e.original
            || original.role != e.role
        {
            return Err(visual::Error::Changed.into());
        }
        self.reader.seek(SeekFrom::Start(e.offset))?;
        let len = usize::try_from(e.length).map_err(|_| Error::Limit)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(len).map_err(|_| Error::Limit)?;
        bytes.resize(len, 0);
        self.reader.read_exact(&mut bytes)?;
        if Hash::from(Sha256::digest(&bytes)) != e.candidate_hash {
            return Err(Error::Digest);
        }
        visual::replacement_format(original.format, e.candidate, &bytes)?;
        Ok(Some(bytes))
    }
}

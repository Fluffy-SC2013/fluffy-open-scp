//! Owned, backend-independent draw inputs for a single RW4 model.
//! No global package order, filesystem access or device state.
#[cfg(all(feature = "save", feature = "properties"))]
pub mod city;
pub mod playback;
pub mod presentation;
pub mod timeline;
use crate::{
    ResourceId,
    rw4::{self, MaterialSection, Rw4File, SectionType as S},
};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub const RW4: u32 = 0x2f4e681b;
pub const RASTER: u32 = 0x2f4e681c;
pub type Hash = [u8; 32];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: ResourceId,
    pub origin: String,
}

/// The host supplies effective resources after package precedence. Return all
/// plausible TGIs, never an arbitrary first instance match.
pub trait Catalog {
    fn candidates(&self, model: ResourceId, shader: u32, slot: u8, instance: u32) -> Vec<Source>;
    fn read(&self, source: &Source) -> std::io::Result<Vec<u8>>;
    /// Opt in only with verified shader and asset evidence.
    fn role(&self, _model: ResourceId, _shader: u32, _slot: u8, _source: &Source) -> Role {
        Role::Unknown
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Unknown,
    Ui,
    Font,
    Lut,
    Parameters,
    Tint,
    Normal,
    ShaderMap,
    Palette,
    Interior,
    Diffuse,
}

/// For a host-verified native Building40 shader only. Keep parameter and
/// control maps separate from ordinary color data.
pub fn building40(slot: u8) -> Role {
    use Role::*;
    match slot {
        0 => Parameters,
        1 => Tint,
        2 => Normal,
        3 => ShaderMap,
        4 => Palette,
        5 => Interior,
        _ => Unknown,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub container: u32,
    /// RW4 texture type or raster pixel format, according to container.
    pub pixel: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub source: Source,
    pub sha256: Hash,
    pub format: Format,
    pub role: Role,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    Unbound,
    Missing,
    Ambiguous(Vec<Source>),
    Invalid(Source, String),
    Ready(Asset),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub slot_raw: u32,
    pub slot: u8,
    pub instance: u32,
    pub texture: Resolution,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Material {
    Raw(Vec<u8>),
    Known { shader: u32, slots: Vec<Binding> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub mesh: u32,
    pub material: u32,
    pub data: Material,
}

pub struct Scene {
    pub version: u32,
    pub model: Source,
    pub sha256: Hash,
    /// Column-major local-to-world, Z-up, native model units (no rescale).
    pub transform: [f32; 16],
    /// Stable draw key = model TGI + mesh section. Sorted by mesh.
    pub manifest: Vec<Entry>,
    /// Mesh-local indices address the owned remapped vertices.
    pub meshes: Vec<rw4::DecodedMesh>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("visual.invalid_model")]
    Invalid,
    #[error("visual.invalid_assignment")]
    Assignment,
    #[error("visual.invalid_mesh: {0}")]
    Mesh(u32),
    #[error("visual.invalid_texture")]
    Texture,
    #[error("visual.source_changed")]
    Changed,
    #[error("visual.replacement_denied")]
    Denied,
    #[error("visual.read: {0}")]
    Read(#[from] std::io::Error),
    #[error("visual.rw4: {0}")]
    Decode(#[from] rw4::Error),
}

impl Error {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Invalid => "visual.invalid_model",
            Self::Assignment => "visual.invalid_assignment",
            Self::Mesh(_) => "visual.invalid_mesh",
            Self::Texture => "visual.invalid_texture",
            Self::Changed => "visual.source_changed",
            Self::Denied => "visual.replacement_denied",
            Self::Read(_) => "visual.read",
            Self::Decode(_) => "visual.rw4",
        }
    }
}

fn word(data: &[u8], offset: usize) -> Result<u32, Error> {
    Ok(u32::from_le_bytes(
        data.get(offset..offset + 4)
            .ok_or(Error::Invalid)?
            .try_into()
            .unwrap(),
    ))
}

pub(crate) fn parse(data: &[u8]) -> Result<Rw4File, Error> {
    // Bound counts before the 0.12 decoder reserves its two header tables.
    if word(data, 32)? as usize > data.len() / 24 || word(data, 184)? as usize > data.len() / 4 {
        return Err(Error::Invalid);
    }
    Ok(Rw4File::parse(data)?)
}

fn format(id: ResourceId, data: &[u8]) -> Result<Format, Error> {
    let (pixel, width, height) = match id.type_id {
        RW4 => {
            let file = parse(data)?;
            let section = file
                .sections_of_type(S::TEXTURE)
                .next()
                .ok_or(Error::Texture)?;
            let t = file.decode_texture(data, section.number)?;
            let pixels = usize::from(t.width) * usize::from(t.height);
            if t.texture_type == rw4::TEXTURE_TYPE_PALETTE_F32 {
                if pixels > t.blob.len() / 16 {
                    return Err(Error::Texture);
                }
            } else if pixels > u32::MAX as usize / 4
                || t.top_mip_bytes().is_none_or(|size| size > t.blob.len())
            {
                return Err(Error::Texture);
            }
            (t.texture_type, u32::from(t.width), u32::from(t.height))
        }
        RASTER => {
            let t = rw4::RasterImage::parse(data)?;
            if t.mips.first().is_none_or(Vec::is_empty)
                || (t.is_raw_rgba()
                    && u64::from(t.width) * u64::from(t.height) > (t.mips[0].len() / 4) as u64)
            {
                return Err(Error::Texture);
            }
            (t.pixel_format, t.width, t.height)
        }
        _ => return Err(Error::Texture),
    };
    if width == 0 || height == 0 {
        return Err(Error::Texture);
    }
    Ok(Format {
        container: id.type_id,
        pixel,
        width,
        height,
    })
}

impl Asset {
    /// Read an owned original texture payload via the exact host handle.
    pub fn bytes(&self, host: &impl Catalog) -> Result<Vec<u8>, Error> {
        let bytes = host.read(&self.source)?;
        if Hash::from(Sha256::digest(&bytes)) != self.sha256 {
            return Err(Error::Changed);
        }
        Ok(bytes)
    }
}

fn resolve(
    host: &impl Catalog,
    model: ResourceId,
    shader: u32,
    slot: u8,
    instance: u32,
) -> Resolution {
    if instance == 0 {
        return Resolution::Unbound;
    }
    let mut sources = host.candidates(model, shader, slot, instance);
    sources.retain(|s| s.id.instance == instance && matches!(s.id.type_id, RW4 | RASTER));
    sources.sort_by(|a, b| {
        (a.id.type_id, a.id.group, &a.origin).cmp(&(b.id.type_id, b.id.group, &b.origin))
    });
    sources.dedup();
    match sources.len() {
        0 => Resolution::Missing,
        1 => {
            let source = sources.remove(0);
            let result = host
                .read(&source)
                .map_err(Error::Read)
                .and_then(|b| Ok((format(source.id, &b)?, Sha256::digest(&b).into())));
            match result {
                Ok((format, sha256)) => Resolution::Ready(Asset {
                    role: host.role(model, shader, slot, &source),
                    source,
                    format,
                    sha256,
                }),
                Err(e) => Resolution::Invalid(source, e.to_string()),
            }
        }
        _ => Resolution::Ambiguous(sources),
    }
}

// The upstream decoder accepts only exact slot words. Recover flagged slots
// only at the first aligned shader marker and only for a complete 0..5 table.
type SlotTable = (u32, Vec<(u32, u32)>);
fn flagged(raw: &[u8], start: usize) -> Option<SlotTable> {
    let base = (start..raw.len())
        .step_by(4)
        .find(|&p| word(raw, p).ok() == Some(rw4::SHADER_DEF_MARKER))?;
    let mut refs = Vec::new();
    for slot in 0..6 {
        let pos = base + 24 * (slot + 1);
        raw.get(pos..pos + 24)?;
        let tag = word(raw, pos).ok()?;
        if tag as u8 != slot as u8 {
            return None;
        }
        refs.push((tag, word(raw, pos + 8).ok()?));
    }
    refs.iter()
        .any(|(s, _)| *s > 255)
        .then(|| (word(raw, base + 8).unwrap(), refs))
}

fn material(
    file: &Rw4File,
    data: &[u8],
    number: u32,
    model: ResourceId,
    host: &impl Catalog,
) -> Result<Material, Error> {
    let (shader, refs) = match file.decode_material(data, number)? {
        MaterialSection::Decoded(m) => (
            m.texture_refs[0].texture_instance,
            m.texture_slots()
                .map(|r| (r.slot, r.texture_instance))
                .collect(),
        ),
        MaterialSection::Raw(raw) => {
            let start = match file.sections_of_type(S::VERTEX_FORMAT).next() {
                Some(s) => 32 + 24 + 12 * file.decode_vertex_format(data, s.number)?.elements.len(),
                None => 32,
            };
            let Some(table) = flagged(&raw, start) else {
                return Ok(Material::Raw(raw));
            };
            table
        }
    };
    let slots = refs
        .into_iter()
        .map(|(slot_raw, instance)| {
            let slot = slot_raw as u8;
            Binding {
                slot,
                slot_raw,
                instance,
                texture: resolve(host, model, shader, slot, instance),
            }
        })
        .collect();
    Ok(Material::Known { shader, slots })
}

/// Decode one static model. Reject incomplete or duplicate assignments rather
/// than silently rendering a partial object.
pub fn scene(model: Source, host: &impl Catalog) -> Result<Scene, Error> {
    if model.id.type_id != RW4 {
        return Err(Error::Invalid);
    }
    let bytes = host.read(&model)?;
    let file = parse(&bytes)?;
    let mut links = file.decode_mesh_material_bindings(&bytes);
    if links.is_empty()
        || links.len() != file.sections_of_type(S::MESH_MATERIAL_ASSIGNMENT).count()
        || links.len() != file.sections_of_type(S::MESH).count()
    {
        return Err(Error::Assignment);
    }
    links.sort_by_key(|b| b.mesh_section);
    if links
        .windows(2)
        .any(|w| w[0].mesh_section == w[1].mesh_section)
    {
        return Err(Error::Assignment);
    }
    let mut meshes = Vec::new();
    let mut manifest = Vec::new();
    let mut materials = HashMap::new();
    for link in links {
        let n = link.mesh_section;
        let header = file.payload(&bytes, n)?;
        // Guard unchecked count arithmetic in rw4 0.12.
        if word(header, 12)?.checked_mul(3) != Some(word(header, 24)?)
            || word(header, 20)?.checked_add(word(header, 24)?).is_none()
        {
            return Err(Error::Mesh(n));
        }
        let array = file.payload(&bytes, word(header, 36)?)?;
        if word(array, 12)? as usize > bytes.len() {
            return Err(Error::Mesh(n));
        }
        let mesh = file.decode_mesh(&bytes, n)?;
        if !mesh.is_exportable()
            || mesh
                .triangles
                .iter()
                .flatten()
                .any(|&i| i as usize >= mesh.vertices.len())
            || mesh.vertices.iter().any(|v| {
                v.position()
                    .is_none_or(|p| !p.into_iter().all(f32::is_finite))
            })
        {
            return Err(Error::Mesh(n));
        }
        meshes.push(mesh);
        let m = link.material_section;
        if let std::collections::hash_map::Entry::Vacant(e) = materials.entry(m) {
            e.insert(material(&file, &bytes, m, model.id, host)?);
        }
        manifest.push(Entry {
            mesh: n,
            material: m,
            data: materials[&m].clone(),
        });
    }
    Ok(Scene {
        version: 1,
        model,
        sha256: Sha256::digest(&bytes).into(),
        transform: [
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ],
        meshes,
        manifest,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    pub model: ResourceId,
    pub model_sha256: Hash,
    pub mesh: u32,
    pub material: u32,
    pub slot: u8,
    pub original: Asset,
    pub candidate: Asset,
}

impl Scene {
    /// Check one explicit proposal without changing any package. Recheck the
    /// original payload and bind both hashes to this exact draw and slot.
    pub fn replacement(
        &self,
        host: &impl Catalog,
        mesh: u32,
        slot: u8,
        candidate: Source,
    ) -> Result<Replacement, Error> {
        self.checked_replacement(host, mesh, slot, candidate)
            .map(|(proposal, _)| proposal)
    }

    pub(crate) fn checked_replacement(
        &self,
        host: &impl Catalog,
        mesh: u32,
        slot: u8,
        candidate: Source,
    ) -> Result<(Replacement, Vec<u8>), Error> {
        let entry = self
            .manifest
            .iter()
            .find(|e| e.mesh == mesh)
            .ok_or(Error::Denied)?;
        let Material::Known { shader, slots } = &entry.data else {
            return Err(Error::Denied);
        };
        let binding = slots.get(slot as usize).ok_or(Error::Denied)?;
        let Resolution::Ready(original) = &binding.texture else {
            return Err(Error::Denied);
        };
        if !matches!(original.role, Role::Diffuse | Role::Normal | Role::Interior)
            || host.role(self.model.id, *shader, slot, &candidate) != original.role
        {
            return Err(Error::Denied);
        }
        if Hash::from(Sha256::digest(host.read(&self.model)?)) != self.sha256 {
            return Err(Error::Changed);
        }
        if resolve(host, self.model.id, *shader, slot, binding.instance) != binding.texture {
            return Err(Error::Changed);
        }
        let bytes = host.read(&candidate)?;
        let fmt = replacement_format(original.format, candidate.id, &bytes)?;
        Ok((
            Replacement {
                model: self.model.id,
                model_sha256: self.sha256,
                mesh,
                material: entry.material,
                slot,
                original: original.clone(),
                candidate: Asset {
                    source: candidate,
                    sha256: Sha256::digest(&bytes).into(),
                    format: fmt,
                    role: original.role,
                },
            },
            bytes,
        ))
    }
}

pub(crate) fn replacement_format(
    old: Format,
    candidate: ResourceId,
    bytes: &[u8],
) -> Result<Format, Error> {
    let fmt = format(candidate, bytes)?;

    if (fmt.container == RASTER && fmt.pixel != rw4::RASTER_PIXEL_FORMAT_A8R8G8B8)
        || fmt.pixel == rw4::TEXTURE_TYPE_PALETTE_F32
        || old.container != fmt.container
        || old.pixel != fmt.pixel
        || fmt.width <= old.width
        || u64::from(fmt.width) * u64::from(old.height)
            != u64::from(fmt.height) * u64::from(old.width)
    {
        return Err(Error::Denied);
    }
    Ok(fmt)
}

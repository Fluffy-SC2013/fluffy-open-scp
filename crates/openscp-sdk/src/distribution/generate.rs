//! Host-local static generation. No executable loading or installation writes.
use super::{
    MaterialCatalog, MaterialRecipe, OperationContext, Sha256Digest, VerifiedArchive,
    manifest::Target,
};
use crate::{
    ResourceId,
    package::{self, MemoryPackage, MemoryParseLimits, OverlayEntry},
};
use std::{
    collections::BTreeMap,
    io::{Read, Seek},
};

#[derive(Debug, thiserror::Error)]
pub enum GenerationError {
    #[error(transparent)]
    Archive(#[from] scmod::Error),
    #[error("invalid compiler identity or material input: {0}")]
    Input(String),
    #[error("native payloads require a separate composition plan")]
    Mixed,
    #[error("material budget exceeded")]
    Budget,
    #[error("recipe failed: {0}")]
    Recipe(String),
    #[error("generated DBPF failed verification")]
    Readback,
    #[error(transparent)]
    Package(#[from] package::WriterError),
}

/// One immutable result per host-owned cache. Dropping this object discards
/// the derived bytes. Use a different compiler revision for any change in
/// code, configuration, game profile or provider affecting recipe output.
#[derive(Default)]
pub struct StaticPackageCache {
    entry: Option<(Sha256Digest, Vec<u8>)>,
}

impl StaticPackageCache {
    /// Build a standalone DBPF from a verified declaration-only or asset-backed
    /// archive. The host supplies exact decoded base bytes and trusted recipe
    /// implementations. The callback must be deterministic for its revision.
    /// Preflight the resulting resource order against the save before activation.
    pub fn generate<R: Read + Seek>(
        &mut self,
        archive: &mut VerifiedArchive<R>,
        catalog: &MaterialCatalog,
        compiler: &str,
        base: &BTreeMap<[u32; 3], Vec<u8>>,
        budget: usize,
        mut compile: impl FnMut(&MaterialRecipe, &[&[u8]]) -> Result<Vec<u8>, String>,
    ) -> Result<&[u8], GenerationError> {
        use GenerationError::*;
        if compiler.trim().is_empty() {
            return Err(Input("compiler".into()));
        }
        let manifest = archive.manifest();
        if manifest.files.iter().any(|f| f.target != Target::None) {
            return Err(Mixed);
        }
        let spec = catalog.preflight(manifest)?;
        // Archive digest binds recipe versions, parameters, base digests,
        // input order and static payloads. Bind resolved dependencies as well.
        let mut key = archive.report().archive_sha256.as_str().as_bytes().to_vec();
        let mut append = |s: &str| {
            key.extend((s.len() as u64).to_be_bytes());
            key.extend(s.as_bytes());
        };
        append(compiler);
        for dep in manifest
            .runtime
            .requires
            .iter()
            .chain(&manifest.runtime.optional)
        {
            append(&dep.id);
            append(catalog.dependencies.get(&dep.id).map_or("", String::as_str));
        }
        let key = Sha256Digest::of(&key);
        let mut remaining = budget;
        let mut inputs = BTreeMap::new();
        for (name, (id, digest)) in &spec.base {
            let data = base.get(id).ok_or_else(|| Input(name.clone()))?;
            remaining = remaining.checked_sub(data.len()).ok_or(Budget)?;
            if Sha256Digest::of(data) != *digest {
                return Err(Input(name.clone()));
            }
            inputs.insert(name, data.as_slice());
        }
        let mut assets = BTreeMap::new();
        for (name, path) in &spec.assets {
            let len = archive
                .manifest()
                .files
                .iter()
                .find(|f| f.path == *path)
                .ok_or_else(|| Input(path.clone()))?
                .size;
            remaining = remaining
                .checked_sub(usize::try_from(len).map_err(|_| Budget)?)
                .ok_or(Budget)?;
            let mut bytes = Vec::new();
            archive.copy_file(path, &mut bytes, &OperationContext::default())?;
            assets.insert(name, bytes);
        }
        inputs.extend(assets.iter().map(|(name, data)| (*name, data.as_slice())));
        if self.entry.as_ref().is_none_or(|(cached, _)| *cached != key) {
            let mut rows = Vec::new();
            // Stored DBPF v3 has a 96-byte header and an 8 + 28*n index.
            let header = spec
                .recipes
                .len()
                .checked_mul(28)
                .and_then(|n| n.checked_add(104))
                .ok_or(Budget)?;
            let mut available = remaining
                .min(isize::MAX as usize)
                .min(u32::MAX as usize)
                .checked_sub(header)
                .ok_or(Budget)?;
            for recipe in &spec.recipes {
                let args = recipe
                    .inputs
                    .iter()
                    .map(|name| inputs[name])
                    .collect::<Vec<_>>();
                let data = compile(recipe, &args).map_err(Recipe)?;
                if data.is_empty() || data.len() > 0x7fff_ffff {
                    return Err(Input(recipe.id.clone()));
                }
                available = available.checked_sub(data.len()).ok_or(Budget)?;
                let [type_id, group, instance] = recipe.output;
                rows.push(OverlayEntry::new(
                    ResourceId {
                        type_id,
                        group,
                        instance,
                    },
                    data,
                ));
            }
            rows.sort_by_key(|row| (row.id.type_id, row.id.group, row.id.instance));
            let bytes = package::write_uncompressed_overlay(&rows)?;
            if bytes.len() > remaining {
                return Err(Budget);
            }
            let db = MemoryPackage::parse_with_limits(
                &bytes,
                MemoryParseLimits {
                    max_input_bytes: remaining,
                    max_entries: u32::try_from(rows.len()).map_err(|_| Budget)?,
                },
            )
            .map_err(|_| Readback)?;
            if db.entries().len() != rows.len() {
                return Err(Readback);
            }
            for (row, entry) in rows.iter().zip(db.entries()) {
                if row.id != entry.id
                    || db.read(entry, row.data.len()).map_err(|_| Readback)? != row.data
                {
                    return Err(Readback);
                }
            }
            self.entry = Some((key, bytes));
        }
        let (_, bytes) = self.entry.as_ref().ok_or(Readback)?;
        if bytes.len() > remaining {
            return Err(Budget);
        }
        Ok(bytes)
    }
}

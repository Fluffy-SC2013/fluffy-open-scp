use crate::{Error, Limits, Manifest, OperationContext, Result, Sha256Digest, zip_guard};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{Read, Seek, SeekFrom, Write},
};
use zip::{CompressionMethod, ZipArchive, ZipReadOptions, ZipWriter, write::SimpleFileOptions};

pub const WRITER_PROFILE: &str = "scmod-v1/zip-9.9.0/flate2-rust/deflate-6";

/// Opens only explicitly declared artifacts; no directory enumeration or implicit I/O.
pub trait ArtifactSource {
    fn open(&mut self, path: &str) -> Result<Box<dyn Read + '_>>;
}

#[derive(Debug, Clone)]
pub struct WriteReport {
    pub archive_sha256: Sha256Digest,
    pub manifest_sha256: Sha256Digest,
    pub archive_bytes: u64,
    pub file_count: usize,
    /// Known only when this library wrote the archive, never inferred on read.
    pub writer_profile: Option<&'static str>,
}

/// A preview is not proof that payloads have passed verification.
#[derive(Debug)]
pub struct ManifestPreview {
    pub manifest: Manifest,
    pub manifest_sha256: Sha256Digest,
}

pub struct VerifiedArchive<R> {
    source: ZipArchive<R>,
    manifest: Manifest,
    report: WriteReport,
    indices: BTreeMap<String, usize>,
}

fn strict() -> ZipReadOptions<'static> {
    ZipReadOptions::new().enforce_header_consistency(true)
}

fn open<R: Read + Seek>(mut source: R, limits: &Limits) -> Result<ZipArchive<R>> {
    let count = zip_guard::preflight(&mut source, limits)?;
    let mut archive = ZipArchive::new(source)?;
    if archive.len() != count || archive.offset() != 0 || archive.has_overlapping_entries()? {
        return Err(Error::new(
            "invalid_zip",
            "preflight",
            "overlapping/duplicate/offset entries",
        ));
    }
    let mut total = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index_with_options(i, strict())?;
        let name = std::str::from_utf8(entry.name_raw())
            .map_err(|e| Error::new("unsafe_path", "preflight", e))?;
        if name != entry.name()?.as_ref() || entry.encrypted() || entry.is_dir()
            || entry.unix_mode().is_some_and(|mode| {
                let kind = mode & 0o170000;
                kind != 0 && kind != 0o100000
            })
        {
            return Err(Error::new(
                "invalid_zip",
                "preflight",
                "ambiguous filename or encrypted/directory entry",
            ));
        }
        limits.check_size(name, entry.size())?;
        limits.check_ratio(name, entry.size(), entry.compressed_size())?;
        total = total
            .checked_add(entry.size())
            .ok_or_else(|| Error::new("size_limit", "budget", "size overflow"))?;
        if total > limits.max_total_bytes {
            return Err(Error::new("size_limit", "budget", "total byte limit"));
        }
    }
    Ok(archive)
}

fn preview<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    limits: &Limits,
    allow_materials: bool,
) -> Result<ManifestPreview> {
    let index = (0..archive.len())
        .find(|&i| {
            archive
                .by_index_data(i)
                .is_ok_and(|e| e.name_raw() == b"package.json")
        })
        .ok_or_else(|| Error::new("missing_manifest", "manifest", "package.json"))?;
    let mut entry = archive.by_index_with_options(index, strict())?;
    let size = entry.size();
    limits.check_size("package.json", size)?;
    let mut bytes = Vec::new();
    (&mut entry)
        .take(size.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size {
        return Err(Error::new(
            "size_mismatch",
            "manifest",
            "manifest size mismatch",
        ));
    }
    Ok(ManifestPreview {
        manifest: Manifest::parse_for(&bytes, limits, allow_materials)?,
        manifest_sha256: Sha256Digest::of(&bytes),
    })
}

pub fn read_manifest<R: Read + Seek>(source: R, limits: &Limits) -> Result<ManifestPreview> {
    preview(&mut open(source, limits)?, limits, false)
}

/// Preview native or declarative requirements before selecting host providers.
/// Never use this preview as proof of file integrity or installation readiness.
pub fn read_material_manifest<R: Read + Seek>(source: R, limits: &Limits) -> Result<ManifestPreview> {
    preview(&mut open(source, limits)?, limits, true)
}

/// Stream exactly the declared bytes and then EOF; never allocates from a claimed size.
fn copy_checked<R: Read + ?Sized, W: Write>(
    source: &mut R,
    target: &mut W,
    path: &str,
    size: u64,
    expected: &Sha256Digest,
    context: &OperationContext<'_>,
    phase: &'static str,
) -> Result<()> {
    let mut buffer = [0; 64 * 1024];
    let mut count = 0u64;
    let mut hash = Sha256::new();
    loop {
        context.tick(phase, path, count)?;
        let allowed =
            (size.saturating_sub(count).saturating_add(1)).min(buffer.len() as u64) as usize;
        let n = source
            .read(&mut buffer[..allowed])
            .map_err(|e| Error::new("read_error", phase, e).at(path))?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > size {
            return Err(
                Error::new("size_mismatch", phase, "source exceeds declared size").at(path),
            );
        }
        hash.update(&buffer[..n]);
        target
            .write_all(&buffer[..n])
            .map_err(|e| Error::new("write_error", phase, e).at(path))?;
    }
    if count != size {
        return Err(Error::new(
            "size_mismatch",
            phase,
            format!("expected {size}, actual {count}"),
        )
        .at(path));
    }
    let actual = Sha256Digest::from_hasher(hash);
    if &actual != expected {
        return Err(Error::new(
            "hash_mismatch",
            phase,
            format!("expected {expected}, actual {actual}"),
        )
        .at(path));
    }
    Ok(())
}

fn hash_archive<R: Read + Seek>(
    source: &mut R,
    limits: &Limits,
    context: &OperationContext<'_>,
) -> Result<(Sha256Digest, u64)> {
    source.seek(SeekFrom::Start(0))?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    let mut size = 0u64;
    loop {
        context.tick("archive-hash", "", size)?;
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > limits.max_archive_bytes {
            return Err(Error::new(
                "size_limit",
                "archive-hash",
                "archive grew beyond budget",
            ));
        }
        hash.update(&buffer[..n]);
    }
    source.seek(SeekFrom::Start(0))?;
    Ok((Sha256Digest::from_hasher(hash), size))
}

pub fn verify<R: Read + Seek>(
    source: R,
    limits: &Limits,
    context: &OperationContext<'_>,
) -> Result<VerifiedArchive<R>> {
    verify_for(None, source, limits, context)
}

pub(crate) fn verify_for<R: Read + Seek>(
    catalog: Option<&crate::MaterialCatalog>,
    mut source: R,
    limits: &Limits,
    context: &OperationContext<'_>,
) -> Result<VerifiedArchive<R>> {
    context.tick("verify", "", 0)?;
    zip_guard::preflight(&mut source, limits)?;
    let (archive_sha256, archive_bytes) = hash_archive(&mut source, limits, context)?;
    let mut archive = open(source, limits)?;
    let ManifestPreview {
        manifest,
        manifest_sha256,
    } = preview(&mut archive, limits, catalog.is_some())?;
    if let Some(host) = catalog.filter(|_| !manifest.required_features.is_empty()) {
        host.preflight(&manifest)?;
    }
    if archive.len() != manifest.files.len() + 1 {
        return Err(Error::new(
            "file_set_mismatch",
            "verify",
            "undeclared or missing files",
        ));
    }
    let mut indices = BTreeMap::new();
    for i in 0..archive.len() {
        indices.insert(archive.by_index_data(i)?.name()?.into_owned(), i);
    }
    for file in &manifest.files {
        let i = *indices.get(&file.path).ok_or_else(|| {
            Error::new("missing_file", "verify", "declared file missing").at(&file.path)
        })?;
        let mut entry = archive.by_index_with_options(i, strict())?;
        if entry.size() != file.size {
            return Err(
                Error::new("size_mismatch", "verify", "ZIP and manifest sizes differ")
                    .at(&file.path),
            );
        }
        copy_checked(
            &mut entry,
            &mut std::io::sink(),
            &file.path,
            file.size,
            &file.sha256,
            context,
            "verify",
        )?;
    }
    let report = WriteReport {
        archive_sha256,
        manifest_sha256,
        archive_bytes,
        file_count: manifest.files.len() + 1,
        writer_profile: None,
    };
    Ok(VerifiedArchive {
        source: archive,
        manifest,
        report,
        indices,
    })
}

impl<R: Read + Seek> VerifiedArchive<R> {
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }
    pub fn report(&self) -> &WriteReport {
        &self.report
    }
    pub fn into_inner(self) -> R {
        self.source.into_inner()
    }
    /// Revalidates bytes on every read, protecting against mutation after verify.
    /// The sink may contain partial bytes on failure; hosts must stage before publish.
    pub fn copy_file<W: Write>(
        &mut self,
        path: &str,
        target: &mut W,
        context: &OperationContext<'_>,
    ) -> Result<()> {
        let file = self
            .manifest
            .files
            .iter()
            .find(|f| f.path == path)
            .ok_or_else(|| {
                Error::new("undeclared_file", "copy", "file is not a declared payload").at(path)
            })?;
        let mut entry = self
            .source
            .by_index_with_options(self.indices[path], strict())?;
        copy_checked(
            &mut entry,
            target,
            path,
            file.size,
            &file.sha256,
            context,
            "copy",
        )
    }
}

/// Writes and fully rereads the archive before returning success. Use an empty
/// seekable staging target: this function does not publish or rename files.
pub fn write<W: Read + Write + Seek>(
    target: W,
    manifest: &Manifest,
    sources: &mut dyn ArtifactSource,
    limits: &Limits,
    context: &OperationContext<'_>,
) -> Result<(W, WriteReport)> {
    write_for(None, target, manifest, sources, limits, context)
}

pub(crate) fn write_for<W: Read + Write + Seek>(
    catalog: Option<&crate::MaterialCatalog>,
    mut target: W,
    manifest: &Manifest,
    sources: &mut dyn ArtifactSource,
    limits: &Limits,
    context: &OperationContext<'_>,
) -> Result<(W, WriteReport)> {
    context.tick("write", "", 0)?;
    if target.seek(SeekFrom::End(0))? != 0 {
        return Err(Error::new(
            "nonempty_target",
            "write",
            "target must be empty",
        ));
    }
    let bytes = manifest.encode_for(limits, catalog.is_some())?;
    let normalized = Manifest::parse_for(&bytes, limits, catalog.is_some())?;
    if let Some(host) = catalog.filter(|_| !normalized.required_features.is_empty()) {
        host.preflight(&normalized)?;
    }
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(6))
        .last_modified_time(zip::DateTime::default())
        .system(zip::System::Unix)
        .unix_permissions(0o644);
    let mut writer = ZipWriter::new(target);
    writer.start_file("package.json", options)?;
    writer.write_all(&bytes)?;
    for file in &normalized.files {
        context.tick("write", &file.path, 0)?;
        writer.start_file(&file.path, options.large_file(file.size >= u32::MAX as u64))?;
        let mut source = sources.open(&file.path)?;
        copy_checked(
            source.as_mut(),
            &mut writer,
            &file.path,
            file.size,
            &file.sha256,
            context,
            "write",
        )?;
    }
    let mut output = writer.finish()?;
    output.flush()?;
    let verified = verify_for(catalog, output, limits, context)?;
    let mut report = verified.report.clone();
    report.writer_profile = Some(WRITER_PROFILE);
    Ok((verified.into_inner(), report))
}

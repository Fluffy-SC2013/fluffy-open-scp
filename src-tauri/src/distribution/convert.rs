//! Legacy community payloads (`.package` / `.egb`) packaged into SCMOD.
//! Packaging only: sources are never rewritten and nothing is ever deployed.
use super::*;
use base64::Engine;
use scmod::{ArtifactSource, Limits, Manifest, OperationContext, Sha256Digest};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
};

const MAX_SOURCES: usize = 512;
const MAX_GALLERY: usize = 32;
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_EGB_BYTES: u64 = 512 << 20;
const KINDS: [&str; 5] = ["building", "road", "map", "runtime", "mixed"];

/// Details are stable reason keys (`convert.*`) so hosts translate instead of parsing prose.
fn convert_error(detail: impl ToString) -> CommandError {
    CommandError::new("scmod_convert_error", detail.to_string())
}
/// Canonicalized Windows paths carry a verbatim prefix; strip it for display only.
pub(super) fn display(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
    }
}
fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}
fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}
fn regular_file(path: &Path) -> Result<PathBuf, CommandError> {
    if !path.is_absolute() {
        return Err(convert_error("convert.absolutePath"));
    }
    let meta = fs::symlink_metadata(path)
        .map_err(|_| convert_error(format!("convert.unreadableFile {}", file_name(path))))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(convert_error("convert.linkedFile"));
        }
    }
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(convert_error("convert.notAFile"));
    }
    fs::canonicalize(path)
        .map_err(|_| convert_error(format!("convert.unreadableFile {}", file_name(path))))
}
fn read_bounded(path: &Path, limit: u64, too_large: &str) -> Result<Vec<u8>, CommandError> {
    let unreadable = |e: std::io::Error| convert_error(format!("convert.unreadableFile {e}"));
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(unreadable)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() as u64 > limit {
        return Err(convert_error(too_large));
    }
    Ok(bytes)
}
fn digest_file(path: &Path) -> Result<(Sha256Digest, u64), CommandError> {
    let unreadable = |e: std::io::Error| convert_error(format!("convert.unreadableFile {e}"));
    let mut file = fs::File::open(path).map_err(unreadable)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut size = 0u64;
    loop {
        let read = file.read(&mut buffer).map_err(unreadable)?;
        if read == 0 {
            break;
        }
        size += read as u64;
        if size > Limits::default().max_file_bytes {
            return Err(convert_error("convert.fileTooLarge"));
        }
        hasher.update(&buffer[..read]);
    }
    Ok((
        Sha256Digest::try_from(format!("{:x}", hasher.finalize())).map_err(error)?,
        size,
    ))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacySource {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub sha256: String,
    pub size: u64,
}

/// Same gates as native publication: DBPF packages open, EGB saves parse.
/// Saves return their bytes so callers never read (and re-check) them twice.
fn payload(path: &Path) -> Result<(String, Option<Vec<u8>>), CommandError> {
    let named = |reason: &str| convert_error(format!("{reason} {}", file_name(path)));
    match extension(path).as_str() {
        "package" => dbpf::Package::open(path)
            .map_err(|_| named("convert.invalidPackage"))
            .map(|_| ("package".to_owned(), None)),
        "egb" => {
            let bytes = read_bounded(path, MAX_EGB_BYTES, "convert.fileTooLarge")?;
            openscp_sdk::save::Save::parse(&bytes, Default::default())
                .map_err(|_| named("convert.invalidSave"))?;
            Ok(("egb".to_owned(), Some(bytes)))
        }
        _ => Err(convert_error("convert.unsupportedFile")),
    }
}
pub(super) fn inspect(path: &Path) -> Result<LegacySource, CommandError> {
    let path = regular_file(path)?;
    let (kind, _) = payload(&path)?;
    let (sha256, size) = digest_file(&path)?;
    Ok(LegacySource {
        path: display(&path),
        name: file_name(&path),
        kind,
        sha256: sha256.to_string(),
        size,
    })
}

/// Same traversal bounds as the SCMOD folder scan: skip links, caches and build output.
pub(super) fn scan(path: &Path) -> Result<Vec<String>, CommandError> {
    let root = install::validate_directory(path)?;
    let mut queue = vec![(root, 0)];
    let mut result = Vec::new();
    let mut budget = 5000usize;
    while let Some((folder, depth)) = queue.pop() {
        for entry in fs::read_dir(folder).map_err(error)? {
            if budget == 0 {
                return Err(convert_error("convert.folderLimit"));
            }
            budget -= 1;
            let entry = entry.map_err(error)?;
            let meta = fs::symlink_metadata(entry.path()).map_err(error)?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    continue;
                }
            }
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir()
                && depth < 4
                && !matches!(
                    entry.file_name().to_str(),
                    Some(".git" | "node_modules" | "target")
                )
            {
                queue.push((entry.path(), depth + 1));
            } else if meta.is_file()
                && matches!(extension(&entry.path()).as_str(), "package" | "egb")
            {
                result.push(display(&entry.path()));
                if result.len() > MAX_SOURCES {
                    return Err(convert_error("convert.tooManySources"));
                }
            }
        }
    }
    result.sort();
    Ok(result)
}

/// Mirrors project presentation gates (8 MiB, 1..=4096 px, normalized PNG).
fn artwork(path: &Path) -> Result<(String, Vec<u8>), CommandError> {
    let path = regular_file(path)?;
    if !matches!(extension(&path).as_str(), "png" | "jpg" | "jpeg" | "webp") {
        return Err(convert_error("convert.unsupportedImage"));
    }
    let bytes = read_bounded(&path, MAX_IMAGE_BYTES as u64, "convert.imageTooLarge")?;
    // Check dimensions before decoding to bound allocation.
    let reader = image::ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|_| convert_error("convert.invalidImage"))?;
    let (w, h) = reader
        .into_dimensions()
        .map_err(|_| convert_error("convert.invalidImage"))?;
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return Err(convert_error("convert.imageDimensions"));
    }
    let png = sc_map::authored_artwork::normalize_png(&bytes)
        .map_err(|_| convert_error("convert.invalidImage"))?;
    if png.len() > MAX_IMAGE_BYTES {
        return Err(convert_error("convert.imageTooLarge"));
    }
    Ok((
        format!("assets/mod/{}.png", crate::mod_flow::digest(&png)),
        png,
    ))
}
/// Preview only; the build gate above decides what enters the archive.
pub(super) fn preview(path: &Path) -> Result<Value, CommandError> {
    let path = regular_file(path)?;
    let bytes = read_bounded(&path, MAX_IMAGE_BYTES as u64, "convert.imageTooLarge")?;
    let mime = match extension(&path).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => return Err(convert_error("convert.unsupportedImage")),
    };
    Ok(json!({"path":display(&path),
        "data":format!("data:{mime};base64,{}",base64::engine::general_purpose::STANDARD.encode(bytes))}))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GalleryInput {
    pub path: String,
    #[serde(default)]
    pub caption: BTreeMap<String, String>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertRequest {
    pub sources: Vec<String>,
    pub id: String,
    pub version: String,
    pub name: BTreeMap<String, String>,
    #[serde(default)]
    pub description: BTreeMap<String, String>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub gallery: Vec<GalleryInput>,
    #[serde(default)]
    pub destination: Option<String>,
}
fn localized(value: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    value
        .iter()
        .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .collect()
}
#[derive(Default)]
struct Sources {
    files: BTreeMap<String, PathBuf>,
    bytes: BTreeMap<String, Vec<u8>>,
}
impl ArtifactSource for Sources {
    fn open(&mut self, path: &str) -> scmod::Result<Box<dyn Read + '_>> {
        if let Some(bytes) = self.bytes.get(path) {
            return Ok(Box::new(Cursor::new(bytes.clone())));
        }
        let input = self
            .files
            .get(path)
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
        Ok(Box::new(fs::File::open(input)?))
    }
}

/// Byte-for-byte reuse of the published deployment contract: content-addressed
/// packages, `000_0_Map` priority naming, and the `export` new-save-import family.
pub(super) fn build(request: &ConvertRequest) -> Result<Value, CommandError> {
    if request.sources.is_empty() {
        return Err(convert_error("convert.noSources"));
    }
    if request.sources.len() > MAX_SOURCES {
        return Err(convert_error("convert.tooManySources"));
    }
    if request.gallery.len() > MAX_GALLERY {
        return Err(convert_error("convert.galleryLimit"));
    }
    if !scmod::manifest::validate_id(&request.id) {
        return Err(convert_error("convert.invalidId"));
    }
    let name = localized(&request.name);
    if name.is_empty() {
        return Err(convert_error("convert.nameRequired"));
    }
    let kind = request
        .kind
        .as_deref()
        .filter(|k| KINDS.contains(k))
        .unwrap_or("building");
    let mut files = vec![];
    let mut sources = Sources::default();
    let mut seen_paths = BTreeSet::new();
    let mut seen_packages = BTreeSet::new();
    let mut seen_names = BTreeSet::new();
    let mut save_members = vec![];
    let mut first = None;
    for source in &request.sources {
        let path = regular_file(Path::new(source))?;
        if first.is_none() {
            first = Some(path.clone());
        }
        if !seen_paths.insert(path.clone()) {
            continue;
        }
        let (source_kind, save_bytes) = payload(&path)?;
        if source_kind == "package" {
            let (digest, size) = digest_file(&path)?;
            // Identical bytes deploy to one content-addressed destination.
            if !seen_packages.insert(digest.to_string()) {
                continue;
            }
            let archive_path = format!("payload/packages/{}", digest.package_name());
            let priority = file_name(&path).starts_with("000_0_Map");
            files.push(json!({"path":archive_path,"size":size,"sha256":digest,"kind":"dbpf-package",
                "role":format!("{kind}-main"),"target":"game-data","install_policy":"resource-deploy",
                "naming_policy":if priority{"openscp.map-resource-priority-v1"}else{"content-addressed"}}));
            sources.files.insert(archive_path, path);
        } else {
            let bytes = save_bytes.unwrap_or_default();
            let name = file_name(&path);
            if !seen_names.insert(name.clone()) {
                return Err(convert_error(format!("convert.duplicateSave {name}")));
            }
            let archive_path = format!("payload/saves/export/{name}");
            files.push(json!({"path":archive_path,"size":bytes.len(),"sha256":Sha256Digest::of(&bytes),
                "kind":"egb","role":"save-member","target":"save-family","family_id":"export"}));
            save_members.push(archive_path.clone());
            sources.bytes.insert(archive_path, bytes);
        }
    }
    let mut images = BTreeSet::new();
    let mut add_image = |path: &str, sources: &mut Sources| -> Result<String, CommandError> {
        let (archive_path, bytes) = artwork(Path::new(path))?;
        if images.insert(archive_path.clone()) {
            files.push(json!({"path":archive_path,"sha256":Sha256Digest::of(&bytes),"size":bytes.len(),
                "kind":"image","role":"mod-presentation","target":"none"}));
            sources.bytes.insert(archive_path.clone(), bytes);
        }
        Ok(archive_path)
    };
    let mut gallery = vec![];
    for entry in &request.gallery {
        let path = add_image(&entry.path, &mut sources)?;
        // The manifest rejects duplicate gallery paths; identical bytes share one path.
        if gallery.iter().any(|image: &Value| image["path"] == path.as_str()) {
            return Err(convert_error(format!(
                "convert.duplicateImage {}",
                file_name(Path::new(&entry.path))
            )));
        }
        gallery.push(json!({"path":path,"caption":localized(&entry.caption)}));
    }
    let avatar = request
        .avatar
        .as_deref()
        .map(|p| add_image(p, &mut sources))
        .transpose()?;
    let mut kinds = vec![kind.to_owned()];
    if !save_members.is_empty() {
        kinds.push("save".into());
    }
    let mut spec = json!({"format":"openscp.distribution","format_version":1,"id":request.id.trim(),
        "version":request.version.trim(),"name":name,
        "authors":request.authors.iter().map(|a| a.trim()).filter(|a| !a.is_empty())
            .map(|a| json!({"name":a})).collect::<Vec<_>>(),
        "content_kinds":kinds,
        "runtime":{"game":{"id":"simcity-2013","platforms":["windows-x86"],
            "build_ids":["openscp-local-development"],"required_products":["base"]},"requires":[]},
        "files":files});
    if !save_members.is_empty() {
        spec["save_families"] =
            json!([{"family_id":"export","members":save_members,"install_policy":"new-save-import"}]);
    }
    let description = localized(&request.description);
    if !description.is_empty() {
        spec["description"] = json!(description);
    }
    if let Some(avatar) = avatar {
        spec["avatar"] = json!(avatar);
    }
    if !gallery.is_empty() {
        spec["gallery"] = json!(gallery);
    }
    let manifest: Manifest = serde_json::from_value(spec).map_err(error)?;
    let folder = match request
        .destination
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        Some(directory) => Some(install::validate_directory(Path::new(directory))?),
        None => None,
    }
    .or_else(|| first.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)))
    .ok_or_else(|| convert_error("convert.outputDirectory"))?;
    let staging = folder.join(format!(
        ".scmod-convert-{}-{}.tmp",
        std::process::id(),
        crate::asset_build_m1::events::now_ms()
    ));
    let target = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&staging)
        .map_err(|_| convert_error("convert.outputDirectory"))?;
    let outcome = (|| {
        let (mut target, report) = scmod::write(
            target,
            &manifest,
            &mut sources,
            &Limits::default(),
            &OperationContext::default(),
        )
        .map_err(|e| convert_error(format!("convert.writeFailed {e}")))?;
        target.flush().map_err(error)?;
        target.sync_all().map_err(error)?;
        drop(target);
        let path = folder.join(report.archive_sha256.archive_name());
        let verify = || {
            scmod::verify(
                fs::File::open(&path).map_err(error)?,
                &Limits::default(),
                &OperationContext::default(),
            )
            .map_err(error)
        };
        if path.exists() {
            // The name is the content hash; an existing file is only kept when it verifies.
            if verify()?.report().archive_sha256 != report.archive_sha256 {
                return Err(convert_error("convert.outputExists"));
            }
            fs::remove_file(&staging).map_err(error)?;
        } else {
            fs::rename(&staging, &path).map_err(|_| convert_error("convert.outputDirectory"))?;
        }
        // Readback gate: the published bytes must verify from disk, independent of the writer.
        if verify()?.report().archive_sha256 != report.archive_sha256 {
            return Err(convert_error("convert.readbackMismatch"));
        }
        Ok(json!({"path":display(&path),"sha256":report.archive_sha256.to_string(),
            "size":report.archive_bytes,"fileCount":report.file_count}))
    })();
    if outcome.is_err() {
        let _ = fs::remove_file(staging);
    }
    outcome
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn distribution_convert_inspect(path: String) -> Result<LegacySource, CommandError> {
    crate::host::spawn_blocking(move || inspect(Path::new(&path)))
        .await
        .map_err(error)?
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn distribution_convert_scan(path: String) -> Result<Vec<String>, CommandError> {
    crate::host::spawn_blocking(move || scan(Path::new(&path)))
        .await
        .map_err(error)?
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn distribution_convert_image(path: String) -> Result<Value, CommandError> {
    crate::host::spawn_blocking(move || preview(Path::new(&path)))
        .await
        .map_err(error)?
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn distribution_convert_build(request: ConvertRequest) -> Result<Value, CommandError> {
    crate::host::spawn_blocking(move || build(&request))
        .await
        .map_err(error)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use scmod::manifest::{ContentKind, FileKind, Target};

    fn fixture() -> (PathBuf, PathBuf) {
        static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("tmp/scmod-convert-tests-20261204")
            .join(format!(
                "{}-{}-{}",
                std::process::id(),
                crate::asset_build_m1::events::now_ms(),
                SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
        let sources = base.join("sources");
        let out = base.join("out");
        fs::create_dir_all(&sources).unwrap();
        fs::create_dir_all(&out).unwrap();
        (
            fs::canonicalize(sources).unwrap(),
            fs::canonicalize(out).unwrap(),
        )
    }
    fn package(instance: u32) -> Vec<u8> {
        dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
            dbpf::ResourceId {
                type_id: 1,
                group: 2,
                instance,
            },
            vec![1, 2, 3],
        )])
        .unwrap()
    }
    fn request(sources: &[PathBuf], out: &Path) -> ConvertRequest {
        let pair = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        ConvertRequest {
            sources: sources
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            id: "org.example.legacy".into(),
            version: "1.0.0".into(),
            name: [pair("zh-CN", "旧版模组"), pair("en-US", "Legacy"), pair("  ", "x")]
                .into_iter()
                .collect(),
            description: [pair("en-US", " A legacy mod ")].into_iter().collect(),
            authors: vec!["Ada".into(), " ".into()],
            kind: Some("mixed".into()),
            avatar: None,
            gallery: vec![],
            destination: Some(out.to_string_lossy().into_owned()),
        }
    }
    fn manifest_files(path: &Path) -> Vec<scmod::manifest::FileEntry> {
        verify(path).files
    }
    fn verify(path: &Path) -> Manifest {
        scmod::verify(
            fs::File::open(path).unwrap(),
            &Limits::default(),
            &OperationContext::default(),
        )
        .unwrap()
        .manifest()
        .clone()
    }

    #[test]
    fn legacy_conversion_keeps_bytes_declares_metadata_and_rereads_from_disk() {
        let (sources, out) = fixture();
        let plain = sources.join("legacy-mod.package");
        let map = sources.join("000_0_Map_legacy.package");
        let copy = sources.join("copy.package");
        fs::write(&plain, package(3)).unwrap();
        fs::write(&map, package(4)).unwrap();
        fs::copy(&plain, &copy).unwrap();
        let image = sources.join("avatar.png");
        image::RgbImage::from_pixel(4, 4, image::Rgb([8, 120, 254]))
            .save(&image)
            .unwrap();
        let shot = sources.join("shot.png");
        image::RgbImage::from_pixel(8, 4, image::Rgb([254, 120, 8]))
            .save(&shot)
            .unwrap();
        let mut request = request(&[plain.clone(), map.clone(), copy, plain.clone()], &out);
        request.avatar = Some(image.to_string_lossy().into_owned());
        request.gallery = vec![
            GalleryInput {
                path: shot.to_string_lossy().into_owned(),
                caption: [("en-US".to_owned(), "Overview".to_owned())].into_iter().collect(),
            },
            GalleryInput {
                path: image.to_string_lossy().into_owned(),
                caption: Default::default(),
            },
        ];
        let result = build(&request).unwrap();
        let path = Path::new(result["path"].as_str().unwrap());
        assert_eq!(path.parent().map(display), Some(display(&out)));
        let sha = result["sha256"].as_str().unwrap().to_owned();
        assert_eq!(
            path.file_name().and_then(|n| n.to_str()),
            Some(Sha256Digest::try_from(sha).unwrap().archive_name().as_str())
        );
        let entries = manifest_files(&path).len();
        assert_eq!(result["fileCount"], entries + 1, "payload entries plus package.json");
        assert_eq!(fs::read_dir(&out).unwrap().count(), 1, "no staging file remains");
        let manifest = verify(path);
        assert_eq!(manifest.id, "org.example.legacy");
        assert_eq!(manifest.name.len(), 2, "blank locales are dropped");
        assert_eq!(manifest.name["zh-CN"], "旧版模组");
        assert_eq!(manifest.description["en-US"], "A legacy mod");
        assert_eq!(manifest.authors.len(), 1, "blank authors are dropped");
        assert_eq!(manifest.authors[0].name, "Ada");
        assert_eq!(manifest.content_kinds, vec![ContentKind::Mixed]);
        assert_eq!(manifest.gallery.len(), 2);
        assert_eq!(manifest.gallery[0].caption["en-US"], "Overview");
        let packages: Vec<_> = manifest
            .files
            .iter()
            .filter(|f| f.target == Target::GameData)
            .collect();
        assert_eq!(packages.len(), 2, "identical packages collapse into one");
        let standard = packages
            .iter()
            .find(|f| f.naming_policy.as_deref() == Some("content-addressed"))
            .unwrap();
        assert_eq!(
            standard.sha256.as_str(),
            crate::mod_flow::digest(&fs::read(&plain).unwrap()),
            "package bytes are reused, never re-encoded"
        );
        let priority = packages
            .iter()
            .find(|f| f.naming_policy.as_deref() == Some("openscp.map-resource-priority-v1"))
            .unwrap();
        assert_eq!(priority.sha256.as_str(), crate::mod_flow::digest(&package(4)));
        assert_eq!(
            manifest
                .files
                .iter()
                .filter(|f| f.kind == FileKind::Image)
                .count(),
            2,
            "avatar and the distinct screenshot are declared once each"
        );
        assert_eq!(manifest.avatar.as_deref(), Some(manifest.gallery[1].path.as_str()));
        let mut duplicated = request.clone();
        duplicated.gallery = vec![request.gallery[0].clone(), request.gallery[0].clone()];
        assert!(build(&duplicated)
            .unwrap_err()
            .message
            .starts_with("convert.duplicateImage"));
        // Same inputs republish to the same content-addressed archive without overwriting.
        let again = build(&request).unwrap();
        assert_eq!(again["sha256"], result["sha256"]);
        assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
    }

    #[test]
    fn legacy_conversion_rejects_non_payloads_and_invalid_metadata_before_writing() {
        let (sources, out) = fixture();
        let text = sources.join("readme.txt");
        fs::write(&text, "nope").unwrap();
        let broken = sources.join("broken.package");
        fs::write(&broken, b"not a dbpf").unwrap();
        let valid = sources.join("ok.package");
        fs::write(&valid, package(5)).unwrap();
        for (path, reason) in [
            (text.as_path(), "convert.unsupportedFile"),
            (broken.as_path(), "convert.invalidPackage"),
            (sources.as_path(), "convert.notAFile"),
        ] {
            assert!(
                inspect(path).unwrap_err().message.starts_with(reason),
                "{}",
                path.display()
            );
        }
        assert!(inspect(Path::new("relative.package"))
            .unwrap_err()
            .message
            .contains("convert.absolutePath"));
        assert_eq!(inspect(&valid).unwrap().kind, "package");
        for (sources, id, name, reason) in [
            (vec![valid.clone()], "No Dots", true, "convert.invalidId"),
            (vec![valid.clone()], "org.example.legacy", false, "convert.nameRequired"),
            (vec![text.clone()], "org.example.legacy", true, "convert.unsupportedFile"),
        ] {
            let mut request = request(&sources, &out);
            request.id = id.into();
            if !name {
                request.name.clear();
            }
            assert!(
                build(&request).unwrap_err().message.starts_with(reason),
                "{reason}"
            );
        }
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0, "a rejected request writes nothing");
    }
}

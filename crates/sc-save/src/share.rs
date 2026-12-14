//! Capture one closed region. Its original metadata may contain player identifiers.
use crate::{
    Save,
    metadata::{RegionSummary, SnapshotName},
};
pub use scmod;
use scmod::{
    Sha256Digest,
    manifest::{FileEntry, FileKind, Target},
};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read, Seek, Write},
    path::Path,
};

pub const NATIVE_8K: &str = "org.openscp.native-8k";
const PREFIX: &str = "payload/saves/region/";
const MAX_FILES: usize = 4096;
const MAX_BYTES: usize = 512 << 20;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Save(#[from] crate::Error),
    #[error(transparent)]
    Archive(#[from] scmod::Error),
    #[error("save.share.invalid: {0}")]
    Invalid(&'static str),
}

struct Files(BTreeMap<String, Vec<u8>>);
impl scmod::ArtifactSource for Files {
    fn open(&mut self, path: &str) -> scmod::Result<Box<dyn Read + '_>> {
        Ok(Box::new(
            self.0
                .get(path)
                .ok_or(io::Error::from(io::ErrorKind::NotFound))?
                .as_slice(),
        ))
    }
}

/// Snapshot of a single family. Later filesystem changes cannot affect the archive.
pub struct RegionArchive {
    summary: RegionSummary,
    files: Files,
    entries: Vec<FileEntry>,
    environments: BTreeSet<u32>,
    initial_tick_offsets: Vec<String>,
}

fn regular(path: &Path) -> Result<fs::Metadata, Error> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(Error::Invalid("reparse point"));
        }
    }
    if meta.is_symlink() || !(meta.is_file() || meta.is_dir()) {
        return Err(Error::Invalid("link or special file"));
    }
    Ok(meta)
}

fn decimal(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}
fn classify(path: &str) -> Result<FileKind, Error> {
    if path == "misc/MetaData" {
        return Ok(FileKind::SaveMetadata);
    }
    if let Some((id, n)) = path
        .strip_prefix("SLDelta")
        .and_then(|s| s.strip_suffix(".mfs"))
        .and_then(|s| s.split_once('_'))
        && decimal(id)
        && decimal(n)
    {
        return Ok(FileKind::SaveDelta);
    }
    if let Some((slot, name)) = path.split_once('/')
        && decimal(slot)
    {
        if SnapshotName::parse(name).is_ok() {
            return Ok(FileKind::Egb);
        }
        if name
            .strip_prefix("0x")
            .is_some_and(|id| id.len() == 8 && id.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            return Ok(FileKind::Opaque);
        }
    }
    Err(Error::Invalid("unexpected family member"))
}

fn inventory(root: &Path) -> Result<BTreeMap<String, (u64, std::time::SystemTime)>, Error> {
    let mut items = BTreeMap::new();
    let mut dirs = vec![String::new()];
    let mut count = 0;
    while let Some(dir) = dirs.pop() {
        for file in fs::read_dir(root.join(&dir))? {
            count += 1;
            if count > MAX_FILES {
                return Err(Error::Invalid("family entry limit"));
            }
            let file = file?;
            let name = file
                .file_name()
                .into_string()
                .map_err(|_| Error::Invalid("filename"))?;
            let m = regular(&file.path())?;
            if m.is_dir() {
                if !dir.is_empty() || !(name == "misc" || decimal(&name)) {
                    return Err(Error::Invalid("unexpected subdirectory"));
                }
                dirs.push(name);
            } else {
                let key = if dir.is_empty() {
                    name
                } else {
                    format!("{dir}/{name}")
                };
                classify(&key)?;
                items.insert(key, (m.len(), m.modified()?));
            }
        }
    }
    Ok(items)
}

impl RegionArchive {
    pub fn summary(&self) -> &RegionSummary {
        &self.summary
    }
    /// City environment IDs requiring the 8 km capability, not region IDs.
    pub fn native_environments(&self) -> &BTreeSet<u32> {
        &self.environments
    }
    pub fn entries(&self) -> &[FileEntry] {
        &self.entries
    }
    /// Initial (filename and metadata tick zero) snapshots carrying a nonzero bootstrap tick.
    pub fn initial_tick_offsets(&self) -> &[String] {
        &self.initial_tick_offsets
    }

    pub fn read(root: &Path) -> Result<Self, Error> {
        for path in root.ancestors().filter(|p| !p.as_os_str().is_empty()) {
            regular(path)?;
        }
        let before = inventory(root)?;
        let mut files = Files(BTreeMap::new());
        let mut entries = Vec::new();
        let mut total = 0;
        for (relative, &(len, _)) in &before {
            if len > 128 << 20 || len as usize > MAX_BYTES - total {
                return Err(Error::Invalid("family byte limit"));
            }
            total += len as usize;
            let source = root.join(relative);
            regular(&source)?;
            let mut bytes = Vec::new();
            fs::File::open(source)?
                .take(len + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() != len as usize {
                return Err(Error::Invalid("family changed"));
            }
            if bytes.starts_with(b"MZ")
                || bytes.starts_with(b"#!")
                || bytes.starts_with(b"\x7fELF")
                || matches!(
                    bytes.get(..4),
                    Some(
                        [0xfe, 0xed, 0xfa, 0xce | 0xcf]
                            | [0xce | 0xcf, 0xfa, 0xed, 0xfe]
                            | [0xca, 0xfe, 0xba, 0xbe]
                    )
                )
            {
                return Err(Error::Invalid("active file"));
            }
            let path = format!("{PREFIX}{relative}");
            entries.push(FileEntry {
                path: path.clone(),
                sha256: Sha256Digest::of(&bytes),
                size: len,
                kind: classify(relative)?,
                role: "save".into(),
                target: Target::SaveFamily,
                install_policy: None,
                naming_policy: None,
                family_id: Some("region".into()),
            });
            files.0.insert(path, bytes);
        }
        if inventory(root)? != before {
            return Err(Error::Invalid("family changed"));
        }
        let meta = files
            .0
            .get("payload/saves/region/misc/MetaData")
            .ok_or(Error::Invalid("missing metadata"))?;
        let summary = RegionSummary::parse(meta, 4 << 20, 1024)?;
        let mut environments = BTreeSet::new();
        let mut slots = BTreeSet::new();
        let mut initial_tick_offsets = Vec::new();
        for file in entries.iter().filter(|f| f.kind == FileKind::Egb) {
            let (slot, name) = file.path[PREFIX.len()..]
                .split_once('/')
                .ok_or(Error::Invalid("slot"))?;
            let uid = slot.parse::<u64>().map_err(|_| Error::Invalid("slot"))?;
            let save = Save::parse(&files.0[&file.path], Default::default())?;
            let snapshot = save.inspect()?;
            let tick = SnapshotName::parse(name)?.ticks;
            if tick != u64::from(snapshot.header.ticks) {
                if tick != 0
                    || !summary
                        .cities
                        .iter()
                        .any(|c| c.slot_uid == uid && c.ticks == Some(0))
                {
                    return Err(Error::Invalid("snapshot ticks"));
                }
                initial_tick_offsets.push(file.path.clone());
            }
            slots.insert(uid);
            // Slot zero is the region simulation. Other non-city boxes are not city grids.
            if uid == 0 {
                continue;
            }
            if !summary.original["boxes"].as_array().is_some_and(|boxes| {
                boxes
                    .iter()
                    .any(|b| b["uid"] == uid || b["uid"].as_str() == Some(slot))
            }) {
                return Err(Error::Invalid("unregistered slot"));
            }
            if !summary.cities.iter().any(|c| c.slot_uid == uid) {
                continue;
            }
            if snapshot.maps.iter().any(|m| m.side == 512) {
                if snapshot.header.environment == 0 || snapshot.maps.iter().any(|m| m.side != 512) {
                    return Err(Error::Invalid("ambiguous 8 km grid"));
                }
                environments.insert(snapshot.header.environment);
            }
        }
        if !slots.contains(&0)
            || summary
                .cities
                .iter()
                .any(|c| c.has_simulated == Some(true) && !slots.contains(&c.slot_uid))
        {
            return Err(Error::Invalid("missing snapshot"));
        }
        Ok(Self {
            summary,
            files,
            entries,
            environments,
            initial_tick_offsets,
        })
    }

    /// Install as a new region only. Hosts choose a stable SCMOD identity and explicit game requirements.
    pub fn manifest(
        &self,
        id: &str,
        version: &str,
        name: &str,
        game: scmod::manifest::Game,
    ) -> Result<scmod::Manifest, Error> {
        let requires = if self.environments.is_empty() {
            json!([])
        } else {
            json!([{"id":NATIVE_8K,"version":">=1.0.0 <2.0.0"}])
        };
        let m = json!({"format":"openscp.distribution","format_version":1,"id":id,"version":version,
            "name":{"zh-CN":name,"en-US":name},"content_kinds":["save"],"runtime":{"game":game,"requires":requires},
            "files":self.entries,"save_families":[{"family_id":"region","install_policy":"new-save-import",
            "members":self.entries.iter().map(|e|&e.path).collect::<Vec<_>>(),"region_id":self.summary.region_id.map(|v|v.to_string())}],
            "extensions":{"org.openscp.save-map":{"template":self.summary.template_name,"native_environments":self.environments}}});
        Ok(scmod::Manifest::from_slice(
            &m.to_string().into_bytes(),
            &Default::default(),
        )?)
    }
    pub fn write<W: Read + Write + Seek>(
        &mut self,
        target: W,
        id: &str,
        version: &str,
        name: &str,
        game: scmod::manifest::Game,
    ) -> Result<(W, scmod::WriteReport), Error> {
        let manifest = self.manifest(id, version, name, game)?;
        Ok(scmod::write(
            target,
            &manifest,
            &mut self.files,
            &Default::default(),
            &Default::default(),
        )?)
    }
}

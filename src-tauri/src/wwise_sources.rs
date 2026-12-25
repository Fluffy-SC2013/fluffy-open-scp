//! Structure-bank source listing for the audio preview.
//!
//! Retail SimCity splits a Wwise bank across three storage parts:
//!
//! - a **structure bank** (`BKHD + HIRC + STID`, no `DATA`) that holds events,
//!   Sounds and MusicTracks. Its `STID` chunk lists the companion media banks
//!   by bank ID (`Eco_Crime` → `Eco_Crime_MEDIA`, `Core_MEDIA`, …);
//! - **companion media banks** (`BKHD + DIDX + DATA`, no `HIRC`) holding the
//!   embedded WEM files;
//! - **streamed media**, stored as standalone WEM resources in the stream
//!   packages (`SimCity_Audio_Streams`, `SimCity_Audio_MusicStreams`, EP1).
//!
//! `wwise::WwiseBankData` only accepts a bank that carries its own `DATA`, so it
//! reports `MissingData` for every structure bank. This module enumerates the
//! sources of such a bank and locates each one's media. Nothing is decoded
//! here: the preview replays the located `{packageId, tgi, mediaId}` through the
//! unchanged export command, and `wwise::WwiseBankData` stays as it is.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use dbpf::{Package, ResourceId};
use serde::Serialize;

use crate::package_service::{PackageManager, PackageError, TgiDto, RESOURCE_DECOMPRESSED_MAX};

/// Streamed WEM resource type the export path decodes; other stream types are reported, not located.
pub const STREAM_AUDIO_TYPE: u32 = 0x0D9E_5710;
/// Retail audio packages opened on demand when streamed media is not found in
/// the packages the user already opened.
const RETAIL_AUDIO_DEPENDENCIES: [&str; 5] = [
    "SimCity_Audio_Streams.package",
    "SimCity_Audio_MusicStreams.package",
    "SimCityDataEP1.package",
    "SimCity_Audio_Banks.package",
    "SimCity_Audio_SpeechBanks.package",
];
const BANK_TYPE: u32 = sc_audio::bank::BANK_TYPE;
const OBJECT_SOUND: u8 = 2;
const OBJECT_MUSIC_TRACK: u8 = 11;
/// Wwise codec sources backed by a media file (PCM, Vorbis). Every other source
/// plugin synthesises audio and has no media to preview.
const MEDIA_PLUGINS: [u32; 2] = [0x0001_0001, 0x0004_0001];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WwiseStorage {
    Embedded,
    Streamed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WwiseSourceState {
    /// Located; `location` is set.
    Ready,
    /// Plugin-synthesised source: there is no media file by design.
    Generated,
    /// The media file was not found in the opened or retail audio packages.
    Missing,
    /// A stream type the export path does not decode.
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WwiseLocation {
    pub package_id: u64,
    /// File name of the package holding the media.
    pub package: String,
    /// Resource to export from: the bank for embedded media, the WEM itself for a stream.
    pub tgi: TgiDto,
    /// DIDX entry inside `tgi` for embedded media; `None` for a standalone WEM.
    pub media_id: Option<u32>,
    /// Size of the WEM in bytes.
    pub size: u32,
    /// Name of the companion media bank, when the structure bank declares one.
    pub bank: Option<String>,
    /// Number of searched packages that carry the same media.
    pub candidates: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WwiseSource {
    pub source_id: u32,
    /// First object referencing the media; `0` for a media bank's DIDX entry.
    pub object_id: u32,
    /// Wwise object type of `object_id` (2 Sound, 11 MusicTrack); `0` for DIDX entries.
    pub object_kind: u8,
    /// Number of objects referencing the media.
    pub references: u32,
    pub storage: WwiseStorage,
    pub state: WwiseSourceState,
    pub location: Option<WwiseLocation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WwiseBankReport {
    #[serde(flatten)]
    pub bank: crate::wwise::WwiseBank,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<WwiseSource>>,
    /// Developer-facing notes about media that could not be located.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub diagnostics: Vec<String>,
}

/// Lists the playable media of a BKHD resource. A bank with its own `DATA` keeps
/// reporting its DIDX index; a structure bank reports its located sources.
pub(crate) fn read_bank(
    data: &[u8],
    package: &Package,
    package_id: u64,
    tgi: ResourceId,
    manager: &PackageManager,
    store: &sc_store::Store,
) -> Result<WwiseBankReport, PackageError> {
    match crate::wwise::WwiseBankData::parse(data) {
        Ok(parsed) => {
            let carriers = manager
                .all_packages_with_ids()?
                .into_iter()
                .filter(|(_, open)| open.entry(tgi).is_some())
                .count();
            Ok(media_bank_report(
                &parsed.bank,
                package,
                package_id,
                tgi,
                carriers,
            ))
        }
        Err(crate::wwise::WwiseError::MissingData) => {
            structure_bank_report(data, package, package_id, manager, store)
        }
        Err(error) => Err(error.into()),
    }
}

fn media_bank_report(
    bank: &crate::wwise::WwiseBank,
    package: &Package,
    package_id: u64,
    tgi: ResourceId,
    carriers: usize,
) -> WwiseBankReport {
    let sources = bank
        .media
        .iter()
        .map(|media| WwiseSource {
            source_id: media.id,
            object_id: 0,
            object_kind: 0,
            references: 1,
            storage: WwiseStorage::Embedded,
            state: WwiseSourceState::Ready,
            location: Some(WwiseLocation {
                package_id,
                package: file_name(package.path()),
                tgi: tgi.into(),
                media_id: Some(media.id),
                size: media.size,
                bank: None,
                candidates: carriers,
            }),
        })
        .collect();
    WwiseBankReport {
        bank: bank.clone(),
        sources: Some(sources),
        diagnostics: Vec::new(),
    }
}

fn structure_bank_report(
    data: &[u8],
    package: &Package,
    package_id: u64,
    manager: &PackageManager,
    store: &sc_store::Store,
) -> Result<WwiseBankReport, PackageError> {
    let bank = enumerate(data)?;
    let mut lookup = ManagerLookup::new(manager, store, package, package_id)?;
    let mut diagnostics = Vec::new();
    let sources = resolve(&bank, &mut lookup, &mut diagnostics)?;
    diagnostics.extend(lookup.diagnostics);
    Ok(WwiseBankReport {
        bank: crate::wwise::WwiseBank {
            version: Some(bank.version),
            media: Vec::new(),
            data_size: 0,
        },
        sources: Some(sources),
        diagnostics,
    })
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum MediaKey {
    Embedded { source_id: u32 },
    Streamed { file_id: u32, plugin: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SourceRef {
    key: MediaKey,
    source_id: u32,
    plugin: u32,
    object_id: u32,
    object_kind: u8,
    references: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StructureBank {
    version: u32,
    /// `STID` bank names in file order: (bank ID, name).
    companions: Vec<(u32, String)>,
    /// Unique media, MusicTracks first and then Sounds, each in first-seen order.
    sources: Vec<SourceRef>,
}

fn invalid(message: impl Into<String>) -> PackageError {
    PackageError::InvalidArgument(message.into())
}

/// `STID` of a v65 bank: `u32` marker, `u32` count, then `{ u32 bank ID, u8 length, name }`.
fn stid_bank_names(bank: &sc_audio::bank::Bank) -> Result<Vec<(u32, String)>, PackageError> {
    let Some(chunk) = bank.chunks.iter().find(|chunk| &chunk.tag == b"STID") else {
        return Ok(Vec::new());
    };
    let data = &chunk.data;
    if data.len() < 8 {
        return Err(invalid("Wwise SoundBank has a truncated STID chunk"));
    }
    let count = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    let mut names = Vec::new();
    let mut offset = 8;
    for _ in 0..count {
        let (Some(id), Some(&length)) = (
            data.get(offset..offset + 4),
            data.get(offset + 4),
        ) else {
            break;
        };
        offset += 5;
        let Some(name) = data.get(offset..offset + usize::from(length)) else {
            break;
        };
        offset += usize::from(length);
        names.push((
            u32::from_le_bytes(id.try_into().unwrap()),
            String::from_utf8_lossy(name).into_owned(),
        ));
    }
    Ok(names)
}

#[derive(Default)]
struct SourceTable {
    index: HashMap<MediaKey, usize>,
    music: Vec<SourceRef>,
    sounds: Vec<SourceRef>,
}

impl SourceTable {
    fn push(&mut self, source: &sc_audio::bank::Source, object_id: u32, object_kind: u8) {
        let key = if source.stream == 0 {
            MediaKey::Embedded {
                source_id: source.source_id,
            }
        } else {
            MediaKey::Streamed {
                file_id: source.file_id,
                plugin: source.plugin,
            }
        };
        if let Some(&slot) = self.index.get(&key) {
            let existing = if slot < self.music.len() {
                &mut self.music[slot]
            } else {
                &mut self.sounds[slot - self.music.len()]
            };
            existing.references += 1;
            return;
        }
        self.index.insert(key, self.music.len() + self.sounds.len());
        let entry = SourceRef {
            key,
            source_id: source.source_id,
            plugin: source.plugin,
            object_id,
            object_kind,
            references: 1,
        };
        if object_kind == OBJECT_MUSIC_TRACK {
            self.music.push(entry);
        } else {
            self.sounds.push(entry);
        }
    }

    fn into_list(self) -> Vec<SourceRef> {
        self.music.into_iter().chain(self.sounds).collect()
    }
}

fn bank_version(data: &[u8]) -> Result<u32, PackageError> {
    match data.get(0..12) {
        Some(header) if &header[0..4] == b"BKHD" => {
            Ok(u32::from_le_bytes(header[8..12].try_into().unwrap()))
        }
        _ => Err(invalid("Wwise SoundBank has no BKHD chunk")),
    }
}

fn enumerate(data: &[u8]) -> Result<StructureBank, PackageError> {
    let bank = sc_audio::bank::Bank::parse(data)
        .map_err(|error| invalid(format!("unsupported Wwise SoundBank: {error}")))?;
    let companions = stid_bank_names(&bank)?;
    let mut table = SourceTable::default();
    for kind in [OBJECT_MUSIC_TRACK, OBJECT_SOUND] {
        for object in bank.objects.iter().filter(|object| object.kind == kind) {
            let described = bank
                .describe(object)
                .map_err(|error| invalid(format!("unsupported Wwise SoundBank: {error}")))?;
            for source in &described.sources {
                table.push(source, object.id, kind);
            }
        }
    }
    Ok(StructureBank {
        version: bank_version(data)?,
        companions,
        sources: table.into_list(),
    })
}

struct Companion {
    package_id: u64,
    package: String,
    tgi: ResourceId,
    media: Vec<crate::wwise::WwiseMediaEntry>,
    candidates: usize,
}

/// Search scope for media. The previewed package comes first, then ascending
/// package ID, so the result never depends on hash iteration order.
struct Scope {
    packages: Vec<(u64, Arc<Package>)>,
    companions: HashMap<u32, Option<Companion>>,
}

fn bank_entry(package: &Package, bank_id: u32) -> Option<&dbpf::IndexEntry> {
    package
        .entries()
        .iter()
        .find(|entry| entry.id.type_id == BANK_TYPE && entry.id.instance == bank_id)
}

impl Scope {
    fn replace(&mut self, packages: Vec<(u64, Arc<Package>)>) {
        self.packages = packages;
        self.companions.clear();
    }

    fn companion(&mut self, bank_id: u32) -> Option<&Companion> {
        if !self.companions.contains_key(&bank_id) {
            let found = self.locate_companion(bank_id);
            self.companions.insert(bank_id, found);
        }
        self.companions.get(&bank_id).and_then(Option::as_ref)
    }

    /// The first package carrying `bank_id` as a media bank; a structure bank
    /// of the same ID has no `DATA` and is skipped.
    fn locate_companion(&self, bank_id: u32) -> Option<Companion> {
        let carriers = self
            .packages
            .iter()
            .filter(|(_, package)| bank_entry(package, bank_id).is_some())
            .count();
        let (package_id, package, entry) = self.packages.iter().find_map(|(id, package)| {
            bank_entry(package, bank_id).map(|entry| (*id, package, entry))
        })?;
        if u64::from(entry.decompressed_size) > RESOURCE_DECOMPRESSED_MAX {
            return None;
        }
        let data = package.read(entry).ok()?;
        let media = crate::wwise::WwiseBankData::parse(&data).ok()?.bank.media;
        Some(Companion {
            package_id,
            package: file_name(package.path()),
            tgi: entry.id,
            media,
            candidates: carriers,
        })
    }

    fn stream(&self, key: ResourceId) -> Option<WwiseLocation> {
        let mut hits = self.packages.iter().filter_map(|(id, package)| {
            let entry = package.entry(key)?;
            (u64::from(entry.decompressed_size) <= RESOURCE_DECOMPRESSED_MAX)
                .then(|| (*id, package, entry))
        });
        let (package_id, package, entry) = hits.next()?;
        Some(WwiseLocation {
            package_id,
            package: file_name(package.path()),
            tgi: entry.id.into(),
            media_id: None,
            size: entry.decompressed_size,
            bank: None,
            candidates: 1 + hits.count(),
        })
    }
}

/// Search scope for media, extended on demand with dependency packages.
trait MediaLookup {
    /// Packages in priority order: the previewed package first.
    fn packages(&mut self) -> Result<Vec<(u64, Arc<Package>)>, PackageError>;
    /// Registers one more dependency package that may hold unresolved media.
    /// Returns whether the scope grew.
    fn extend(&mut self) -> Result<bool, PackageError>;
}

struct ManagerLookup<'a> {
    manager: &'a PackageManager,
    anchor: u64,
    dependencies: Vec<PathBuf>,
    diagnostics: Vec<String>,
}

impl<'a> ManagerLookup<'a> {
    fn new(
        manager: &'a PackageManager,
        store: &sc_store::Store,
        anchor: &Package,
        anchor_id: u64,
    ) -> Result<Self, PackageError> {
        Ok(Self {
            manager,
            anchor: anchor_id,
            dependencies: retail_dependencies(manager, store, anchor)?,
            diagnostics: Vec::new(),
        })
    }
}

impl MediaLookup for ManagerLookup<'_> {
    fn packages(&mut self) -> Result<Vec<(u64, Arc<Package>)>, PackageError> {
        let mut packages = self.manager.all_packages_with_ids()?;
        packages.sort_by_key(|(id, _)| (*id != self.anchor, *id));
        Ok(packages)
    }

    fn extend(&mut self) -> Result<bool, PackageError> {
        while let Some(path) = self.dependencies.pop() {
            if self.manager.is_path_open(&path) {
                continue;
            }
            match self.manager.open_reusable(&path) {
                Ok(_) => return Ok(true),
                Err(error) => {
                    let stop = matches!(error, PackageError::PackageLimitExceeded(_));
                    self.diagnostics
                        .push(format!("{}: {error}", path.display()));
                    if stop {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(false)
    }
}

/// Retail audio packages that may hold streamed media or companion banks: next
/// to the previewed package, next to any opened package inside a `SimCityData`
/// directory, and in the configured game data directory.
fn retail_dependencies(
    manager: &PackageManager,
    store: &sc_store::Store,
    anchor: &Package,
) -> Result<Vec<PathBuf>, PackageError> {
    fn push(directories: &mut Vec<PathBuf>, directory: Option<&Path>) {
        let Some(directory) = directory else {
            return;
        };
        let canonical = fs::canonicalize(directory).unwrap_or_else(|_| directory.to_path_buf());
        if !directories.contains(&canonical) {
            directories.push(canonical);
        }
    }
    let mut directories: Vec<PathBuf> = Vec::new();
    if let Some(directory) = anchor.path().parent() {
        push(&mut directories, Some(directory));
    }
    for (_, package) in manager.all_packages_with_ids()? {
        let mut directory = package.path().parent();
        while let Some(current) = directory {
            let data_dir = current
                .file_name()
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("SimCityData"));
            if data_dir {
                push(&mut directories, Some(current));
                break;
            }
            directory = current.parent();
        }
    }
    if let Ok(Some(settings)) = store.app_settings()
        && let Some(game_data_path) = settings.game_data_path
    {
        push(&mut directories, Some(Path::new(&game_data_path)));
    }
    Ok(directories
        .iter()
        .flat_map(|directory| {
            RETAIL_AUDIO_DEPENDENCIES
                .iter()
                .map(move |name| directory.join(name))
        })
        .filter(|path| path.is_file())
        .collect())
}

fn resolve_one(bank: &StructureBank, scope: &mut Scope, reference: &SourceRef) -> WwiseSource {
    let streamed = matches!(reference.key, MediaKey::Streamed { .. });
    let mut source = WwiseSource {
        source_id: reference.source_id,
        object_id: reference.object_id,
        object_kind: reference.object_kind,
        references: reference.references,
        storage: if streamed {
            WwiseStorage::Streamed
        } else {
            WwiseStorage::Embedded
        },
        state: WwiseSourceState::Missing,
        location: None,
    };
    if !MEDIA_PLUGINS.contains(&reference.plugin) {
        source.state = WwiseSourceState::Generated;
        return source;
    }
    match reference.key {
        MediaKey::Streamed { file_id, plugin } => {
            let key = sc_audio::bank::stream_resource_key(file_id, plugin);
            if key.type_id != STREAM_AUDIO_TYPE {
                source.state = WwiseSourceState::Unsupported;
            } else if let Some(location) = scope.stream(key) {
                source.location = Some(location);
                source.state = WwiseSourceState::Ready;
            }
        }
        MediaKey::Embedded { source_id } => {
            // Companions in STID order; the structure bank names itself too, but
            // it carries no DATA, so that entry never matches.
            for (bank_id, name) in &bank.companions {
                let Some(companion) = scope.companion(*bank_id) else {
                    continue;
                };
                if let Some(media) = companion.media.iter().find(|media| media.id == source_id) {
                    source.location = Some(WwiseLocation {
                        package_id: companion.package_id,
                        package: companion.package.clone(),
                        tgi: companion.tgi.into(),
                        media_id: Some(media.id),
                        size: media.size,
                        bank: Some(name.clone()),
                        candidates: companion.candidates,
                    });
                    source.state = WwiseSourceState::Ready;
                    break;
                }
            }
        }
    }
    source
}

fn resolve_all(bank: &StructureBank, scope: &mut Scope) -> Vec<WwiseSource> {
    bank.sources
        .iter()
        .map(|reference| resolve_one(bank, scope, reference))
        .collect()
}

fn resolve(
    bank: &StructureBank,
    lookup: &mut dyn MediaLookup,
    diagnostics: &mut Vec<String>,
) -> Result<Vec<WwiseSource>, PackageError> {
    let mut scope = Scope {
        packages: Vec::new(),
        companions: HashMap::new(),
    };
    scope.replace(lookup.packages()?);
    let mut sources = resolve_all(bank, &mut scope);
    let missing_stream = |source: &WwiseSource| {
        source.storage == WwiseStorage::Streamed && source.state == WwiseSourceState::Missing
    };
    // Embedded media only lives in companion banks, which ship beside the
    // structure bank; only streams justify opening another package.
    while sources.iter().any(missing_stream) && lookup.extend()? {
        scope.replace(lookup.packages()?);
        sources = resolve_all(bank, &mut scope);
    }
    let missing = sources
        .iter()
        .filter(|source| source.state == WwiseSourceState::Missing)
        .count();
    if missing > 0 {
        diagnostics.push(format!(
            "{missing} media file(s) were not found in the opened or retail audio packages"
        ));
    }
    Ok(sources)
}

#[cfg(test)]
#[path = "wwise_sources_tests.rs"]
mod tests;

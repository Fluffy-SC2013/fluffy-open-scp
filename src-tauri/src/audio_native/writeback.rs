use super::{Scratch, error, output_path, read_bounded};
use crate::{activity::CommandError, package_service::TgiDto};
use dbpf::{OverlayEntry, Package, ResourceId};
use sc_audio::{
    bank::{BANK_TYPE, Bank},
    clip::MusicClip,
    references::{BindingEdit, patch},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaReplacement {
    pub media_id: u32,
    pub wem_path: String,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClipEdit {
    pub track_id: u32,
    pub index: usize,
    pub clip: MusicClip,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BankEdit {
    pub tgi: TgiDto,
    pub replacements: Vec<MediaReplacement>,
    pub clips: Vec<ClipEdit>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PropertyEdit {
    pub tgi: TgiDto,
    pub bindings: Vec<BindingEdit>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BankImport {
    pub tgi: TgiDto,
    pub path: String,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BankRegistration {
    pub tgi: TgiDto,
    pub bank_ids: Vec<u32>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WriteRequest {
    pub package_path: String,
    pub output_path: String,
    pub expected_sha256: String,
    pub banks: Vec<BankEdit>,
    pub properties: Vec<PropertyEdit>,
    #[serde(default)]
    pub imports: Vec<BankImport>,
    #[serde(default)]
    pub registrations: Vec<BankRegistration>,
    /// Explicit dependencies provide event definitions; never written or selected by priority.
    pub dependency_packages: Vec<String>,
    #[serde(default)]
    pub overlay_only: bool,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteResult {
    pub output_path: String,
    pub sha256: String,
    pub changed_resources: usize,
    pub total_resources: usize,
    pub validation: String,
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn audio_write_package(request: WriteRequest) -> Result<WriteResult, CommandError> {
    crate::host::spawn_blocking(move || write(request))
        .await
        .map_err(error)?
}
pub(super) fn write(request: WriteRequest) -> Result<WriteResult, CommandError> {
    let edit_count = request.banks.len()
        + request.properties.len()
        + request.imports.len()
        + request.registrations.len();
    if edit_count == 0 || edit_count > 256 || request.dependency_packages.len() > 64 {
        return Err(error(
            "provide 1..256 edits and at most 64 dependency packages",
        ));
    }
    let source = PathBuf::from(&request.package_path)
        .canonicalize()
        .map_err(error)?;
    let out = output_path(&request.output_path, &[source.clone()])?;
    let source_bytes = read_bounded(&source)?;
    if format!("{:x}", Sha256::digest(&source_bytes))
        != request.expected_sha256.to_ascii_lowercase()
    {
        return Err(error("source package hash changed"));
    }
    let package = Package::open(&source).map_err(error)?;
    let mut changes = HashMap::new();
    let mut imported_objects = HashSet::new();
    let mut imported_banks = HashSet::new();
    let mut imported_media = HashSet::new();
    let mut required_buses = HashSet::new();
    for import in request.imports {
        let id: ResourceId = import.tgi.into();
        if id.type_id != BANK_TYPE
            || id.group != sc_audio::bank::BANK_GROUP
            || package.entries().iter().any(|e| e.id == id)
        {
            return Err(error("new bank import must have a new core-bank TGI"));
        }
        let bytes = read_bounded(&PathBuf::from(import.path))?;
        let bank = Bank::parse(&bytes).map_err(error)?;
        required_buses.extend(bank.validate_authored_pcm().map_err(error)?);
        for media in bank.media().map_err(error)? {
            if !imported_media.insert(media.id) {
                return Err(error("imported media ID collision"));
            }
        }
        if bank.id != id.instance || !imported_banks.insert(bank.id) {
            return Err(error("bank ID mismatch or duplicate import"));
        }
        for object in &bank.objects {
            if !imported_objects.insert(object.id) {
                return Err(error("imported bank object ID collision"));
            }
        }
        if changes.insert(id, bytes).is_some() {
            return Err(error("duplicate bank import"));
        }
    }
    let mut media_changes = HashMap::new();
    for edit in request.banks {
        let id: ResourceId = edit.tgi.into();
        if id.type_id != BANK_TYPE {
            return Err(error("bank edit TGI has wrong type"));
        }
        if edit.replacements.is_empty() && edit.clips.is_empty() {
            return Err(error("empty bank edit"));
        }
        let entry = package
            .entries()
            .iter()
            .find(|e| e.id == id)
            .ok_or_else(|| error("bank resource missing"))?;
        let mut bank = Bank::parse(&package.read(entry).map_err(error)?).map_err(error)?;
        if bank.id != id.instance {
            return Err(error("Bank ID and resource instance mismatch"));
        }
        let mut media_seen = HashSet::new();
        for replace in edit.replacements {
            if !media_seen.insert(replace.media_id) {
                return Err(error("duplicate media replacement"));
            }
            let wem = read_bounded(&PathBuf::from(replace.wem_path))?;
            if let Some(previous) = media_changes.insert(replace.media_id, wem.clone()) {
                if previous != wem {
                    return Err(error("conflicting cross-bank media replacements"));
                }
            }
            bank.replace_pcm(replace.media_id, &wem).map_err(error)?;
        }
        let mut clips_seen = HashSet::new();
        for clip in edit.clips {
            if !clips_seen.insert((clip.track_id, clip.index)) {
                return Err(error("duplicate clip edit"));
            }
            bank.set_clip(clip.track_id, clip.index, clip.clip)
                .map_err(error)?;
        }
        if changes.insert(id, bank.encode().map_err(error)?).is_some() {
            return Err(error("duplicate resource edit"));
        }
    }
    let required = request
        .properties
        .iter()
        .flat_map(|p| p.bindings.iter().map(|b| b.event_id))
        .collect::<HashSet<_>>();
    let mut available = HashSet::new();
    let mut available_buses = HashSet::new();
    let dependencies = request
        .dependency_packages
        .iter()
        .map(|p| Package::open(p).map_err(error))
        .collect::<Result<Vec<_>, _>>()?;
    // Original games split HIRC definitions from DIDX/DATA banks. Update the entire
    // owned package closure, refusing definitions that live in read-only dependencies.
    for (media_id, wem) in &media_changes {
        let mut data_found = false;
        let mut sound_found = false;
        for p in std::iter::once(&package).chain(dependencies.iter()) {
            for entry in p.entries().iter().filter(|e| e.id.type_id == BANK_TYPE) {
                let original = p.read(entry).map_err(error)?;
                let bytes = if p.path() == package.path() {
                    changes
                        .get(&entry.id)
                        .map(Vec::as_slice)
                        .unwrap_or(&original)
                } else {
                    &original
                };
                let mut bank = Bank::parse(bytes).map_err(error)?;
                let has_data = bank
                    .media()
                    .map_err(error)?
                    .iter()
                    .any(|m| m.id == *media_id);
                let has_source = bank
                    .describe_all()
                    .map_err(error)?
                    .iter()
                    .flat_map(|o| &o.sources)
                    .any(|s| s.source_id == *media_id || s.file_id == *media_id);
                if !has_data && !has_source {
                    continue;
                }
                if p.path() != package.path() {
                    return Err(error(
                        "media replacement would affect a read-only dependency bank",
                    ));
                }
                data_found |= has_data;
                sound_found |= has_source;
                bank.replace_pcm(*media_id, wem).map_err(error)?;
                changes.insert(entry.id, bank.encode().map_err(error)?);
            }
        }
        if !data_found || !sound_found {
            return Err(error(
                "media replacement lacks a complete data and Sound definition closure",
            ));
        }
    }
    for p in std::iter::once(&package).chain(dependencies.iter()) {
        for entry in p.entries().iter().filter(|e| e.id.type_id == BANK_TYPE) {
            let original = p.read(entry).map_err(error)?;
            let data = if p.path() == package.path() {
                changes
                    .get(&entry.id)
                    .map(Vec::as_slice)
                    .unwrap_or(&original)
            } else {
                &original
            };
            let b = Bank::parse(data).map_err(error)?;
            if b.media()
                .map_err(error)?
                .iter()
                .any(|m| imported_media.contains(&m.id))
            {
                return Err(error("new media ID collides with dependency bank"));
            }
            for o in &b.objects {
                if o.kind == 8 {
                    available_buses.insert(o.id);
                }
            }
            if imported_banks.contains(&b.id)
                || b.objects.iter().any(|o| imported_objects.contains(&o.id))
            {
                return Err(error("new bank IDs collide with an existing dependency"));
            }
            for o in b.objects.iter().filter(|o| o.kind == 4) {
                available.insert(o.id);
            }
        }
    }
    if !required_buses.is_subset(&available_buses) {
        return Err(error(
            "new bank output bus is missing from supplied dependencies",
        ));
    }
    for (id, bytes) in &changes {
        if imported_banks.contains(&id.instance) {
            for o in Bank::parse(bytes).map_err(error)?.objects {
                if o.kind == 4 {
                    available.insert(o.id);
                }
            }
        }
    }
    for event in required {
        if !available.contains(&event) {
            return Err(error(format!(
                "binding event {event:08X} missing from supplied banks"
            )));
        }
    }
    for edit in request.properties {
        let id: ResourceId = edit.tgi.into();
        if id.type_id != 0x00B1B104 || edit.bindings.is_empty() {
            return Err(error("invalid property binding edit"));
        }
        let entry = package
            .entries()
            .iter()
            .find(|e| e.id == id)
            .ok_or_else(|| error("binding resource missing"))?;
        let props = sc_properties::PropertyFile::parse(&package.read(entry).map_err(error)?)
            .map_err(error)?;
        let patched = patch(&props, &edit.bindings).map_err(error)?;
        let bytes = patched.encode_canonical().map_err(error)?;
        let check = sc_properties::PropertyFile::parse(&bytes).map_err(error)?;
        if check.values != patched.values {
            return Err(error("property writeback contract mismatch"));
        }
        if changes.insert(id, bytes).is_some() {
            return Err(error("duplicate resource edit"));
        }
    }
    let mut registered = HashSet::new();
    for registration in request.registrations {
        let id: ResourceId = registration.tgi.into();
        if id.type_id != 0x00B1B104 || registration.bank_ids.is_empty() {
            return Err(error("invalid bank registration property"));
        }
        if ![0x40E0C800, 0x61F0C800].contains(&id.group) {
            return Err(error(
                "registration owner must be a native global NonSim property",
            ));
        }
        let candidates = std::iter::once(&package)
            .chain(dependencies.iter())
            .flat_map(|p| {
                p.entries()
                    .iter()
                    .filter(move |e| e.id == id)
                    .map(move |e| (p, e))
            })
            .collect::<Vec<_>>();
        if candidates.len() != 1 {
            return Err(error("global registration resource missing or ambiguous"));
        }
        let original = candidates[0].0.read(candidates[0].1).map_err(error)?;
        if !request.overlay_only && candidates[0].0.path() != package.path() {
            return Err(error("external global registration requires overlayOnly"));
        }
        let data = changes.get(&id).map(Vec::as_slice).unwrap_or(&original);
        let mut props = sc_properties::PropertyFile::parse(data).map_err(error)?;
        let prop = props
            .values
            .iter_mut()
            .find(|p| p.hash == 0x0A8E881C)
            .ok_or_else(|| error("registration owner lacks native bank-list property"))?;
        let sc_properties::Kind::Array(values) = &mut prop.kind else {
            return Err(error("native bank-list is not an array"));
        };
        for bank in registration.bank_ids {
            if !imported_banks.contains(&bank) {
                return Err(error("registration must name a newly imported bank"));
            }
            if values
                .iter()
                .any(|v| matches!(v,sc_properties::Value::Key(k) if k.instance==bank))
            {
                return Err(error("bank already registered"));
            }
            values.push(sc_properties::Value::Key(sc_properties::Key {
                type_id: 0,
                group: 0,
                instance: bank,
            }));
            registered.insert(bank);
        }
        changes.insert(id, props.encode_canonical().map_err(error)?);
    }
    if imported_banks != registered {
        return Err(error(
            "every new bank requires an explicit native global-list registration",
        ));
    }
    let changed_resources = changes.len();
    let mut entries = Vec::new();
    let mut total = 0usize;
    for entry in package.entries() {
        if request.overlay_only && !changes.contains_key(&entry.id) {
            continue;
        }
        let bytes = match changes.remove(&entry.id) {
            Some(b) => b,
            None => package.read(entry).map_err(error)?,
        };
        total = total
            .checked_add(bytes.len())
            .filter(|n| *n <= 256 * 1024 * 1024)
            .ok_or_else(|| error("audio project exceeds 256 MiB"))?;
        entries.push(OverlayEntry::new(entry.id, bytes));
    }
    for (id, bytes) in changes {
        total = total
            .checked_add(bytes.len())
            .filter(|n| *n <= 256 * 1024 * 1024)
            .ok_or_else(|| error("audio project exceeds 256 MiB"))?;
        entries.push(OverlayEntry::new(id, bytes));
    }
    let encoded = dbpf::write_uncompressed_overlay(&entries).map_err(error)?;
    let scratch = Scratch::new()?;
    let check_path = scratch.0.join("readback.package");
    std::fs::write(&check_path, &encoded).map_err(error)?;
    {
        let check = Package::open(&check_path).map_err(error)?;
        if check.entries().len() != entries.len() {
            return Err(error("package resource count changed"));
        }
        for expected in &entries {
            let e = check
                .entries()
                .iter()
                .find(|e| e.id == expected.id)
                .ok_or_else(|| error("package resource lost"))?;
            if check.read(e).map_err(error)? != expected.data {
                return Err(error("package decoded payload mismatch"));
            }
        }
    }
    // Recheck optimistic source guard immediately before installation.
    if format!("{:x}", Sha256::digest(read_bounded(&source)?))
        != request.expected_sha256.to_ascii_lowercase()
    {
        return Err(error("source changed during writeback"));
    }
    crate::atomic_fs::write_atomic(&out, &encoded, false).map_err(error)?;
    Ok(WriteResult {
        output_path: out.to_string_lossy().into_owned(),
        sha256: format!("{:x}", Sha256::digest(&encoded)),
        changed_resources,
        total_resources: entries.len(),
        validation: "decoded-resource-readback; game-runtime-pending".into(),
    })
}

use super::{error, read_bounded};
use crate::{activity::CommandError, package_service::TgiDto};
use dbpf::{Package, ResourceId};
use sc_audio::{
    bank::{AudioObject, Bank},
    references::{Binding, bindings},
};
use sc_properties::{Kind, Value};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BankReport {
    pub bank_id: u32,
    pub media: Vec<sc_audio::bank::Media>,
    pub objects: Vec<AudioObject>,
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn audio_read_bank(path: String) -> Result<BankReport, CommandError> {
    crate::host::spawn_blocking(move || {
        let b = Bank::parse(&read_bounded(&PathBuf::from(path))?).map_err(error)?;
        Ok(BankReport {
            bank_id: b.id,
            media: b.media().map_err(error)?,
            objects: b.describe_all().map_err(error)?,
        })
    })
    .await
    .map_err(error)?
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtractRequest {
    pub package_path: String,
    pub tgi: TgiDto,
    pub media_id: Option<u32>,
    pub output_path: String,
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn audio_extract_media(request: ExtractRequest) -> Result<String, CommandError> {
    crate::host::spawn_blocking(move || {
        let path = PathBuf::from(request.package_path)
            .canonicalize()
            .map_err(error)?;
        let output = super::output_path(&request.output_path, &[path.clone()])?;
        let p = Package::open(&path).map_err(error)?;
        let key: ResourceId = request.tgi.into();
        let e = p
            .entries()
            .iter()
            .find(|e| e.id == key)
            .ok_or_else(|| error("audio resource not found"))?;
        if e.decompressed_size > 256 * 1024 * 1024 {
            return Err(error("audio resource exceeds limit"));
        }
        let data = p.read(e).map_err(error)?;
        let bytes = if key.type_id == sc_audio::bank::BANK_TYPE {
            let id = request
                .media_id
                .ok_or_else(|| error("embedded media ID is required"))?;
            Bank::parse(&data)
                .map_err(error)?
                .media_bytes(id)
                .map_err(error)?
                .to_vec()
        } else {
            if ![0x0C48D3D1, 0x0D9E5710, 0x0C48D406].contains(&key.type_id)
                || request.media_id.is_some()
            {
                return Err(error("not a supported external media reference"));
            }
            data
        };
        crate::atomic_fs::write_atomic(&output, &bytes, false).map_err(error)?;
        Ok(output.to_string_lossy().into_owned())
    })
    .await
    .map_err(error)?
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiscoveryRequest {
    pub package_paths: Vec<String>,
    pub root: TgiDto,
    #[serde(default)]
    pub root_package_path: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclaredBinding {
    pub package_path: String,
    pub owner: TgiDto,
    pub binding: Binding,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocatedAudio {
    pub event_id: u32,
    pub package_path: String,
    pub bank: TgiDto,
    pub object_id: u32,
    pub kind: u8,
    pub sources: Vec<sc_audio::bank::Source>,
    pub clips: Vec<sc_audio::clip::MusicClip>,
    pub opaque: bool,
    pub media: Vec<MediaLocation>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaLocation {
    pub source_id: u32,
    pub package_path: String,
    pub tgi: TgiDto,
    pub embedded_media_id: Option<u32>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryReport {
    pub bindings: Vec<DeclaredBinding>,
    pub audio: Vec<LocatedAudio>,
    pub diagnostics: Vec<String>,
}
pub(crate) fn for_source(
    manager: &crate::package_service::PackageManager,
    source: &Package,
    root: TgiDto,
) -> Result<DiscoveryReport, CommandError> {
    let mut paths = std::collections::BTreeSet::new();
    paths.insert(source.path().canonicalize().map_err(error)?);
    for (_, p) in manager.all_packages_with_ids().map_err(error)? {
        paths.insert(p.path().canonicalize().map_err(error)?);
    }
    let directories = paths
        .iter()
        .filter_map(|p| p.parent())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("SimCityData"))
        })
        .map(|p| p.to_path_buf())
        .collect::<HashSet<_>>();
    for directory in directories {
        for name in [
            "SimCity_Game.package",
            "SimCityDataEP1.package",
            "SimCity_Audio_Banks.package",
            "SimCity_Audio_SpeechBanks.package",
            "SimCity_Audio_MusicStreams.package",
            "SimCity_Audio_Streams.package",
        ] {
            let p = directory.join(name);
            if p.is_file() {
                paths.insert(p.canonicalize().map_err(error)?);
            }
        }
    }
    discover(DiscoveryRequest {
        package_paths: paths
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        root,
        root_package_path: Some(
            source
                .path()
                .canonicalize()
                .map_err(error)?
                .to_string_lossy()
                .into_owned(),
        ),
    })
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn audio_discover(request: DiscoveryRequest) -> Result<DiscoveryReport, CommandError> {
    crate::host::spawn_blocking(move || discover(request))
        .await
        .map_err(error)?
}
pub(super) fn discover(request: DiscoveryRequest) -> Result<DiscoveryReport, CommandError> {
    if request.package_paths.is_empty() || request.package_paths.len() > 128 {
        return Err(error("provide 1..128 audio dependency packages"));
    }
    let packages = request
        .package_paths
        .iter()
        .map(|p| Package::open(p).map_err(error))
        .collect::<Result<Vec<_>, _>>()?;
    let root_package = request
        .root_package_path
        .as_ref()
        .map(|p| PathBuf::from(p).canonicalize().map_err(error))
        .transpose()?;
    let root_index = match root_package {
        Some(path) => Some(
            packages
                .iter()
                .position(|p| p.path().canonicalize().ok().as_ref() == Some(&path))
                .ok_or_else(|| error("root package is not in the supplied dependency set"))?,
        ),
        None => None,
    };
    let root: ResourceId = request.root.into();
    if root.type_id != 0x00B1B104 {
        return Err(error("audio source root must be a Property"));
    }
    let mut report = DiscoveryReport {
        bindings: Vec::new(),
        audio: Vec::new(),
        diagnostics: Vec::new(),
    };
    let mut queue = VecDeque::from([root]);
    let mut seen = HashSet::new();
    let mut excluded = HashSet::new();
    // Same identity's non-sim properties are on the Lot, simulation declarations on Unit.
    if [0x40E0C000, 0x40E1C000].contains(&root.group) {
        queue.push_back(ResourceId {
            group: if root.group == 0x40E0C000 {
                0x40E1C000
            } else {
                0x40E0C000
            },
            ..root
        });
    }
    while let Some(key) = queue.pop_front() {
        if !seen.insert(key) {
            continue;
        }
        if seen.len() > 4096 {
            return Err(error("audio property dependency limit exceeded"));
        }
        let mut matches = packages
            .iter()
            .enumerate()
            .flat_map(|(i, p)| {
                p.entries()
                    .iter()
                    .filter(move |e| e.id == key)
                    .map(move |e| (i, e))
            })
            .collect::<Vec<_>>();
        if let Some(index) = root_index {
            let owned = matches
                .iter()
                .filter(|(i, _)| *i == index)
                .copied()
                .collect::<Vec<_>>();
            if key == root || !owned.is_empty() {
                matches = owned;
            }
        }
        if matches.len() != 1 {
            report.diagnostics.push(format!(
                "property {key}: {} candidates; no implicit priority selection",
                matches.len()
            ));
            continue;
        }
        let (i, e) = matches[0];
        let bytes = packages[i].read(e).map_err(error)?;
        let props = sc_properties::PropertyFile::parse(&bytes).map_err(error)?;
        for b in bindings(&props) {
            report.bindings.push(DeclaredBinding {
                package_path: request.package_paths[i].clone(),
                owner: key.into(),
                binding: b,
            });
        }
        for p in &props.values {
            if p.hash != 0x00B2CCCB
                && !(0x0A0209A2..=0x0A0209A5).contains(&p.hash)
                && p.hash != 0x0A0209B2
                && p.hash != 0x0D5A28B8
            {
                continue;
            }
            let values = match &p.kind {
                Kind::Scalar(v) => std::slice::from_ref(v),
                Kind::Array(v) => v.as_slice(),
                _ => continue,
            };
            for v in values {
                if let Value::Key(k) = v {
                    if k.instance == 0 || k.instance == 0x2CA33BDB {
                        continue;
                    }
                    let target = ResourceId {
                        type_id: 0x00B1B104,
                        group: if k.group != 0 {
                            k.group
                        } else if p.hash == 0x00B2CCCB {
                            key.group
                        } else if p.hash == 0x0D5A28B8 {
                            0x40E1E800
                        } else {
                            0x40E0C700
                        },
                        instance: k.instance,
                    };
                    if p.hash == 0x0A0209B2 {
                        excluded.insert(target);
                    } else {
                        queue.push_back(target);
                    }
                }
            }
        }
    }
    report
        .bindings
        .retain(|b| !excluded.contains(&ResourceId::from(b.owner.clone())));
    let events = report
        .bindings
        .iter()
        .filter(|b| b.binding.role != "bank" && b.binding.role != "parameter")
        .map(|b| b.binding.id)
        .collect::<HashSet<_>>();
    if events.is_empty() {
        return Ok(report);
    }
    let mut located = HashSet::new();
    let mut banks = Vec::new();
    for (i, p) in packages.iter().enumerate() {
        for e in p
            .entries()
            .iter()
            .filter(|e| e.id.type_id == sc_audio::bank::BANK_TYPE)
        {
            let bank = match Bank::parse(&p.read(e).map_err(error)?) {
                Ok(b) => b,
                Err(err) => {
                    report.diagnostics.push(format!("bank {}: {err}", e.id));
                    continue;
                }
            };
            banks.push((i, e.id, bank.into_index().map_err(error)?));
        }
    }
    let mut embedded = std::collections::HashMap::<u32, Vec<MediaLocation>>::new();
    let mut external = std::collections::HashMap::<ResourceId, Vec<MediaLocation>>::new();
    for (i, key, bank) in &banks {
        for media in &bank.media {
            embedded.entry(media.id).or_default().push(MediaLocation {
                source_id: media.id,
                package_path: request.package_paths[*i].clone(),
                tgi: (*key).into(),
                embedded_media_id: Some(media.id),
            });
        }
    }
    for (i, p) in packages.iter().enumerate() {
        for e in p
            .entries()
            .iter()
            .filter(|e| [0x0C48D3D1, 0x0D9E5710, 0x0C48D406].contains(&e.id.type_id))
        {
            external.entry(e.id).or_default().push(MediaLocation {
                source_id: e.id.instance,
                package_path: request.package_paths[i].clone(),
                tgi: e.id.into(),
                embedded_media_id: None,
            });
        }
    }
    for (i, key, bank) in &banks {
        for event in &events {
            if !bank.objects.iter().any(|o| o.kind == 4 && o.id == *event) {
                continue;
            }
            located.insert(*event);
            let mut nodes = VecDeque::from([*event]);
            let mut visited = HashSet::new();
            while let Some(id) = nodes.pop_front() {
                if !visited.insert(id) {
                    continue;
                }
                let Some(o) = bank.objects.iter().find(|o| o.id == id) else {
                    report.diagnostics.push(format!(
                        "event {event:08X}: object {id:08X} is external or missing"
                    ));
                    continue;
                };
                let d = bank.describe(o).map_err(error)?;
                for target in &d.references {
                    nodes.push_back(*target);
                }
                if d.opaque {
                    report.diagnostics.push(format!("event {event:08X}: container {id:08X} type {} is opaque; exact media closure is incomplete",o.kind));
                }
                let mut media = Vec::new();
                for s in &d.sources {
                    if s.stream == 0 || s.stream == 2 {
                        media.extend(embedded.get(&s.source_id).into_iter().flatten().cloned());
                    }
                    if s.stream != 0 {
                        media.extend(
                            external
                                .get(&sc_audio::bank::stream_resource_key(s.file_id, s.plugin))
                                .into_iter()
                                .flatten()
                                .cloned()
                                .map(|mut m| {
                                    m.source_id = s.source_id;
                                    m
                                }),
                        );
                    }
                    if !media.iter().any(|m| m.source_id == s.source_id) {
                        report.diagnostics.push(format!(
                            "source {:08X}, file {:08X}: media not resolved in supplied packages",
                            s.source_id, s.file_id
                        ));
                    }
                }
                report.audio.push(LocatedAudio {
                    event_id: *event,
                    package_path: request.package_paths[*i].clone(),
                    bank: (*key).into(),
                    object_id: id,
                    kind: o.kind,
                    sources: d.sources,
                    clips: d.clips,
                    opaque: d.opaque,
                    media,
                });
            }
        }
    }
    for event in events.difference(&located) {
        report
            .diagnostics
            .push(format!("event {event:08X}: not found in supplied banks"));
    }
    Ok(report)
}

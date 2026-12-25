use super::*;

const PCM: u32 = MEDIA_PLUGINS[0];
const VORBIS: u32 = MEDIA_PLUGINS[1];
/// Tone-generator style source: no media file by design.
const TONE: u32 = 0x0065_0002;
const STRUCTURE: u32 = 0x1000;
const COMPANION: u32 = 0x0ABC;
const STREAM: u32 = 0x50;
const STREAM_BYTES: &[u8] = b"stream-bytes";

fn le(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

fn chunk(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = tag.to_vec();
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    out
}

fn bkhd(bank_id: u32) -> Vec<u8> {
    chunk(b"BKHD", &le(&[65, bank_id]))
}

fn stid(names: &[(u32, &str)]) -> Vec<u8> {
    let mut body = le(&[1, names.len() as u32]);
    for (id, name) in names {
        body.extend_from_slice(&id.to_le_bytes());
        body.push(name.len() as u8);
        body.extend_from_slice(name.as_bytes());
    }
    chunk(b"STID", &body)
}

fn hirc(objects: &[(u8, u32, Vec<u8>)]) -> Vec<u8> {
    let mut body = (objects.len() as u32).to_le_bytes().to_vec();
    for (kind, id, payload) in objects {
        body.push(*kind);
        body.extend_from_slice(&((payload.len() + 4) as u32).to_le_bytes());
        body.extend_from_slice(&id.to_le_bytes());
        body.extend_from_slice(payload);
    }
    chunk(b"HIRC", &body)
}

/// v65 `CAkSound` source header, followed by the node fields `describe` reads.
fn source(plugin: u32, stream: u32, source_id: u32, file_id: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for value in [plugin, stream, source_id, file_id] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    if stream != 1 {
        out.extend_from_slice(&le(&[0, 4096]));
    }
    out.push(0);
    if plugin & 15 != 1 {
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
    }
    out
}

fn sound(id: u32, source: Vec<u8>) -> (u8, u32, Vec<u8>) {
    let mut payload = source;
    payload.extend_from_slice(&[0, 0]);
    payload.extend_from_slice(&0x0A01_0002u32.to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes());
    (OBJECT_SOUND, id, payload)
}

fn music_track(id: u32, sources: Vec<Vec<u8>>) -> (u8, u32, Vec<u8>) {
    let mut payload = (sources.len() as u32).to_le_bytes().to_vec();
    for source in &sources {
        payload.extend_from_slice(source);
    }
    // One playlist clip per source: { subtrack, source, playAt, beginTrim, endTrim, duration }.
    payload.extend_from_slice(&(sources.len() as u32).to_le_bytes());
    for (index, source) in sources.iter().enumerate() {
        let clip_source = u32::from_le_bytes(source[8..12].try_into().unwrap());
        for value in [index as u32, clip_source] {
            payload.extend_from_slice(&value.to_le_bytes());
        }
        for value in [0f64, 0f64, 0f64, 1000f64] {
            payload.extend_from_slice(&value.to_le_bytes());
        }
    }
    payload.extend_from_slice(&(sources.len() as u32).to_le_bytes());
    (OBJECT_MUSIC_TRACK, id, payload)
}

fn structure_bank(bank_id: u32, names: &[(u32, &str)], objects: Vec<(u8, u32, Vec<u8>)>) -> Vec<u8> {
    [bkhd(bank_id), hirc(&objects), stid(names)].concat()
}

fn media_bank(bank_id: u32, media: &[(u32, &[u8])]) -> Vec<u8> {
    let mut index = Vec::new();
    let mut data = Vec::new();
    for (id, bytes) in media {
        index.extend_from_slice(&[id.to_le_bytes(), (data.len() as u32).to_le_bytes(), (bytes.len() as u32).to_le_bytes()].concat());
        data.extend_from_slice(bytes);
    }
    [bkhd(bank_id), chunk(b"DIDX", &index), chunk(b"DATA", &data)].concat()
}

fn bank_tgi(bank_id: u32) -> ResourceId {
    ResourceId {
        type_id: BANK_TYPE,
        group: sc_audio::bank::BANK_GROUP,
        instance: bank_id,
    }
}

fn stream_tgi(file_id: u32) -> ResourceId {
    sc_audio::bank::stream_resource_key(file_id, VORBIS)
}

fn write_package(name: &str, entries: Vec<dbpf::OverlayEntry>) -> Package {
    let path = crate::test_scratch::scratch_base()
        .join("wwise-sources")
        .join(format!("{name}.package"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    dbpf::write_uncompressed_overlay_to_path(&path, &entries).unwrap();
    Package::open(path).unwrap()
}

/// Registers the packages and hands back independent read handles beside their IDs.
fn opened<const N: usize>(
    packages: [Package; N],
) -> (PackageManager, sc_store::Store, [(u64, Package); N]) {
    let manager = PackageManager::new();
    let store = sc_store::Store::open(":memory:").unwrap();
    let ids = packages.map(|package| {
        let handle = Package::open(package.path()).unwrap();
        let id = manager.insert(package).unwrap().0;
        (id, handle)
    });
    (manager, store, ids)
}

/// `Eco_Crime` in miniature: two music tracks (one streamed, one embedded), a
/// streamed sound sharing the music stream, an embedded sound and a tone source.
fn sample_objects() -> Vec<(u8, u32, Vec<u8>)> {
    vec![
        sound(0x51, source(VORBIS, 0, 0x11, 0x11)),
        music_track(0x61, vec![source(VORBIS, 1, STREAM, STREAM)]),
        sound(0x52, source(VORBIS, 1, STREAM, STREAM)),
        sound(0x53, source(TONE, 0, 0x77, 0)),
        music_track(0x62, vec![source(VORBIS, 0, 0x22, COMPANION)]),
    ]
}

fn sample_structure_bank() -> Vec<u8> {
    structure_bank(
        STRUCTURE,
        &[(COMPANION, "Eco_Test_MEDIA"), (STRUCTURE, "Eco_Test")],
        sample_objects(),
    )
}

#[test]
fn enumerates_music_tracks_first_and_merges_shared_media() {
    let bank = enumerate(&sample_structure_bank()).unwrap();
    assert_eq!(bank.version, 65);
    assert_eq!(
        bank.companions,
        vec![
            (COMPANION, "Eco_Test_MEDIA".to_string()),
            (STRUCTURE, "Eco_Test".to_string())
        ]
    );
    let seen: Vec<(u32, u8, u32, u32)> = bank
        .sources
        .iter()
        .map(|source| (source.source_id, source.object_kind, source.object_id, source.references))
        .collect();
    assert_eq!(
        seen,
        vec![
            (STREAM, OBJECT_MUSIC_TRACK, 0x61, 2),
            (0x22, OBJECT_MUSIC_TRACK, 0x62, 1),
            (0x11, OBJECT_SOUND, 0x51, 1),
            (0x77, OBJECT_SOUND, 0x53, 1),
        ]
    );
}

#[test]
fn locates_embedded_media_in_companions_and_streams_in_other_packages() {
    let bank = write_package(
        "banks",
        vec![
            dbpf::OverlayEntry::new(bank_tgi(STRUCTURE), sample_structure_bank()),
            dbpf::OverlayEntry::new(
                bank_tgi(COMPANION),
                media_bank(COMPANION, &[(0x11, b"eleven"), (0x22, b"twenty-two")]),
            ),
        ],
    );
    let streams = write_package(
        "streams",
        vec![dbpf::OverlayEntry::new(stream_tgi(STREAM), STREAM_BYTES)],
    );
    let (manager, store, ids) = opened([bank, streams]);
    let [(bank_id, structure), (stream_id, _)] = ids;
    let data = structure.read(structure.entry(bank_tgi(STRUCTURE)).unwrap()).unwrap();

    let report = read_bank(
        &data,
        &structure,
        bank_id,
        bank_tgi(STRUCTURE),
        &manager,
        &store,
    )
    .unwrap();

    let sources = report.sources.as_deref().unwrap();
    assert_eq!(sources[0].storage, WwiseStorage::Streamed);
    assert_eq!(sources[0].state, WwiseSourceState::Ready);
    assert_eq!(
        sources[0].location,
        Some(WwiseLocation {
            package_id: stream_id,
            package: "streams.package".into(),
            tgi: stream_tgi(STREAM).into(),
            media_id: None,
            size: STREAM_BYTES.len() as u32,
            bank: None,
            candidates: 1,
        })
    );
    assert_eq!(sources[1].location.as_ref().unwrap().tgi, bank_tgi(COMPANION).into());
    assert_eq!(sources[1].location.as_ref().unwrap().media_id, Some(0x22));
    assert_eq!(sources[1].location.as_ref().unwrap().bank.as_deref(), Some("Eco_Test_MEDIA"));
    assert_eq!(sources[1].location.as_ref().unwrap().size, b"twenty-two".len() as u32);
    assert_eq!(sources[2].location.as_ref().unwrap().media_id, Some(0x11));
    assert_eq!(sources[3].state, WwiseSourceState::Generated);
    assert!(sources[3].location.is_none());
    assert!(report.diagnostics.is_empty());
    assert_eq!(report.bank.version, Some(65));
    assert!(report.bank.media.is_empty());
    assert_eq!(report.bank.data_size, 0);

    // The report stays a superset of the previous command payload.
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["version"], 65);
    assert_eq!(json["media"], serde_json::json!([]));
    assert_eq!(json["dataSize"], 0);
    assert_eq!(json["sources"].as_array().unwrap().len(), 4);
    assert!(json.get("diagnostics").is_none());
}

#[test]
fn media_bank_keeps_its_didx_and_lists_every_entry() {
    let package = write_package(
        "media",
        vec![dbpf::OverlayEntry::new(
            bank_tgi(COMPANION),
            media_bank(COMPANION, &[(0x11, b"eleven"), (0x22, b"twenty-two"), (0x33, b"three")]),
        )],
    );
    let (manager, store, ids) = opened([package]);
    let [(package_id, package)] = ids;
    let data = package.read(package.entry(bank_tgi(COMPANION)).unwrap()).unwrap();

    let report = read_bank(
        &data,
        &package,
        package_id,
        bank_tgi(COMPANION),
        &manager,
        &store,
    )
    .unwrap();

    let listed: Vec<(u32, Option<u32>, u32, u8)> = report
        .sources
        .as_deref()
        .unwrap()
        .iter()
        .map(|source| {
            let location = source.location.as_ref().unwrap();
            (source.source_id, location.media_id, location.size, source.object_kind)
        })
        .collect();
    assert_eq!(
        listed,
        vec![(0x11, Some(0x11), 6, 0), (0x22, Some(0x22), 10, 0), (0x33, Some(0x33), 5, 0)]
    );
    assert_eq!(report.bank.media.len(), 3);
    assert_eq!(report.bank.data_size, 21);

    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["media"].as_array().unwrap().len(), 3);
    assert_eq!(json["dataSize"], 21);
}

#[test]
fn opens_a_retail_audio_package_only_for_an_unresolved_stream() {
    let root = crate::test_scratch::scratch_base().join("wwise-sources").join("retail");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let stream_path = root.join("SimCity_Audio_Streams.package");
    dbpf::write_uncompressed_overlay_to_path(
        &stream_path,
        &[dbpf::OverlayEntry::new(stream_tgi(STREAM), STREAM_BYTES)],
    )
    .unwrap();

    let embedded_only = write_package(
        "retail/embedded-only",
        vec![
            dbpf::OverlayEntry::new(
                bank_tgi(STRUCTURE),
                structure_bank(STRUCTURE, &[(COMPANION, "Media")], vec![sound(0x51, source(VORBIS, 0, 0x11, 0x11))]),
            ),
            dbpf::OverlayEntry::new(bank_tgi(COMPANION), media_bank(COMPANION, &[(0x11, b"eleven")])),
        ],
    );
    let (manager, store, ids) = opened([embedded_only]);
    let [(package_id, package)] = ids;
    let data = package.read(package.entry(bank_tgi(STRUCTURE)).unwrap()).unwrap();
    let report = read_bank(&data, &package, package_id, bank_tgi(STRUCTURE), &manager, &store).unwrap();
    assert_eq!(report.sources.unwrap()[0].state, WwiseSourceState::Ready);
    assert_eq!(manager.all_packages_with_ids().unwrap().len(), 1, "embedded media never opens a stream package");

    let streamed = write_package(
        "retail/streamed",
        vec![dbpf::OverlayEntry::new(bank_tgi(0x1001), structure_bank(0x1001, &[], vec![sound(0x52, source(VORBIS, 1, STREAM, STREAM))]))],
    );
    let (manager, store, ids) = opened([streamed]);
    let [(package_id, package)] = ids;
    let data = package.read(package.entry(bank_tgi(0x1001)).unwrap()).unwrap();
    let report = read_bank(&data, &package, package_id, bank_tgi(0x1001), &manager, &store).unwrap();
    let location = report.sources.unwrap()[0].location.clone().unwrap();
    assert_eq!(location.package, "SimCity_Audio_Streams.package");
    assert_eq!(location.media_id, None);
    assert_eq!(location.size, STREAM_BYTES.len() as u32);
    // The located package is registered, so the existing export command can address it.
    let opened_dependency = manager.get(location.package_id).unwrap();
    assert!(opened_dependency.path().ends_with("SimCity_Audio_Streams.package"));
}

#[test]
fn reports_missing_and_unsupported_states() {
    let package = write_package(
        "states",
        vec![dbpf::OverlayEntry::new(
            bank_tgi(STRUCTURE),
            structure_bank(
                STRUCTURE,
                &[(COMPANION, "Media")],
                vec![
                    sound(0x51, source(VORBIS, 0, 0x99, 0x99)),
                    sound(0x52, source(PCM, 1, 0x40, 0x40)),
                ],
            ),
        )],
    );
    let (manager, store, ids) = opened([package]);
    let [(package_id, package)] = ids;
    let data = package.read(package.entry(bank_tgi(STRUCTURE)).unwrap()).unwrap();
    let report = read_bank(&data, &package, package_id, bank_tgi(STRUCTURE), &manager, &store).unwrap();
    let states: Vec<(WwiseStorage, WwiseSourceState)> = report
        .sources
        .unwrap()
        .iter()
        .map(|source| (source.storage, source.state))
        .collect();
    assert_eq!(
        states,
        vec![
            (WwiseStorage::Embedded, WwiseSourceState::Missing),
            (WwiseStorage::Streamed, WwiseSourceState::Unsupported),
        ]
    );
    assert_eq!(report.diagnostics.len(), 1);
    assert!(report.diagnostics[0].starts_with("1 media file(s) were not found"));
}

#[test]
fn rejects_a_structure_bank_that_is_not_wwise_version_65() {
    let mut data = sample_structure_bank();
    data[8..12].copy_from_slice(&64u32.to_le_bytes());
    let package = write_package("v64", vec![dbpf::OverlayEntry::new(bank_tgi(STRUCTURE), data)]);
    let (manager, store, ids) = opened([package]);
    let [(package_id, package)] = ids;
    let data = package.read(package.entry(bank_tgi(STRUCTURE)).unwrap()).unwrap();
    let error = read_bank(&data, &package, package_id, bank_tgi(STRUCTURE), &manager, &store).unwrap_err();
    assert!(matches!(error, PackageError::InvalidArgument(message) if message.contains("version 65")));
}

#[test]
#[ignore = "requires retail game data; run explicitly with OPEN_SCP_AUDIO_GAME_DATA"]
fn retail_structure_banks_resolve_every_media_source() {
    let dir = PathBuf::from(
        std::env::var("OPEN_SCP_AUDIO_GAME_DATA")
            .expect("set OPEN_SCP_AUDIO_GAME_DATA to the game's SimCityData directory"),
    );
    let (manager, store, ids) = opened([Package::open(dir.join("SimCity_Audio_Banks.package")).unwrap()]);
    let [(package_id, package)] = ids;
    let mut structure = 0;
    let mut media = 0;
    let mut missing = 0;
    let mut crime_music = Vec::new();
    for entry in package.entries().iter().filter(|entry| entry.id.type_id == BANK_TYPE) {
        let data = package.read(entry).unwrap();
        let report = read_bank(&data, &package, package_id, entry.id, &manager, &store).unwrap();
        if report.bank.data_size > 0 {
            media += 1;
            assert_eq!(report.sources.as_deref().unwrap().len(), report.bank.media.len());
            continue;
        }
        structure += 1;
        let sources = report.sources.unwrap();
        missing += sources.iter().filter(|source| source.state == WwiseSourceState::Missing).count();
        if entry.id.instance == 0xA34C_ED47 {
            crime_music = sources
                .into_iter()
                .filter(|source| source.object_kind == OBJECT_MUSIC_TRACK)
                .collect();
        }
    }
    assert_eq!((structure, media), (42, 41));
    assert_eq!(missing, 0, "every retail media file must be located");
    assert_eq!(crime_music.len(), 3);
    assert!(crime_music.iter().all(|source| source.state == WwiseSourceState::Ready));
    let embedded = crime_music.iter().find(|source| source.storage == WwiseStorage::Embedded).unwrap();
    assert_eq!(embedded.location.as_ref().unwrap().bank.as_deref(), Some("Eco_Crime_MEDIA"));
    for streamed in crime_music.iter().filter(|source| source.storage == WwiseStorage::Streamed) {
        assert_eq!(streamed.location.as_ref().unwrap().package, "SimCity_Audio_Streams.package");
    }
}

/// Locate → export → WAV on retail data: every located music source of
/// `Eco_Crime` decodes through the unchanged export path the preview calls.
#[test]
#[ignore = "requires retail game data and vgmstream; run explicitly with OPEN_SCP_AUDIO_GAME_DATA"]
fn retail_located_sources_export_to_wav_through_the_existing_export_path() {
    let dir = PathBuf::from(
        std::env::var("OPEN_SCP_AUDIO_GAME_DATA")
            .expect("set OPEN_SCP_AUDIO_GAME_DATA to the game's SimCityData directory"),
    );
    let tools = crate::media_tools::resolve_tools(Path::new("missing"), std::env::var_os("PATH").as_deref());
    assert!(tools.vgmstream.available, "vgmstream must be on PATH");
    let (manager, store, ids) = opened([Package::open(dir.join("SimCity_Audio_Banks.package")).unwrap()]);
    let [(package_id, package)] = ids;
    let tgi = bank_tgi(0xA34C_ED47);
    let data = package.read(package.entry(tgi).unwrap()).unwrap();
    let report = read_bank(&data, &package, package_id, tgi, &manager, &store).unwrap();
    let out = crate::test_scratch::scratch_base().join("wwise-sources").join("retail-export");
    std::fs::create_dir_all(&out).unwrap();
    for (index, source) in report
        .sources
        .unwrap()
        .into_iter()
        .filter(|source| source.object_kind == OBJECT_MUSIC_TRACK)
        .enumerate()
    {
        let location = source.location.as_ref().unwrap();
        // The located package is registered, exactly as the preview hands it to `export`.
        let holder = manager.get(location.package_id).unwrap();
        let target = out.join(format!("crime-{index}.wav"));
        let _ = std::fs::remove_file(&target);
        let bytes = crate::package_service::export_media(
            &holder,
            location.tgi.clone().into(),
            location.media_id,
            crate::package_service::ExportFormat::Wav,
            &target,
            7000 + index as u64,
            &tools,
        )
        .unwrap();
        assert!(bytes > 44, "a decoded WAV carries more than its header");
        std::fs::remove_file(target).unwrap();
    }
}

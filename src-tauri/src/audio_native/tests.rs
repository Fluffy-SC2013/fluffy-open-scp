use super::conversion::{ImportRequest, convert};
use super::writeback::{BankImport, BankRegistration, PropertyEdit, WriteRequest, write};
use super::*;
use crate::{media_tools, package_service::TgiDto};
use dbpf::{OverlayEntry, Package, ResourceId};
use sc_audio::{
    bank::Bank,
    clip::MusicClip,
    pcm,
    references::{BindingEdit, bindings},
};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

fn tools() -> media_tools::MediaTools {
    let tools = media_tools::resolve_tools(
        &media_tools::application_dir().unwrap(),
        std::env::var_os("PATH").as_deref(),
    );
    assert!(
        tools.ffmpeg.available && tools.vgmstream.available,
        "install both media tools for integration checks"
    );
    tools
}
fn request(input: &Path, output: &Path) -> ImportRequest {
    ImportRequest {
        input_path: input.to_string_lossy().into_owned(),
        output_path: output.to_string_lossy().into_owned(),
        channels: 1,
        sample_rate: 48000,
        clip: None,
    }
}
fn game_data() -> PathBuf {
    PathBuf::from(
        std::env::var("OPEN_SCP_AUDIO_GAME_DATA")
            .expect("set OPEN_SCP_AUDIO_GAME_DATA to run native audio integration tests"),
    )
}

#[test]
#[ignore = "requires local ffmpeg and vgmstream; run explicitly for audio changes"]
fn common_formats_roundtrip_cropping_and_failures() {
    let tools = tools();
    let scratch = Scratch::new().unwrap();
    let samples = (0..48000)
        .flat_map(|n| {
            (((n as f64 / 48000.0 * 440.0 * std::f64::consts::TAU).sin() * 8000.0) as i16)
                .to_le_bytes()
        })
        .collect::<Vec<_>>();
    let seed = scratch.0.join("seed.wem");
    std::fs::write(&seed, pcm::encode(&samples, 1, 48000).unwrap()).unwrap();
    for (extension, codec) in [("ogg", "libvorbis"), ("mp3", "libmp3lame"), ("mp4", "aac")] {
        let input = scratch.0.join(format!("source.{extension}"));
        let args: Vec<OsString> = vec![
            "-nostdin".into(),
            "-v".into(),
            "error".into(),
            "-n".into(),
            "-i".into(),
            seed.as_os_str().into(),
            "-c:a".into(),
            codec.into(),
            input.as_os_str().into(),
        ];
        media_tools::run(
            "ffmpeg",
            Path::new(tools.ffmpeg.path.as_ref().unwrap()),
            &args,
        )
        .unwrap();
        let out = scratch.0.join(format!("converted-{extension}.wem"));
        let result = convert(request(&input, &out)).unwrap();
        assert!(
            result.pcm.frames >= 47000 && result.pcm.frames <= 50000,
            "{extension}: {}",
            result.pcm.frames
        );
        assert_eq!(
            pcm::parse(&std::fs::read(&out).unwrap()).unwrap().info,
            result.pcm
        );
        assert!(
            convert(request(&input, &out)).is_err(),
            "must not overwrite output"
        );
    }
    for (channels, rate) in [(2, 44100), (1, 32000)] {
        let output = scratch.0.join(format!("resample-{channels}-{rate}.wem"));
        let mut r = request(&seed, &output);
        r.channels = channels;
        r.sample_rate = rate;
        let result = convert(r).unwrap();
        assert_eq!(result.pcm.channels, channels);
        assert_eq!(result.pcm.sample_rate, rate);
        assert_eq!(result.pcm.frames, u64::from(rate));
    }
    let silent_video = scratch.0.join("no-audio.mp4");
    let video_args: Vec<OsString> = vec![
        "-nostdin".into(),
        "-v".into(),
        "error".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        "color=c=black:s=16x16:d=0.1".into(),
        "-an".into(),
        "-c:v".into(),
        "mpeg4".into(),
        silent_video.as_os_str().into(),
    ];
    media_tools::run(
        "ffmpeg",
        Path::new(tools.ffmpeg.path.as_ref().unwrap()),
        &video_args,
    )
    .unwrap();
    let output = scratch.0.join("no-audio.wem");
    assert!(convert(request(&silent_video, &output)).is_err());
    assert!(!output.exists());
    let out = scratch.0.join("clip.wem");
    let mut r = request(&seed, &out);
    r.clip = Some(MusicClip {
        track_id: 0,
        source_id: 0,
        play_at: -250.0,
        begin_trim: 250.0,
        end_trim: -250.0,
        source_duration: 1000.0,
    });
    let result = convert(r).unwrap();
    assert_eq!(result.pcm.frames, 24000);
    let bytes = std::fs::read(out).unwrap();
    assert_eq!(pcm::parse(&bytes).unwrap().samples, &samples[24000..72000]);
    let invalid = scratch.0.join("bad.mp4");
    std::fs::write(&invalid, b"invalid").unwrap();
    let output = scratch.0.join("failed.wem");
    assert!(convert(request(&invalid, &output)).is_err());
    assert!(!output.exists());
    let output = scratch.0.join("bad-clip.wem");
    let mut bad = request(&seed, &output);
    bad.clip = Some(MusicClip {
        track_id: 0,
        source_id: 0,
        play_at: 0.0,
        begin_trim: 0.0,
        end_trim: 0.0,
        source_duration: 900.0,
    });
    assert!(convert(bad).is_err());
    assert!(!output.exists());
}

#[test]
#[ignore = "requires native game package data; never launches the game"]
fn native_template_to_registered_package_and_source_discovery() {
    let scratch = Scratch::new().unwrap();
    let game = game_data();
    let p = Package::open(game.join("SimCity_Audio_Banks.package")).unwrap();
    let stream_key = sc_audio::bank::stream_resource_key(0x048D9C91, 0x00040001);
    let streams = Package::open(game.join("SimCity_Audio_MusicStreams.package")).unwrap();
    let stream = streams
        .entries()
        .iter()
        .find(|e| e.id == stream_key)
        .expect("native decimal-name stream key must resolve");
    assert!(streams.read(stream).unwrap().starts_with(b"RIFF"));
    let template_entry = p
        .entries()
        .iter()
        .find(|e| e.id.type_id == 0x0A4D8D09 && e.id.instance == 0x8EEED875)
        .unwrap();
    let template = Bank::parse(&p.read(template_entry).unwrap()).unwrap();
    let media = pcm::encode(&[0; 96000], 1, 48000).unwrap();
    let ids = [
        0xE13A0001, 0xE13A0002, 0xE13A0003, 0xE13A0004, 0xE13A0005, 0xE13A0006,
    ];
    let (new_bank, bus) = Bank::author_pcm(&template, 0x00540520, ids, &media).unwrap();
    assert_eq!(bus, 0x245800A7);
    let bank_path = scratch.0.join("new.bnk");
    std::fs::write(&bank_path, new_bank.encode().unwrap()).unwrap();
    let original_game = Package::open(game.join("SimCity_Game.package")).unwrap();
    let global_id = ResourceId {
        type_id: 0x00B1B104,
        group: 0x40E0C800,
        instance: 0x622B9CD7,
    };
    let global = original_game
        .read(
            original_game
                .entries()
                .iter()
                .find(|e| e.id == global_id)
                .unwrap(),
        )
        .unwrap();
    let lot_id = ResourceId {
        type_id: 0x00B1B104,
        group: 0x40E1C000,
        instance: 0xE13A0100,
    };
    let lot_native_id = ResourceId {
        instance: 0xE917279C,
        ..lot_id
    };
    let lot = original_game
        .read(
            original_game
                .entries()
                .iter()
                .find(|e| e.id == lot_native_id)
                .unwrap(),
        )
        .unwrap();
    let marker_id = ResourceId {
        type_id: 0x12345678,
        group: 42,
        instance: 99,
    };
    let seed = dbpf::write_uncompressed_overlay(&[
        OverlayEntry::new(global_id, global.clone()),
        OverlayEntry::new(lot_id, lot.clone()),
        OverlayEntry::new(marker_id, b"unchanged renderer fixture"),
    ])
    .unwrap();
    let source = scratch.0.join("project.package");
    std::fs::write(&source, &seed).unwrap();
    let make_request = |name: &str, register: bool| WriteRequest {
        package_path: source.to_string_lossy().into_owned(),
        output_path: scratch.0.join(name).to_string_lossy().into_owned(),
        expected_sha256: format!("{:x}", Sha256::digest(&seed)),
        banks: vec![],
        properties: vec![PropertyEdit {
            tgi: lot_id.into(),
            bindings: vec![
                BindingEdit {
                    property: 0x0BFF56D5,
                    row: 0,
                    expected_id: 0xA82090A0,
                    event_id: ids[3],
                },
                BindingEdit {
                    property: 0x0BFF56DF,
                    row: 0,
                    expected_id: 0xB9A7F32E,
                    event_id: ids[4],
                },
            ],
        }],
        imports: vec![BankImport {
            tgi: ResourceId {
                type_id: 0x0A4D8D09,
                group: 0x40490000,
                instance: ids[0],
            }
            .into(),
            path: bank_path.to_string_lossy().into_owned(),
        }],
        registrations: if register {
            vec![BankRegistration {
                tgi: global_id.into(),
                bank_ids: vec![ids[0]],
            }]
        } else {
            vec![]
        },
        dependency_packages: vec![
            game.join("SimCity_Audio_Banks.package")
                .to_string_lossy()
                .into_owned(),
        ],
        overlay_only: false,
    };
    assert!(write(make_request("unregistered.package", false)).is_err());
    assert!(!scratch.0.join("unregistered.package").exists());
    let mut bad_hash = make_request("stale.package", true);
    bad_hash.expected_sha256 = "00".repeat(32);
    assert!(write(bad_hash).is_err());
    assert!(!scratch.0.join("stale.package").exists());
    let mut missing_bus = make_request("missing-bus.package", true);
    missing_bus.dependency_packages.clear();
    assert!(write(missing_bus).is_err());
    assert!(!scratch.0.join("missing-bus.package").exists());
    let result = write(make_request("result.package", true)).unwrap();
    assert_eq!(result.total_resources, 4);
    assert_eq!(
        std::fs::read(&source).unwrap(),
        seed,
        "source package must remain byte identical"
    );
    let output = Package::open(&result.output_path).unwrap();
    assert_eq!(
        output
            .read(output.entries().iter().find(|e| e.id == marker_id).unwrap())
            .unwrap(),
        b"unchanged renderer fixture"
    );
    let changed = sc_properties::PropertyFile::parse(
        &output
            .read(output.entries().iter().find(|e| e.id == lot_id).unwrap())
            .unwrap(),
    )
    .unwrap();
    assert!(
        bindings(&changed)
            .iter()
            .any(|b| b.property == 0x0BFF56D5 && b.id == ids[3])
    );
    let before = sc_properties::PropertyFile::parse(&lot).unwrap();
    for prop in &before.values {
        if ![0x0BFF56D5, 0x0BFF56DF].contains(&prop.hash) {
            assert_eq!(
                changed.values.iter().find(|p| p.hash == prop.hash).unwrap(),
                prop
            );
        }
    }
    let report = super::discovery::discover(super::discovery::DiscoveryRequest {
        package_paths: vec![result.output_path.clone()],
        root: TgiDto::from(lot_id),
        root_package_path: None,
    })
    .unwrap();
    let play = report
        .audio
        .iter()
        .find(|o| o.event_id == ids[3] && o.kind == 2)
        .unwrap();
    assert_eq!(play.media.len(), 1);
    assert_eq!(play.media[0].embedded_media_id, Some(ids[1]));
    let explicit = super::discovery::discover(super::discovery::DiscoveryRequest {
        package_paths: vec![
            result.output_path.clone(),
            source.to_string_lossy().into_owned(),
        ],
        root: lot_id.into(),
        root_package_path: Some(result.output_path),
    })
    .unwrap();
    assert!(
        explicit
            .bindings
            .iter()
            .any(|b| b.binding.property == 0x0BFF56D5 && b.binding.id == ids[3])
    );
    assert!(
        !explicit
            .bindings
            .iter()
            .any(|b| b.binding.property == 0x0BFF56D5 && b.binding.id == 0xA82090A0),
        "explicit source package must win over same-TGI baseline"
    );
    let native = super::discovery::discover(super::discovery::DiscoveryRequest {
        package_paths: vec![
            game.join("SimCity_Game.package")
                .to_string_lossy()
                .into_owned(),
            game.join("SimCity_Audio_Banks.package")
                .to_string_lossy()
                .into_owned(),
            game.join("SimCity_Audio_Streams.package")
                .to_string_lossy()
                .into_owned(),
            game.join("SimCity_Audio_MusicStreams.package")
                .to_string_lossy()
                .into_owned(),
        ],
        root: lot_native_id.into(),
        root_package_path: None,
    })
    .unwrap();
    assert!(
        native
            .audio
            .iter()
            .any(|o| o.event_id == 0xA82090A0 && !o.media.is_empty()),
        "native query event should resolve actual media, not only a Bank ID"
    );
}

#[test]
#[ignore = "requires native game packages and both media tools; no game launch"]
fn native_music_clip_resolves_stream_and_matches_pcm_interval() {
    let tools = tools();
    let scratch = Scratch::new().unwrap();
    let game = game_data();
    let p = Package::open(game.join("SimCity_Audio_Banks.package")).unwrap();
    let e = p
        .entries()
        .iter()
        .find(|e| e.id.type_id == 0x0A4D8D09 && e.id.instance == 0xBE1E8925)
        .unwrap();
    let bank = Bank::parse(&p.read(e).unwrap()).unwrap();
    let track = bank
        .describe(bank.objects.iter().find(|o| o.id == 0x1FE4F052).unwrap())
        .unwrap();
    let clip = track.clips[0].clone();
    assert_eq!(clip.begin_trim, 62000.0);
    assert_eq!(clip.duration_ms(), 40000.0);
    let src = &track.sources[0];
    let key = sc_audio::bank::stream_resource_key(src.file_id, src.plugin);
    let streams = Package::open(game.join("SimCity_Audio_MusicStreams.package")).unwrap();
    let media = streams
        .read(streams.entries().iter().find(|e| e.id == key).unwrap())
        .unwrap();
    let input = scratch.0.join("native.wem");
    std::fs::write(&input, media).unwrap();
    let output = scratch.0.join("native-clip.wem");
    let mut r = request(&input, &output);
    r.channels = 2;
    r.sample_rate = 44100;
    r.clip = Some(clip);
    let result = convert(r).unwrap();
    assert_eq!(result.pcm.frames, 1764000);
    assert_eq!(result.source_frame_adjustment, 1);
    let reference_wav = scratch.0.join("reference.wav");
    media_tools::run(
        "vgmstream",
        Path::new(tools.vgmstream.path.as_ref().unwrap()),
        &[
            "-i".into(),
            "-o".into(),
            reference_wav.as_os_str().into(),
            input.as_os_str().into(),
        ],
    )
    .unwrap();
    let reference = scratch.0.join("reference.pcm");
    let args: Vec<OsString> = vec![
        "-nostdin".into(),
        "-v".into(),
        "error".into(),
        "-i".into(),
        reference_wav.as_os_str().into(),
        "-af".into(),
        "atrim=start_sample=2734200:end_sample=4498200".into(),
        "-c:a".into(),
        "pcm_s16le".into(),
        "-f".into(),
        "s16le".into(),
        reference.as_os_str().into(),
    ];
    media_tools::run(
        "ffmpeg",
        Path::new(tools.ffmpeg.path.as_ref().unwrap()),
        &args,
    )
    .unwrap();
    let wem = std::fs::read(output).unwrap();
    assert_eq!(
        pcm::parse(&wem).unwrap().samples,
        std::fs::read(reference).unwrap()
    );
}

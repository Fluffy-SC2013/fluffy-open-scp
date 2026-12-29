//! Synthetic PCM transients only. No retail assets are opened or played.
use super::{
    AUDIO, BANK_TYPE, Format, Panel, Scratch, Services, Tgi, VIDEO, package, player, service,
    show_format, write,
};
use dbpf::{OverlayEntry, Package, ResourceId};
use sc_audio::{
    bank::{BANK_GROUP, Bank, Chunk, Object},
    pcm,
};
use std::{fs, path::PathBuf};
fn scratch() -> std::sync::Arc<Scratch> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/browser-media-tests");
    Scratch::in_root(&root).unwrap()
}
fn pulse(amplitude: i16) -> Vec<u8> {
    let mut samples = vec![0; 4800];
    samples[16..18].copy_from_slice(&amplitude.to_le_bytes());
    samples[18..20].copy_from_slice(&(-amplitude).to_le_bytes());
    pcm::encode(&samples, 1, 48000).unwrap()
}
fn ints(numbers: &[u32]) -> Vec<u8> {
    numbers.iter().copied().flat_map(u32::to_le_bytes).collect()
}
fn synthetic_bank() -> Bank {
    // Same bounded Sound layout as sc_audio::bank_tests::fixture, with two
    // independent DIDX entries so falling back to the first is detectable.
    let mut data = vec![];
    let mut index = vec![];
    let mut objects = vec![];
    for (id, amplitude) in [(10, 100i16), (11, 200)] {
        let clip = pulse(amplitude);
        index.extend(ints(&[id, data.len() as u32, clip.len() as u32]));
        let mut payload = ints(&[0x0001_0001, 0, id, id, 0, clip.len() as u32]);
        payload.extend([0; 3]);
        payload.extend(ints(&[99, 0]));
        payload.extend([0; 24]);
        objects.push(Object {
            kind: 2,
            id: id + 10,
            payload,
        });
        data.extend(clip)
    }
    Bank {
        id: 1,
        objects,
        chunks: vec![
            Chunk {
                tag: *b"BKHD",
                data: ints(&[65, 1, 0]),
            },
            Chunk {
                tag: *b"HIRC",
                data: vec![],
            },
            Chunk {
                tag: *b"DIDX",
                data: index,
            },
            Chunk {
                tag: *b"DATA",
                data,
            },
        ],
    }
}
#[test]
fn resource_menu_exposes_only_relevant_media_formats() {
    for format in [Format::Wav, Format::Ogg, Format::Flac, Format::Mp3] {
        assert!(show_format(BANK_TYPE, format) && show_format(AUDIO, format));
        assert!(!show_format(VIDEO, format) && !show_format(0, format))
    }
    for format in [Format::Vp6, Format::Mp4] {
        assert!(show_format(VIDEO, format));
        assert!(!show_format(AUDIO, format) && !show_format(BANK_TYPE, format))
    }
    assert!(show_format(BANK_TYPE, Format::Raw));
    assert!(show_format(0, Format::Glb))
}
#[test]
fn selected_source_export_and_copy_writeback_preserve_other_media_and_original() {
    let folder = scratch();
    let input = folder.0.join("synthetic.package");
    let output = folder.0.join("copy.package");
    let replacement = folder.0.join("replacement.wem");
    let id = ResourceId {
        type_id: BANK_TYPE,
        group: BANK_GROUP,
        instance: 1,
    };
    let other = ResourceId {
        type_id: 0x1122,
        group: 0,
        instance: 2,
    };
    let original = dbpf::write_uncompressed_overlay(&[
        OverlayEntry::new(id, synthetic_bank().encode().unwrap()),
        OverlayEntry::new(other, b"untouched".to_vec()),
    ])
    .unwrap();
    fs::write(&input, &original).unwrap();
    fs::write(&replacement, pulse(3300)).unwrap();
    // Pre-create the isolated store so the Windows legacy fallback is never selected.
    drop(sc_store::Store::open(folder.0.join("openscp.db")).unwrap());
    let app = Services::open(service::Paths {
        local: folder.0.clone(),
        roaming: folder.0.clone(),
        resources: folder.0.clone(),
    })
    .unwrap();
    let request = package::OpenPackageRequest {
        path: input.display().to_string(),
    };
    let handle = app
        .block_on(package::open_package(&app.state, request))
        .unwrap()
        .package
        .package_id;
    let mut panel = Panel::load(&app, handle, Tgi::from(id)).unwrap();
    assert_eq!(panel.rows.len(), 2);
    panel.index = Some(1);
    let target = panel.current().unwrap().target.as_ref().unwrap().clone();
    assert_eq!(target.media_id, Some(11));
    let samples = target.bytes(&app).unwrap();
    assert_eq!(samples, pulse(200));
    let raw = folder.0.join("second.wem");
    write::write_new(&raw, &samples).unwrap();
    assert!(write::write_new(&raw, &pulse(50)).is_err());
    assert_eq!(fs::read(&raw).unwrap(), pulse(200));
    if service::detect_media_tools().vgmstream.available {
        let file = folder.0.join("selected.wav");
        let job = app
            .block_on(package::export(
                &app.state,
                package::ExportRequest {
                    package_id: target.package_id,
                    tgi: target.tgi.clone(),
                    format: Format::Wav,
                    output_path: file.display().to_string(),
                    media_id: target.media_id,
                },
            ))
            .unwrap();
        for _ in 0..150 {
            let status = app
                .block_on(package::export_status(&app.state, job.job_id))
                .unwrap();
            assert_ne!(status.phase, "failed", "{:?}", status.error);
            if status.phase == "succeeded" {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100))
        }
        let decoded = fs::read(&file).unwrap();
        assert!(decoded.starts_with(b"RIFF"));
        assert!(decoded.windows(4).any(|w| w == [200, 0, 56, 255]));
    }
    let src = panel.original.take().unwrap();
    assert!(
        app.block_on(write::replace(
            src.clone(),
            target.clone(),
            &replacement,
            &input,
            &folder
        ))
        .is_err()
    );
    let report = app
        .block_on(write::replace(
            src.clone(),
            target.clone(),
            &replacement,
            &output,
            &folder,
        ))
        .unwrap();
    assert_eq!(report.changed_resources, 1);
    assert_eq!(report.total_resources, 2);
    assert!(
        app.block_on(write::replace(src, target, &replacement, &output, &folder))
            .is_err()
    );
    let copy = Package::open(&output).unwrap();
    let bank = Bank::parse(&copy.read(copy.entry(id).unwrap()).unwrap()).unwrap();
    assert_eq!(bank.media_bytes(10).unwrap(), pulse(100));
    assert_eq!(bank.media_bytes(11).unwrap(), pulse(3300));
    assert_eq!(copy.read(copy.entry(other).unwrap()).unwrap(), b"untouched");
    assert_eq!(fs::read(&input).unwrap(), original);
    assert!(
        app.block_on(package::close_package(&app.state, handle))
            .is_ok()
    );
}
#[test]
fn raw_wem_does_not_deploy_to_a_game_data_directory() {
    let folder = scratch();
    let path = folder.0.join("SimCityData");
    fs::create_dir(&path).unwrap();
    assert!(write::write_new(&path.join("asset.wem"), &pulse(8)).is_err());
    fs::remove_dir(&path).unwrap();
}
#[test]
#[ignore = "requires installed vgmstream and FFmpeg"]
fn local_decoders_read_a_transient_and_bounded_silent_video() {
    let folder = scratch();
    fs::write(folder.0.join("source.wem"), pulse(4000)).unwrap();
    let peaks = player::decode_audio(&folder).unwrap();
    assert_eq!(peaks.len(), 64);
    assert!(peaks.into_iter().any(|n| n > 0.1));
    let ffmpeg = service::detect_media_tools().ffmpeg.path.unwrap();
    let mut args: Vec<std::ffi::OsString> = [
        "-v",
        "error",
        "-nostdin",
        "-f",
        "lavfi",
        "-i",
        "color=blue:s=96x64:r=20:d=2.2",
        "-an",
        "-c:v",
        "mpeg4",
        "-f",
        "avi",
    ]
    .into_iter()
    .map(Into::into)
    .collect();
    args.push(folder.0.join("source.vp6").into());
    service::media_tools::run("ffmpeg", std::path::Path::new(&ffmpeg), &args).unwrap();
    let first = player::decode_video(&folder, 0).unwrap();
    assert_eq!(first.len(), 40);
    assert!(first.front().unwrap().get_pixel(240, 135)[0] > 235);
    let last = player::decode_video(&folder, 40).unwrap();
    assert_eq!(last.len(), 4)
}

#[test]
fn hide_missing_decoders_without_losing_direct_exports_or_bank_inspection() {
    use super::{AUDIO, BANK_TYPE, Codecs, Format, VIDEO};
    for audio in [false, true] {
        for video in [false, true] {
            let c = Codecs { audio, video };
            assert!(c.preview(AUDIO) && c.preview(BANK_TYPE));
            assert_eq!(c.preview(VIDEO), video);
            assert!(c.export(Format::Raw) && c.export(Format::Vp6));
            assert_eq!(c.export(Format::Wav), audio);
            assert_eq!(c.export(Format::Mp4), video);
            for f in [Format::Flac, Format::Ogg, Format::Mp3] {
                assert_eq!(c.export(f), audio && video);
            }
        }
    }
}

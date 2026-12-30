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
fn selected_source_export_preserves_bank_and_all_other_media() {
    let folder = scratch();
    let input = folder.0.join("synthetic.package");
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
    let copy = Package::open(&input).unwrap();
    let bank = Bank::parse(&copy.read(copy.entry(id).unwrap()).unwrap()).unwrap();
    assert_eq!(bank.media_bytes(10).unwrap(), pulse(100));
    assert_eq!(bank.media_bytes(11).unwrap(), pulse(200));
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
    player::test_clip(folder);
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

#[cfg(all(feature = "overview-tests", feature = "shell-smoke", debug_assertions))]
#[test]
fn audio_source_layout_keeps_the_file_and_key_visible() {
    use super::super::headless::{fixture, select};
    use gpui::{TestAppContext, px, size};
    let mut app = TestAppContext::single();
    let (view, cx) = fixture(&mut app);
    for (bank, width) in [(false, 358.), (true, 556.)] {
        select(&view, cx, if bank { BANK_TYPE } else { AUDIO }, 40, false);
        cx.simulate_resize(size(px(width), px(590.)));
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                let b = &mut s.shell.browser;
                b.media = Some(Panel {
                    rows: vec![super::Sound {
                        id: 255,
                        object: 0,
                        kind: 0,
                        bank: bank.then(|| "Test_MEDIA".into()),
                        references: 3,
                        state: "ready".into(),
                        target: Some(super::Target {
                            package_id: 1,
                            tgi: b.selected.clone().unwrap(),
                            media_id: bank.then_some(255),
                        }),
                        file: "SimCity_Audio_Streams.package".into(),
                        bytes: 123456,
                        candidates: 1,
                    }],
                    notes: vec![],
                    index: Some(0),
                    page: 0,
                    query: None,
                    bank,
                    video_bytes: 0,
                    filtered: vec![0],
                    pending: None,
                    decode_error: None,
                    player: None,
                    report: None,
                });
                cx.notify()
            })
        });
        cx.run_until_parked();
        check_audio_layout(cx, width, width, 590., bank, false);
    }
}

#[cfg(all(feature = "overview-tests", feature = "shell-smoke", debug_assertions))]
fn check_audio_layout(
    cx: &mut gpui::VisualTestContext,
    width: f32,
    right: f32,
    height: f32,
    bank: bool,
    player: bool,
) {
    use gpui::px;
    let [file, key, extra, wem] = [
        "audio-source-name",
        "audio-source-key",
        "audio-source-extra",
        "audio-wem",
    ]
    .map(|id| cx.debug_bounds(id).expect(id));
    for rect in [file, key, extra, wem] {
        assert!(
            rect.size.width > px(0.)
                && rect.size.height > px(0.)
                && rect.left() >= px(right - width - 1.)
                && rect.right() <= px(right)
                && rect.bottom() <= px(height),
            "{width}: {rect:?}"
        );
    }
    assert!(
        file.size.width >= px(width - 40.) && file.size.height <= px(19.),
        "file {file:?}"
    );
    // Check the intrinsic text extent, not just its full-width clipping parent.
    let text = cx
        .debug_bounds("audio-source-text")
        .expect("audio filename");
    assert!(
        text.left() == file.left()
            && text.size.width > px(120.)
            && text.size.height <= px(19.)
            && text.bottom() <= file.bottom() + px(1.),
        "{width}: filename {text:?} within {file:?}"
    );
    assert!(file.bottom() <= key.top() && key.left() >= file.left() && key.right() <= extra.left());
    assert_eq!(key.center().y, extra.center().y);
    assert!(key.bottom() <= wem.top() && extra.bottom() <= wem.top());
    if bank {
        let list = cx.debug_bounds("audio-source-list").unwrap();
        let row = cx.debug_bounds("audio-row-0").unwrap();
        let location = cx.debug_bounds("audio-track-location-0").unwrap();
        assert!(
            list.size.height >= px(if player { 90. } else { 44. })
                && (row.size.height - px(44.)).abs() <= px(1.),
            "{width}: {list:?} {row:?}"
        );
        assert!(
            location.size.height <= px(19.)
                && location.size.width > px(125.)
                && location.bottom() <= row.bottom()
        );
        assert!(row.top() >= list.top() && row.bottom() <= list.bottom());
        if player {
            let play = cx.debug_bounds("media-play").unwrap();
            let seek = cx.debug_bounds("media-seek").unwrap();
            assert!(list.bottom() <= play.top() && play.bottom() <= file.top());
            assert!(
                play.right() <= seek.left()
                    && seek.right() <= px(right)
                    && seek.size.width > px(60.)
            );
        }
    }
}

#[cfg(all(feature = "overview-tests", feature = "shell-smoke", debug_assertions))]
#[test]
#[ignore = "offline Eco_Health bank and stream packages, no playback"]
fn retail_eco_health_source_layout() {
    use gpui::AppContext;
    use gpui::{TestAppContext, px, size};
    let media_root = std::path::PathBuf::from(std::env::var("OPENSCP_AUDIO_DATA").unwrap());
    let folder = scratch();
    drop(sc_store::Store::open(folder.0.join("openscp.db")).unwrap());
    let app = std::sync::Arc::new(
        Services::open(service::Paths {
            local: folder.0.clone(),
            roaming: folder.0.clone(),
            resources: folder.0.clone(),
        })
        .unwrap(),
    );
    let open = |name: &str| {
        app.block_on(package::open_package(
            &app.state,
            package::OpenPackageRequest {
                path: media_root.join(name).display().to_string(),
            },
        ))
        .unwrap()
    };
    open("SimCity_Audio_Streams.package");
    let source = open("SimCity_Audio_Banks.package");
    let tgi = Tgi {
        type_id: BANK_TYPE,
        group: 0x40490000,
        instance: 0x438104a5,
    };
    let mut test = TestAppContext::single();
    test.update(|cx| {
        gpui_component::init(cx);
        super::super::apply_controls(super::Palette::new(super::Locale(false), true), cx);
    });
    let mut owner = None;
    let (_, cx) = test.add_window_view(|w, cx| {
        let v = cx.new(|cx| {
            let mut s = super::Studio::new(w, cx);
            s.smoke = true;
            s.shell.page = super::Page::Packages;
            s.shell.browser.workspace.sizes = [0.2, 0.4];
            s
        });
        owner = Some(v.clone());
        gpui_component::Root::new(v, w, cx)
    });
    let view = owner.unwrap();
    cx.simulate_resize(size(px(1706.), px(1000.)));
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            s.shell.services = Some(app.clone());
            s.shell.working = false;
            s.shell.browser.workspace.remember(source.clone());
            s.shell.browser.current = Some(source);
            s.shell.browser.workspace.codecs = super::Codecs::default();
            s.resource_preview(tgi.clone(), w, cx)
        })
    });
    cx.run_until_parked();
    let target = cx.update(|_, cx| {
        let b = &view.read(cx).shell.browser;
        let m = b.media.as_ref().expect("Eco_Health should open");
        assert_eq!(m.rows.len(), 127);
        let current = m.current().expect("selected stream");

        assert_eq!(current.id, 0x032fd4e9);
        assert_eq!(current.file, "SimCity_Audio_Streams.package");
        current.target.clone().unwrap()
    });
    let mut audio = player::audio(&app, &target).unwrap();
    audio.test_duration(24000);
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            audio.attach(cx);
            let b = &mut s.shell.browser;
            b.workspace.codecs.audio = true;
            b.media.as_mut().unwrap().player = Some(audio);
            cx.notify();
        })
    });
    for (width, height) in [(572., 1000.), (358., 850.), (710., 1010.)] {
        cx.simulate_resize(size(px(1706.), px(height)));
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                let ws = &mut s.shell.browser.workspace;
                let bounds = ws.bounds.get();

                ws.sizes[1] = width / f32::from(bounds.size.width);
                cx.notify();
            })
        });
        cx.run_until_parked();
        let bounds = cx.update(|_, cx| view.read(cx).shell.browser.workspace.bounds.get());
        check_audio_layout(
            cx,
            width,
            bounds.right().into(),
            bounds.bottom().into(),
            true,
            true,
        );
    }
}

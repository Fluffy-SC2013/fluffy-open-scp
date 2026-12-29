use super::*;
use service::audio_native::{
    conversion::{ImportRequest, audio_import},
    writeback::{BankEdit, MediaReplacement, WriteRequest, WriteResult, audio_write_package},
};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

#[derive(Clone)]
pub(super) struct Original {
    path: PathBuf,
    sha256: String,
}
impl Original {
    pub(super) fn read(path: &Path) -> Result<Self, CommandError> {
        let mut file = fs::File::open(path).map_err(support::invalid)?;
        if file.metadata().map_err(support::invalid)?.len() > 256 * 1024 * 1024 {
            return Err(support::invalid("audio.size"));
        }
        let mut hash = Sha256::new();
        let mut block = [0; 65536];
        loop {
            let n = file.read(&mut block).map_err(support::invalid)?;
            if n == 0 {
                break;
            }
            hash.update(&block[..n]);
        }
        Ok(Self {
            path: path.to_owned(),
            sha256: format!("{:x}", hash.finalize()),
        })
    }
}
pub(super) fn write_new(path: &Path, bytes: &[u8]) -> Result<(), CommandError> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("wem"))
        || !path
            .parent()
            .and_then(|p| p.canonicalize().ok())
            .is_some_and(|p| {
                !p.components()
                    .any(|v| v.as_os_str().eq_ignore_ascii_case("SimCityData"))
            })
    {
        return Err(support::invalid("media.output"));
    }
    let mut file = fs::File::create_new(path).map_err(support::invalid)?;
    if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(support::invalid(e));
    }
    Ok(())
}
pub(super) async fn replace(
    original: Original,
    target: Target,
    source: &Path,
    out: &Path,
    folder: &Scratch,
) -> Result<WriteResult, CommandError> {
    if !studio_tools::overlay_destination(out) {
        return Err(support::invalid("media.output"));
    }
    let media_id = target
        .media_id
        .ok_or_else(|| support::invalid("media.id"))?;
    // Already authored PCM is accepted as-is after validation. Other formats
    // follow the existing ffmpeg + vgmstream conversion and readback contract.
    let mut wem = source.to_owned();
    let pcm = source
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("wem"))
        && source
            .metadata()
            .is_ok_and(|s| s.len() <= sc_audio::pcm::MAX_PCM_BYTES as u64)
        && fs::read(source).is_ok_and(|b| sc_audio::pcm::parse(&b).is_ok());
    if !pcm {
        wem = folder.0.join("replacement.wem");
        audio_import(ImportRequest {
            input_path: source.to_string_lossy().into_owned(),
            output_path: wem.to_string_lossy().into_owned(),
            channels: 2,
            sample_rate: 48000,
            clip: None,
        })
        .await?;
    }
    audio_write_package(WriteRequest {
        package_path: original.path.to_string_lossy().into_owned(),
        expected_sha256: original.sha256,
        output_path: out.to_string_lossy().into_owned(),
        banks: vec![BankEdit {
            tgi: target.tgi,
            replacements: vec![MediaReplacement {
                media_id,
                wem_path: wem.to_string_lossy().into_owned(),
            }],
            clips: vec![],
        }],
        properties: vec![],
        imports: vec![],
        registrations: vec![],
        dependency_packages: vec![],
        overlay_only: false,
    })
    .await
}
impl Studio {
    pub(super) fn raw_wem(&mut self, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let Some(t) = self.shell.browser.audio_target() else {
            return;
        };
        let name = format!(
            "{:08X}-{:08X}.wem",
            t.tgi.instance,
            t.media_id.unwrap_or(t.tgi.instance)
        );
        let q = cx.prompt_for_new_path(&std::env::current_dir().unwrap_or_default(), Some(&name));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = q.await {
                let _ = this.update(cx, |s, cx| {
                    if s.shell.browser.audio_target().as_ref() != Some(&t) {
                        return;
                    }
                    s.service(
                        cx,
                        move |a| {
                            let data = t.bytes(a)?;
                            write_new(&path, &data)?;
                            Ok(path.display().to_string())
                        },
                        |s, file, _| {
                            if let Some(m) = &mut s.shell.browser.media {
                                m.report =
                                    Some(format!("{}  {file}", s.language.t("已导出", "Exported")))
                            }
                        },
                    )
                });
            }
        })
        .detach()
    }
    pub(super) fn replace_sound(&mut self, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let Some(t) = self.shell.browser.audio_target() else {
            return;
        };
        let Some(original) = self
            .shell
            .browser
            .media
            .as_ref()
            .and_then(|m| m.original.clone())
        else {
            return;
        };
        let l = self.language;
        let q = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                l.t(
                    "选择替换音频（WEM / WAV / OGG / MP3 / MP4）",
                    "Choose replacement audio (WEM / WAV / OGG / MP3 / MP4)",
                )
                .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = q.await
                && let Some(input) = paths.pop()
            {
                let name = format!(
                    "audio-{:08X}-{:08X}.package",
                    t.tgi.instance,
                    t.media_id.unwrap_or_default()
                );
                let Ok(out) = this.update(cx, |_, cx| {
                    cx.prompt_for_new_path(input.parent().unwrap_or(Path::new(".")), Some(&name))
                }) else {
                    return;
                };
                if let Ok(Ok(Some(path))) = out.await {
                    let _ = this.update(cx, |s, cx| {
                        if s.shell.browser.audio_target().as_ref() != Some(&t) {
                            return;
                        }
                        if !studio_tools::overlay_destination(&path) {
                            s.failed = Some(
                                l.t(
                                    "请选择 SimCityData 之外的新 .package 文件。",
                                    "Choose a new .package outside SimCityData.",
                                )
                                .into(),
                            );
                            cx.notify();
                            return;
                        }
                        s.service(
                            cx,
                            move |a| {
                                let folder = Scratch::new(a)?;
                                a.block_on(replace(original, t, &input, &path, &folder))
                            },
                            |s, report, _| {
                                let l = s.language;
                                if let Some(m) = &mut s.shell.browser.media {
                                    m.report = Some(format!(
                                        "{}  {} / {}  ·  {}\nSHA-256  {}",
                                        l.t(
                                            "副本已回读，变更资源",
                                            "Copy verified, resources changed"
                                        ),
                                        report.changed_resources,
                                        report.total_resources,
                                        report.output_path,
                                        report.sha256
                                    ))
                                }
                            },
                        )
                    });
                }
            }
        })
        .detach()
    }
}

use super::{Scratch, error, output_path, read_bounded};
use crate::{activity::CommandError, media_tools};
use sc_audio::{
    clip::{MusicClip, render_pcm16},
    pcm,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportRequest {
    pub input_path: String,
    pub output_path: String,
    pub channels: u16,
    pub sample_rate: u32,
    pub clip: Option<MusicClip>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub output_path: String,
    pub sha256: String,
    pub pcm: pcm::PcmInfo,
    pub codec: String,
    pub validation: String,
    pub clip_window: Option<sc_audio::clip::ClipWindow>,
    pub source_frame_adjustment: i64,
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn audio_import(request: ImportRequest) -> Result<ImportResult, CommandError> {
    crate::host::spawn_blocking(move || convert(request))
        .await
        .map_err(error)?
}
pub(super) fn convert(request: ImportRequest) -> Result<ImportResult, CommandError> {
    let input = PathBuf::from(&request.input_path)
        .canonicalize()
        .map_err(error)?;
    let extension = input
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !["ogg", "mp3", "mp4", "wav", "wem"].contains(&extension.as_str()) {
        return Err(error("supported audio inputs: ogg, mp3, mp4, wav, wem"));
    }
    // Validate output format before starting external processes.
    pcm::encode(&[0; 4], request.channels, request.sample_rate).map_err(error)?;
    if let Some(c) = &request.clip {
        c.validate().map_err(error)?;
    }
    if !input.is_file() {
        return Err(error("audio input must be a file"));
    }
    let output = output_path(&request.output_path, &[input.clone()])?;
    if output.extension().and_then(|s| s.to_str()) != Some("wem") {
        return Err(error("game PCM output must use .wem"));
    }
    let tools = media_tools::resolve_tools(
        &media_tools::application_dir()
            .ok_or_else(|| error("application directory unavailable"))?,
        std::env::var_os("PATH").as_deref(),
    );
    let ffmpeg = tools
        .ffmpeg
        .path
        .ok_or_else(|| CommandError::new("tool_missing", "ffmpeg"))?;
    let vgm = tools
        .vgmstream
        .path
        .ok_or_else(|| CommandError::new("tool_missing", "vgmstream"))?;
    let scratch = Scratch::new()?;
    let decoded = scratch.0.join("decoded.wav");
    let source = if extension == "wem" {
        media_tools::run(
            "vgmstream",
            Path::new(&vgm),
            &[
                "-i".into(),
                "-o".into(),
                decoded.as_os_str().into(),
                input.as_os_str().into(),
            ],
        )
        .map_err(error)?;
        decoded
    } else {
        input
    };
    let raw = scratch.0.join("source.pcm");
    media_tools::run(
        "ffmpeg",
        Path::new(&ffmpeg),
        &pcm_args(&source, &raw, request.channels, request.sample_rate),
    )
    .map_err(error)?;
    let source = read_bounded(&raw)?;
    let source_frame_adjustment = match &request.clip {
        Some(c) => {
            (c.source_duration * f64::from(request.sample_rate) / 1000.0).round() as i64
                - (source.len() / usize::from(request.channels * 2)) as i64
        }
        None => 0,
    };
    let samples = match &request.clip {
        Some(c) => {
            render_pcm16(&source, request.channels, request.sample_rate, c).map_err(error)?
        }
        None => source,
    };
    let wem = pcm::encode(&samples, request.channels, request.sample_rate).map_err(error)?;
    let info = pcm::parse(&wem).map_err(error)?.info;
    let candidate = scratch.0.join("candidate.wem");
    std::fs::write(&candidate, &wem).map_err(error)?;
    let check = scratch.0.join("check.wav");
    media_tools::run(
        "vgmstream",
        Path::new(&vgm),
        &[
            "-i".into(),
            "-o".into(),
            check.as_os_str().into(),
            candidate.as_os_str().into(),
        ],
    )
    .map_err(error)?;
    let check_pcm = scratch.0.join("check.pcm");
    media_tools::run(
        "ffmpeg",
        Path::new(&ffmpeg),
        &pcm_args(&check, &check_pcm, request.channels, request.sample_rate),
    )
    .map_err(error)?;
    if read_bounded(&check_pcm)? != samples {
        return Err(error("vgmstream PCM roundtrip mismatch"));
    }
    crate::atomic_fs::write_atomic(&output, &wem, false).map_err(error)?;
    Ok(ImportResult {
        output_path: output.to_string_lossy().into_owned(),
        sha256: format!("{:x}", Sha256::digest(&wem)),
        pcm: info,
        codec: "wwise-v65-pcm16-extensible".into(),
        validation: "vgmstream-pcm-roundtrip; game-runtime-pending".into(),
        clip_window: request
            .clip
            .map(|c| c.window(request.sample_rate))
            .transpose()
            .map_err(error)?,
        source_frame_adjustment,
    })
}
fn pcm_args(input: &Path, output: &Path, channels: u16, rate: u32) -> Vec<OsString> {
    vec![
        "-nostdin".into(),
        "-v".into(),
        "error".into(),
        "-n".into(),
        "-i".into(),
        input.as_os_str().into(),
        "-map".into(),
        "0:a:0".into(),
        "-vn".into(),
        "-ac".into(),
        channels.to_string().into(),
        "-ar".into(),
        rate.to_string().into(),
        "-c:a".into(),
        "pcm_s16le".into(),
        "-fs".into(),
        (sc_audio::pcm::MAX_PCM_BYTES + 4).to_string().into(),
        "-f".into(),
        "s16le".into(),
        output.as_os_str().into(),
    ]
}

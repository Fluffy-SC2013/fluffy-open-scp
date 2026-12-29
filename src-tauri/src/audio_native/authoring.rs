use super::{error, output_path, read_bounded};
use crate::activity::CommandError;
use sc_audio::bank::Bank;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthorRequest {
    pub template_path: String,
    pub template_sha256: String,
    pub template_sound: u32,
    pub wem_path: String,
    pub output_path: String,
    /// bank, media, sound, play event, stop event, first action (second = first+1).
    pub ids: [u32; 6],
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthorResult {
    pub bank_id: u32,
    pub output_bus: u32,
    pub sha256: String,
    pub output_path: String,
    pub validation: String,
}
#[cfg_attr(tauri_host, tauri::command)]
pub async fn audio_author_bank(request: AuthorRequest) -> Result<AuthorResult, CommandError> {
    crate::host::spawn_blocking(move || {
        let template_path = PathBuf::from(&request.template_path);
        let wem_path = PathBuf::from(&request.wem_path);
        let output = output_path(
            &request.output_path,
            &[template_path.clone(), wem_path.clone()],
        )?;
        let template = read_bounded(&template_path)?;
        if format!("{:x}", Sha256::digest(&template))
            != request.template_sha256.to_ascii_lowercase()
        {
            return Err(error("template bank hash mismatch"));
        }
        let bank = Bank::parse(&template).map_err(error)?;
        let (bank, bus) = Bank::author_pcm(
            &bank,
            request.template_sound,
            request.ids,
            &read_bounded(&wem_path)?,
        )
        .map_err(error)?;
        let bytes = bank.encode().map_err(error)?;
        crate::atomic_fs::write_atomic(&output, &bytes, false).map_err(error)?;
        Ok(AuthorResult {
            bank_id: bank.id,
            output_bus: bus,
            sha256: format!("{:x}", Sha256::digest(&bytes)),
            output_path: output.to_string_lossy().into_owned(),
            validation:
                "native-standalone-template; requires-bank-registration-and-runtime-acceptance"
                    .into(),
        })
    })
    .await
    .map_err(error)?
}

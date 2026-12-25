//! Opt-in audio authoring infrastructure, separate from frozen asset recipes.
pub(crate) mod authoring;
pub(crate) mod conversion;
pub(crate) mod discovery;
#[cfg(test)]
mod tests;
pub(crate) mod writeback;

use crate::activity::CommandError;
use std::path::{Path, PathBuf};
fn error(e: impl std::fmt::Display) -> CommandError {
    CommandError::new("audio_contract", e.to_string())
}
fn read_bounded(path: &Path) -> Result<Vec<u8>, CommandError> {
    let size = std::fs::metadata(path).map_err(error)?.len();
    if size > 256 * 1024 * 1024 {
        return Err(error("audio input exceeds 256 MiB"));
    }
    let data = std::fs::read(path).map_err(error)?;
    if data.len() > 256 * 1024 * 1024 {
        return Err(error("audio input exceeds 256 MiB"));
    }
    Ok(data)
}
fn output_path(value: &str, sources: &[PathBuf]) -> Result<PathBuf, CommandError> {
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err(error("audio output must be absolute"));
    }
    let parent = path
        .parent()
        .ok_or_else(|| error("output has no parent"))?
        .canonicalize()
        .map_err(error)?;
    // This facility writes project artifacts, never deploys into the game.
    if parent.components().any(|p| {
        p.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case("SimCityData")
    }) {
        return Err(error("audio authoring cannot write into SimCityData"));
    }
    let target = parent.join(
        path.file_name()
            .ok_or_else(|| error("output has no filename"))?,
    );
    if target.exists()
        || sources
            .iter()
            .any(|p| p.canonicalize().ok().as_ref() == Some(&target))
    {
        return Err(error("audio authoring requires a new output path"));
    }
    Ok(target)
}
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Result<Self, CommandError> {
        let base = std::env::temp_dir();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(error)?
            .as_nanos();
        let path = base.join(format!("openscp-audio-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&path).map_err(error)?;
        Ok(Self(path))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if let (Ok(root), Ok(target)) = (std::env::temp_dir().canonicalize(), self.0.canonicalize())
        {
            if target.parent() == Some(root.as_path())
                && target.file_name().is_some_and(|n| {
                    n.to_string_lossy()
                        .starts_with(&format!("openscp-audio-{}-", std::process::id()))
                })
            {
                let _ = std::fs::remove_dir_all(target);
            }
        }
    }
}

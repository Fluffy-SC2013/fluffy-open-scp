use std::io;

pub type Result<T> = std::result::Result<T, Error>;

/// Machine-readable diagnostics; hosts translate codes instead of parsing prose.
#[derive(Debug, thiserror::Error)]
#[error("{code} during {phase}{location}: {detail}", location = path.as_ref().map(|p| format!(" ({p})")).unwrap_or_default())]
pub struct Error {
    pub code: &'static str,
    pub phase: &'static str,
    pub path: Option<String>,
    pub detail: String,
}

impl Error {
    pub(crate) fn new(code: &'static str, phase: &'static str, detail: impl ToString) -> Self {
        Self {
            code,
            phase,
            path: None,
            detail: detail.to_string(),
        }
    }
    pub(crate) fn at(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }
}

impl From<io::Error> for Error {
    fn from(value: io::Error) -> Self {
        Self::new("io_error", "archive", value)
    }
}
impl From<zip::result::ZipError> for Error {
    fn from(value: zip::result::ZipError) -> Self {
        Self::new("invalid_zip", "archive", value)
    }
}

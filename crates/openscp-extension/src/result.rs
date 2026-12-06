//! Bounded structured CLI results, without trusting file paths as authorization.
use crate::{Error, unique::Unique};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Maximum structured result bytes before parsing.
pub const MAX_RESULT_BYTES: usize = 1024 * 1024;

/// Tool-produced artifact reference, still requiring host path/hash verification.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Artifact {
    /// Relative task-local file, never an installation target.
    pub path: String,
    /// Optional presentation classification.
    pub kind: Option<String>,
}

/// Diagnostic severity from an external tool.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Informational.
    Info,
    /// Warning.
    Warning,
    /// Error.
    Error,
}

/// An external tool diagnostic; raw text is never interpreted as a host command.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Diagnostic {
    /// Severity, independent of the process exit status.
    pub severity: Severity,
    /// Original source message.
    pub message: String,
    /// Optional source diagnostic identity.
    pub code: Option<String>,
}

/// Optional structured result; a successful parse does not imply a successful task.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TaskResult {
    /// Optional source summary.
    pub summary: Option<String>,
    /// Artifact references to verify after process-tree cleanup.
    #[serde(default)]
    pub artifacts: Vec<Artifact>,
    /// Source diagnostics, preserved alongside host failures.
    #[serde(default)]
    pub diagnostics: Vec<Diagnostic>,
}

impl TaskResult {
    /// Reject oversized results, duplicate keys and escaping paths before host I/O.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_RESULT_BYTES {
            return Err(Error::LimitExceeded);
        }
        let value: Value = serde_json::from_slice::<Unique>(bytes)
            .map_err(|e| Error::InvalidResult(e.to_string()))?
            .0;
        let result: Self =
            serde_json::from_value(value).map_err(|e| Error::InvalidResult(e.to_string()))?;
        if result.artifacts.len() > 256 || result.diagnostics.len() > 256 {
            return Err(Error::LimitExceeded);
        }
        if result
            .artifacts
            .iter()
            .any(|a| !crate::manifest::safe_relative(&a.path))
        {
            return Err(Error::InvalidResult(
                "artifact path must be task-relative".into(),
            ));
        }
        Ok(result)
    }
}

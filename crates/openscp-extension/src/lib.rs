#![forbid(unsafe_code)]
//! Language-independent extension declarations, compatibility and explicit CLI plans.
//!
//! This crate performs no process execution, discovery, authorization or filesystem writes.
//! A plan is a description, never permission to execute a community program.

mod capability;
mod dispatch;
mod llm;
pub use llm::*;
mod manifest;
mod native;
pub use native::*;
mod plan;
mod project;
mod result;
mod unique;

pub use capability::*;
pub use dispatch::*;
pub use manifest::{Availability, Command, Entry, Exec, Manifest, Text};
pub use plan::{Context, ExecPlan, plan_exec};
pub use project::*;
pub use result::{Artifact, Diagnostic, MAX_RESULT_BYTES, Severity, TaskResult};

/// Authoring schema shared with non-Rust tools.
pub const MANIFEST_SCHEMA: &str = include_str!("../schema/manifest-v1.schema.json");
/// Maximum UTF-8 manifest input before parsing.
pub const MAX_MANIFEST_BYTES: usize = 1024 * 1024;

/// Stable diagnostic codes, with original details retained for inspection.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Invalid tool-produced result document.
    #[error("extension.invalid_result: {0}")]
    InvalidResult(String),
    /// Input or collection exceeds the contract's bounds.
    #[error("extension.limit_exceeded")]
    LimitExceeded,
    /// JSON syntax, duplicate keys or invalid typed fields.
    #[error("extension.invalid_manifest: {0}")]
    InvalidManifest(String),
    /// The manifest requires an unsupported format major.
    #[error("extension.unsupported_manifest: {0}")]
    UnsupportedManifest(u64),
    /// A command is absent or has an invalid execution declaration.
    #[error("extension.invalid_command: {0}")]
    InvalidCommand(String),
    /// Caller did not supply necessary context or an absolute directory.
    #[error("extension.invalid_context: {0}")]
    InvalidContext(String),
    /// A command must stay disabled for the supplied host capabilities.
    #[error("extension.unavailable: {0}")]
    Unavailable(String),
}

impl Error {
    /// Stable machine-readable classification, independent of details.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidResult(_) => "extension.invalid_result",
            Self::LimitExceeded => "extension.limit_exceeded",
            Self::InvalidManifest(_) => "extension.invalid_manifest",
            Self::UnsupportedManifest(_) => "extension.unsupported_manifest",
            Self::InvalidCommand(_) => "extension.invalid_command",
            Self::InvalidContext(_) => "extension.invalid_context",
            Self::Unavailable(_) => "extension.unavailable",
        }
    }
}

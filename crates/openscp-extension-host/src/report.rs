//! Serializable task records, keeping source failures separate from verification.
use openscp_extension::TaskResult;
use serde::Serialize;
use std::path::PathBuf;

/// Task lifecycle phase, independent from the tool's own diagnostic messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    /// Authorization callback.
    Authorization,
    /// Directory/executable checks.
    Preparation,
    /// Process creation.
    Spawn,
    /// Tool operation.
    Execution,
    /// Pipe/process-tree cleanup.
    Cleanup,
    /// Result parsing/artifact verification.
    ResultValidation,
}

/// Overall outcome. Interrupted tasks never claim rollback or safe retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// Successful process and declared result verification.
    Succeeded,
    /// Explicit failure with original diagnostics.
    Failed,
    /// No process was started.
    Denied,
    /// No free slot; no process was started.
    Busy,
    /// Cancellation or timeout before process creation.
    CancelledBeforeStart,
    /// Started task was interrupted; side effects may exist.
    CancelledUnknownOutcome,
    /// Deadline exceeded; side effects may exist.
    TimedOutUnknownOutcome,
    /// Supervisor cannot establish a reliable final result.
    UnknownOutcome,
}

/// Bounded raw source log tail; decode lossily only at the presentation edge.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Log {
    /// Last retained bytes.
    pub bytes: Vec<u8>,
    /// Total observed byte count.
    pub total_bytes: u64,
    /// Whether earlier bytes were dropped.
    pub truncated: bool,
    /// Pipe reached EOF without a reader error.
    pub complete: bool,
    /// Original read error, if any.
    pub error: Option<String>,
}

/// A source/host error with stable classification and original detail.
#[derive(Debug, Clone, Serialize)]
pub struct Failure {
    /// Host-localizable error code.
    pub code: String,
    /// Unmodified error detail, not a replacement for a stable error code.
    pub detail: String,
}

/// A verified task-local regular file; consumers recheck this hash before use.
#[derive(Debug, Clone, Serialize)]
pub struct VerifiedArtifact {
    /// Canonical path, never an installation target.
    pub path: PathBuf,
    /// Complete SHA-256 file identity.
    pub sha256: String,
    /// Verified file length.
    pub bytes: u64,
    /// Optional presentation-only classification.
    pub kind: Option<String>,
}

/// Host-owned task record, suitable for an application's Actions adapter.
#[derive(Debug, Clone, Serialize)]
pub struct Report {
    /// Namespaced extension identity.
    pub extension_id: String,
    /// Extension-local command identity.
    pub command_id: String,
    /// Source plugin version for audit correlation.
    pub extension_version: String,
    /// Executable actually reviewed for this invocation.
    pub executable: PathBuf,
    /// Complete executable SHA-256 at authorization time.
    pub executable_sha256: String,
    /// Selected task directory, including for a denied invocation that created none.
    pub task_dir: PathBuf,
    /// Overall task outcome.
    pub outcome: Outcome,
    /// Last task phase or failure location.
    pub phase: Phase,
    /// Raw process exit code, if one is available.
    pub exit_code: Option<i32>,
    /// Independently retained stdout bytes.
    pub stdout: Log,
    /// Independently retained stderr bytes.
    pub stderr: Log,
    /// Host failures alongside raw process output.
    pub failures: Vec<Failure>,
    /// Parsed source diagnostics/result, even when artifact validation fails.
    pub result: Option<TaskResult>,
    /// Verified artifacts; empty if any result verification failed.
    pub artifacts: Vec<VerifiedArtifact>,
}

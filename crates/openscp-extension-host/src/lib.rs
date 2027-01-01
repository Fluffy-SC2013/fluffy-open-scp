#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![doc = include_str!("../README.md")]
//! Explicitly authorized, bounded CLI supervision without an application framework.
//! A host instance owns its concurrency budget; no global process or permission state.

mod files;
mod logs;
mod report;
mod supervise;
mod tools;
pub use tools::{ToolContext, ToolExecutor, ToolRegistry};

use openscp_extension::{Context, ExecPlan, Manifest, plan_exec};
pub use report::{Failure, Log, Outcome, Phase, Report, VerifiedArtifact};
use std::{
    ffi::OsString,
    fs::File,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

/// Errors before process execution retain original sources and stable codes.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Original contract validation failure.
    #[error(transparent)]
    Contract(#[from] openscp_extension::Error),
    /// Original filesystem/process failure.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// Root, relative path or reparse point is unsafe for this operation.
    #[error("extension.host.invalid_path: {0}")]
    InvalidPath(PathBuf),
    /// Task directories are fresh; old outputs are never overwritten.
    #[error("extension.host.task_exists: {0}")]
    TaskExists(PathBuf),
    /// An executable could not be resolved to a regular native file.
    #[error("extension.host.executable_not_found: {0:?}")]
    ExecutableNotFound(OsString),
    /// Executable changed since preparation/authorization.
    #[error("extension.host.executable_changed")]
    ExecutableChanged,
    /// Per-file or task-wide artifact budget exceeded.
    #[error("extension.host.artifact_limit")]
    ArtifactLimit,
    /// Options exceed supported bounded ranges.
    #[error("extension.host.invalid_options")]
    InvalidOptions,
}
impl Error {
    /// Stable classification; details remain available through Display/source.
    pub fn code(&self) -> &str {
        match self {
            Self::Contract(e) => e.code(),
            Self::Io(_) => "extension.host.io",
            Self::InvalidPath(_) => "extension.host.invalid_path",
            Self::TaskExists(_) => "extension.host.task_exists",
            Self::ExecutableNotFound(_) => "extension.host.executable_not_found",
            Self::ExecutableChanged => "extension.host.executable_changed",
            Self::ArtifactLimit => "extension.host.artifact_limit",
            Self::InvalidOptions => "extension.host.invalid_options",
        }
    }
}

/// Explicit host resource policy. Plugins cannot override these values.
#[derive(Debug, Clone)]
pub struct Options {
    /// Shared active invocation limit, default four.
    pub max_concurrent: usize,
    /// Combined stdout/stderr retained bytes, split equally, default 4 MiB.
    pub log_bytes: usize,
    /// Per-file artifact/executable hashing budget, default 1 GiB.
    pub max_file_bytes: u64,
    /// Total declared artifact budget, default 4 GiB.
    pub max_artifact_bytes: u64,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            max_concurrent: 4,
            log_bytes: 4 * 1024 * 1024,
            max_file_bytes: 1024 * 1024 * 1024,
            max_artifact_bytes: 4 * 1024 * 1024 * 1024,
        }
    }
}

/// Exact, immutable invocation identity supplied to an application's authorization UI.
#[derive(Debug)]
pub struct Review {
    /// Parsed extension identity, never proof of publisher authenticity.
    pub extension_id: String,
    /// Plugin version, separate from binary content identity.
    pub extension_version: String,
    /// Local command identity.
    pub command_id: String,
    /// Resolved canonical native executable path, not a shell command.
    pub executable: PathBuf,
    /// SHA-256 of the executable only, not interpreter inputs/dependencies.
    pub executable_sha256: String,
    /// Exact invocation including argv, working directory and environment overrides.
    pub plan: ExecPlan,
    /// Fresh task root selected by the caller.
    pub task_dir: PathBuf,
}

/// Prepared invocation retaining its executable handle; cannot be forged or mutated.
#[derive(Debug)]
pub struct Prepared {
    review: Review,
    executable: File,
    directories: Vec<PathBuf>,
}
impl Prepared {
    /// Read-only authorization data; preparation creates no task directory.
    pub fn review(&self) -> &Review {
        &self.review
    }
}

/// Cloneable process host; clones share their concurrency budget.
#[derive(Debug, Clone)]
pub struct Host {
    options: Options,
    active: Arc<AtomicUsize>,
}
impl Host {
    /// Create a host with explicit bounded resource policy.
    pub fn new(options: Options) -> Result<Self, Error> {
        if !(1..=64).contains(&options.max_concurrent)
            || !(2..=64 * 1024 * 1024).contains(&options.log_bytes)
            || options.max_file_bytes == 0
            || options.max_artifact_bytes == 0
        {
            return Err(Error::InvalidOptions);
        }
        Ok(Self {
            options,
            active: Arc::new(AtomicUsize::new(0)),
        })
    }

    /// Parse original bytes, canonicalize inputs and hash the executable.
    /// Does not execute code, create directories or grant any permissions.
    pub fn prepare(
        &self,
        bytes: &[u8],
        command: &str,
        context: &Context,
    ) -> Result<Prepared, Error> {
        let manifest = Manifest::parse(bytes)?;
        let context = Context {
            extension_dir: files::directory(&context.extension_dir)?,
            project_dir: context
                .project_dir
                .as_deref()
                .map(files::directory)
                .transpose()?,
            task_dir: files::fresh_task(&context.task_dir)?,
        };
        let mut plan = plan_exec(
            &manifest,
            command,
            &context,
            &["core.command@1", "core.result-file@1"],
        )?;
        let path = files::executable(&plan.program)?;
        let mut executable = files::open_file(&path)?;
        let (sha256, _) = files::digest(&mut executable, self.options.max_file_bytes)?;
        plan.program = path.as_os_str().to_owned();
        let directories = std::iter::once(context.extension_dir.clone())
            .chain(context.project_dir.iter().cloned())
            .collect();
        Ok(Prepared {
            review: Review {
                extension_id: manifest.id,
                extension_version: manifest.version.to_string(),
                command_id: command.to_owned(),
                executable: path,
                executable_sha256: sha256,
                plan,
                task_dir: context.task_dir,
            },
            executable,
            directories,
        })
    }

    /// Execute once after a host-owned authorization decision for this exact review.
    /// Cancellation affects only owned children; no automatic retry or deployment.
    pub fn execute(
        &self,
        prepared: Prepared,
        authorize: impl FnOnce(&Review) -> bool,
        cancel: &AtomicBool,
    ) -> Report {
        let mut report = Report {
            extension_id: prepared.review.extension_id.clone(),
            command_id: prepared.review.command_id.clone(),
            extension_version: prepared.review.extension_version.clone(),
            executable: prepared.review.executable.clone(),
            executable_sha256: prepared.review.executable_sha256.clone(),
            task_dir: prepared.review.task_dir.clone(),
            outcome: Outcome::Failed,
            phase: Phase::Authorization,
            exit_code: None,
            stdout: Log::default(),
            stderr: Log::default(),
            failures: vec![],
            result: None,
            artifacts: vec![],
        };
        if cancel.load(Ordering::Acquire) {
            report.outcome = Outcome::CancelledBeforeStart;
            return report;
        }
        let mut active = self.active.load(Ordering::Acquire);
        loop {
            if active >= self.options.max_concurrent {
                report.outcome = Outcome::Busy;
                return report;
            }
            match self.active.compare_exchange_weak(
                active,
                active + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(current) => active = current,
            }
        }
        let _slot = Slot(&self.active);
        if !authorize(&prepared.review) {
            report.outcome = Outcome::Denied;
            return report;
        }
        if cancel.load(Ordering::Acquire) {
            report.outcome = Outcome::CancelledBeforeStart;
            return report;
        }
        supervise::run(prepared, &self.options, cancel, report)
    }
}
impl Default for Host {
    fn default() -> Self {
        Self::new(Options::default()).expect("valid default host policy")
    }
}
struct Slot<'a>(&'a AtomicUsize);
impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

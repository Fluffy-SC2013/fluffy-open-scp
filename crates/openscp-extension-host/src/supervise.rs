//! Bound task lifetime, drain logs and verify outputs after process-tree cleanup.
use crate::{
    Error, Failure, Options, Outcome, Phase, Prepared, Report, VerifiedArtifact, files,
    logs::Reader,
};
use openscp_extension::{MAX_RESULT_BYTES, TaskResult};
use process_wrap::std::{ChildWrapper, CommandWrap};
use std::{
    fs,
    io::Read,
    process::Stdio,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_millis(10);
const CLEANUP: Duration = Duration::from_secs(3);

fn fail(report: &mut Report, code: impl Into<String>, detail: impl Into<String>) {
    report.failures.push(Failure {
        code: code.into(),
        detail: detail.into(),
    });
}

struct ChildGuard {
    child: Box<dyn ChildWrapper>,
    active: bool,
}
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if self.active && self.child.start_kill().is_ok() {
            let _ = self.child.inner_mut().wait();
        }
    }
}

pub(crate) fn run(
    mut prepared: Prepared,
    options: &Options,
    cancel: &AtomicBool,
    mut report: Report,
) -> Report {
    let r = &prepared.review;
    report.phase = Phase::Preparation;
    let setup = (|| -> Result<(), Error> {
        for directory in &prepared.directories {
            if files::directory(directory)? != *directory {
                return Err(Error::InvalidPath(directory.clone()));
            }
        }
        let path = files::executable(&r.plan.program)?;
        if path != r.executable {
            return Err(Error::ExecutableChanged);
        }
        let mut current = files::open_file(&path)?;
        if files::digest(&mut current, options.max_file_bytes)?.0 != r.executable_sha256
            || files::digest(&mut prepared.executable, options.max_file_bytes)?.0
                != r.executable_sha256
        {
            return Err(Error::ExecutableChanged);
        }
        files::fresh_task(&r.task_dir)?;
        if r.plan.cwd != r.task_dir {
            files::directory(&r.plan.cwd)?;
        }
        fs::create_dir(&r.task_dir)?;
        fs::create_dir(r.task_dir.join("temp"))?;
        Ok(())
    })();
    if let Err(e) = setup {
        fail(&mut report, e.code(), e.to_string());
        return report;
    }
    if cancel.load(Ordering::Acquire) {
        report.outcome = Outcome::CancelledBeforeStart;
        return report;
    }
    report.phase = Phase::Spawn;
    let mut command = CommandWrap::with_new(&r.plan.program, |c| {
        c.args(&r.plan.args)
            .current_dir(&r.plan.cwd)
            .env_remove("OPENSCP_RESULT_FILE")
            .envs(&r.plan.env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
    });
    #[cfg(windows)]
    {
        use process_wrap::std::{CreationFlags, JobObject};
        use windows::Win32::System::Threading::PROCESS_CREATION_FLAGS;
        command
            .wrap(CreationFlags(PROCESS_CREATION_FLAGS(0x0800_0000)))
            .wrap(JobObject);
    }
    #[cfg(unix)]
    command.wrap(process_wrap::std::ProcessGroup::leader());
    #[cfg(not(any(windows, unix)))]
    {
        fail(
            &mut report,
            "extension.host.unsupported_platform",
            "process-tree supervision unavailable",
        );
        return report;
    }
    let child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            fail(&mut report, "extension.host.spawn", e.to_string());
            return report;
        }
    };
    let mut guard = ChildGuard {
        child,
        active: true,
    };
    let readers = (|| -> std::io::Result<(Reader, Reader)> {
        let stdout = guard
            .child
            .stdout()
            .take()
            .ok_or_else(|| std::io::Error::other("missing stdout pipe"))?;
        let stderr = guard
            .child
            .stderr()
            .take()
            .ok_or_else(|| std::io::Error::other("missing stderr pipe"))?;
        Ok((
            Reader::start(stdout, options.log_bytes / 2)?,
            Reader::start(stderr, options.log_bytes / 2)?,
        ))
    })();
    let (stdout, stderr) = match readers {
        Ok(r) => r,
        Err(e) => {
            report.outcome = Outcome::UnknownOutcome;
            fail(&mut report, "extension.host.capture", e.to_string());
            return report;
        }
    };
    report.phase = Phase::Execution;
    let started = Instant::now();
    let mut status = None;
    loop {
        match guard.child.try_wait() {
            Ok(Some(s)) => {
                status = Some(s);
                report.outcome = if s.success() {
                    Outcome::Succeeded
                } else {
                    Outcome::Failed
                };
                break;
            }
            Ok(None) => {}
            Err(e) => {
                report.outcome = Outcome::UnknownOutcome;
                fail(&mut report, "extension.host.wait", e.to_string());
                break;
            }
        }
        if cancel.load(Ordering::Acquire) {
            report.outcome = Outcome::CancelledUnknownOutcome;
            fail(
                &mut report,
                "extension.host.cancelled",
                "started task cancelled; side effects may exist",
            );
            break;
        }
        if started.elapsed() >= Duration::from_secs(r.plan.timeout_seconds) {
            report.outcome = Outcome::TimedOutUnknownOutcome;
            fail(
                &mut report,
                "extension.host.timeout",
                format!(
                    "deadline {} seconds exceeded; side effects may exist",
                    r.plan.timeout_seconds
                ),
            );
            break;
        }
        thread::sleep(POLL);
    }
    report.exit_code = status.and_then(|s| s.code());
    let original_phase = report.phase;
    // CLI tasks cannot leave owned background services, even after parent success.
    if let Err(e) = guard.child.start_kill() {
        #[cfg(unix)]
        let gone = e.raw_os_error() == Some(3);
        #[cfg(not(unix))]
        let gone = false;
        if !gone {
            report.outcome = Outcome::UnknownOutcome;
            report.phase = Phase::Cleanup;
            fail(&mut report, "extension.host.cleanup", e.to_string());
        }
    }
    let cleanup = Instant::now();
    let mut root_exited = status.is_some();
    while cleanup.elapsed() < CLEANUP {
        if !root_exited {
            match guard.child.try_wait() {
                Ok(Some(s)) => {
                    root_exited = true;
                    report.exit_code = s.code();
                }
                Ok(None) => {}
                Err(e) => {
                    fail(&mut report, "extension.host.reap", e.to_string());
                    break;
                }
            }
        }
        if root_exited && stdout.finished() && stderr.finished() {
            break;
        }
        thread::sleep(POLL);
    }
    report.stdout = stdout.snapshot();
    report.stderr = stderr.snapshot();
    if !root_exited || !report.stdout.complete || !report.stderr.complete {
        report.phase = Phase::Cleanup;
        report.outcome = Outcome::UnknownOutcome;
        fail(
            &mut report,
            "extension.host.incomplete_cleanup",
            "process exit or log EOF not established within cleanup deadline",
        );
    } else {
        guard.active = false;
        if report.phase != Phase::Cleanup {
            report.phase = original_phase;
        }
    }
    if report.outcome != Outcome::Succeeded {
        return report;
    }
    if let Some(path) = &r.plan.result_file {
        report.phase = Phase::ResultValidation;
        let outputs = (|| -> Result<Vec<VerifiedArtifact>, Error> {
            let mut file = files::open_file(path)?;
            if file.metadata()?.len() > MAX_RESULT_BYTES as u64 {
                return Err(openscp_extension::Error::LimitExceeded.into());
            }
            let mut bytes = Vec::new();
            file.by_ref()
                .take(MAX_RESULT_BYTES as u64 + 1)
                .read_to_end(&mut bytes)?;
            report.result = Some(TaskResult::parse(&bytes)?);
            let mut total = 0u64;
            let mut artifacts = Vec::new();
            let root = fs::canonicalize(&r.task_dir)?;
            for artifact in &report.result.as_ref().expect("parsed result").artifacts {
                let path = r.task_dir.join(&artifact.path);
                let mut file = files::open_file(&path)?;
                let canonical = fs::canonicalize(&path)?;
                if !canonical.starts_with(&root) {
                    return Err(Error::InvalidPath(path));
                }
                let (sha256, bytes) = files::digest(&mut file, options.max_file_bytes)?;
                total = total
                    .checked_add(bytes)
                    .filter(|n| *n <= options.max_artifact_bytes)
                    .ok_or(Error::ArtifactLimit)?;
                artifacts.push(VerifiedArtifact {
                    path: canonical,
                    sha256,
                    bytes,
                    kind: artifact.kind.clone(),
                });
            }
            Ok(artifacts)
        })();
        match outputs {
            Ok(artifacts) => report.artifacts = artifacts,
            Err(e) => {
                report.outcome = Outcome::Failed;
                fail(&mut report, e.code(), e.to_string());
            }
        }
    }
    report
}

//! Explicit argv planning; no shell, process, filesystem or ambient module state.
use crate::{Availability, Entry, Error, Manifest};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Path, PathBuf},
};

/// Caller-selected directories. The host owns creation, authorization and lifetime.
#[derive(Debug, Clone)]
pub struct Context {
    /// Absolute extension root, chosen by explicit import.
    pub extension_dir: PathBuf,
    /// Optional current project root.
    pub project_dir: Option<PathBuf>,
    /// Absolute, fresh task root, with temp storage beneath it.
    pub task_dir: PathBuf,
}

/// Reviewable invocation, not execution permission. Never concatenate into a shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecPlan {
    /// Literal executable or extension-root-relative path. Bare names use host PATH.
    pub program: OsString,
    /// Unquoted argv items; use `Command::args` or an equivalent process API.
    pub args: Vec<OsString>,
    /// Explicit working directory.
    pub cwd: PathBuf,
    /// Required environment overrides; never reuse the system temporary directory.
    pub env: BTreeMap<String, OsString>,
    /// Execution deadline for the process supervisor.
    pub timeout_seconds: u64,
    /// Host must bound and validate this optional result before importing artifacts.
    pub result_file: Option<PathBuf>,
}

/// Convert a validated CLI command to explicit process inputs without performing I/O.
/// The host must revalidate final paths/reparse points, create a fresh task/temp root,
/// resolve/review the executable, obtain authorization and supervise the child tree.
pub fn plan_exec(
    manifest: &Manifest,
    id: &str,
    context: &Context,
    features: &[&str],
) -> Result<ExecPlan, Error> {
    for dir in [&context.extension_dir, &context.task_dir]
        .into_iter()
        .chain(context.project_dir.iter())
    {
        if !dir.is_absolute()
            || dir
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(Error::InvalidContext(dir.display().to_string()));
        }
    }
    let command = manifest
        .commands
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(|| Error::InvalidCommand(id.to_owned()))?;
    if let Availability::Disabled { code, detail } = manifest.availability(command, features) {
        return Err(Error::Unavailable(format!("{code}: {detail}")));
    }
    let Entry::Exec(exec) = &command.entry else {
        return Err(Error::InvalidCommand(id.to_owned()));
    };
    let resolve_dir = |s: &str| -> Result<&Path, Error> {
        match s {
            "${extensionDir}" => Ok(&context.extension_dir),
            "${taskDir}" => Ok(&context.task_dir),
            "${projectDir}" => context
                .project_dir
                .as_deref()
                .ok_or_else(|| Error::InvalidContext("projectDir missing".into())),
            _ => Err(Error::InvalidContext(s.to_owned())),
        }
    };
    let args = exec
        .args
        .iter()
        .map(|arg| {
            if arg.starts_with("${") {
                resolve_dir(arg).map(|p| p.as_os_str().to_owned())
            } else {
                Ok(OsString::from(arg))
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let program = if Path::new(&exec.program).is_absolute() || !exec.program.contains(['/', '\\']) {
        OsString::from(&exec.program)
    } else {
        context.extension_dir.join(&exec.program).into_os_string()
    };
    let temp = context.task_dir.join("temp").into_os_string();
    let result_file = command
        .result_file
        .as_ref()
        .map(|s| context.task_dir.join(s));
    let mut env = BTreeMap::from([
        ("TMP".into(), temp.clone()),
        ("TEMP".into(), temp.clone()),
        ("TMPDIR".into(), temp),
    ]);
    if let Some(path) = &result_file {
        env.insert("OPENSCP_RESULT_FILE".into(), path.as_os_str().to_owned());
    }
    Ok(ExecPlan {
        program,
        args,
        cwd: resolve_dir(exec.cwd.as_deref().unwrap_or("${taskDir}"))?.to_owned(),
        env,
        timeout_seconds: exec.timeout_seconds.unwrap_or(300),
        result_file,
    })
}

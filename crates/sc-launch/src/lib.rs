#![deny(unsafe_code)]
#![doc = include_str!("../README.md")]
use std::{
    ffi::{OsStr, OsString},
    num::NonZeroU32,
    path::{Path, PathBuf},
    process::{Child, Command},
};

pub mod process;
pub mod ea;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("expected an absolute path to SimCity.exe")]
    InvalidExecutable,
    #[error("Box ID must be a nonzero u32; a slot UID is not a Box ID")]
    InvalidBoxId,
    #[error("invalid official client content ID")]
    InvalidContentId,
    #[error("executable does not exist: {0}")]
    MissingExecutable(PathBuf),
    #[error("native SimCity process launch requires Windows")]
    UnsupportedHost,
    #[error("the selected game installation is running")]
    GameRunning,
    #[error("unable to verify the selected game installation's process state")]
    ProcessIdentityUnknown,
    #[error("process launch: {0}")]
    Io(#[from] std::io::Error),
}
impl Error {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidExecutable => "launch.invalid_executable",
            Self::InvalidBoxId => "launch.invalid_box_id",
            Self::InvalidContentId => "launch.invalid_content_id",
            Self::MissingExecutable(_) => "launch.missing_executable",
            Self::UnsupportedHost => "launch.unsupported_host",
            Self::GameRunning => "launch.game_running",
            Self::ProcessIdentityUnknown => "launch.process_identity_unknown",
            Self::Io(_) => "launch.io",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxId(NonZeroU32);
impl TryFrom<u64> for BoxId {
    type Error = Error;
    fn try_from(id: u64) -> Result<Self, Error> {
        u32::try_from(id)
            .ok()
            .and_then(NonZeroU32::new)
            .map(Self)
            .ok_or(Error::InvalidBoxId)
    }
}
impl BoxId {
    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    MainMenu,
    LoadBox(BoxId),
    ProtocolBox(BoxId),
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    pub no_updates: bool,
    pub user_id: Option<u32>,
}

/// A plan has no side effects. The executable is supplied by the host; no game
/// discovery, DRM classification, DLL loading or preference editing is performed.
#[derive(Debug, Clone)]
pub struct LaunchPlan {
    executable: PathBuf,
    directory: PathBuf,
    args: Vec<OsString>,
    target: Target,
}
impl LaunchPlan {
    pub fn direct(
        executable: impl Into<PathBuf>,
        target: Target,
        options: Options,
    ) -> Result<Self, Error> {
        let executable = executable.into();
        if !executable.is_absolute()
            || !executable
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("SimCity.exe"))
        {
            return Err(Error::InvalidExecutable);
        }
        Self::selected(executable, target, options)
    }

    /// Explicit host-approved Windows game executable, including renamed runtimes.
    pub fn selected(
        executable: impl Into<PathBuf>,
        target: Target,
        options: Options,
    ) -> Result<Self, Error> {
        let executable = executable.into();
        if !executable.is_absolute()
            || !executable
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        {
            return Err(Error::InvalidExecutable);
        }
        let directory = executable
            .parent()
            .ok_or(Error::InvalidExecutable)?
            .to_owned();
        let mut args = Vec::new();
        if options.no_updates {
            args.push(OsString::from("-noUpdates"));
        }
        if let Some(id) = options.user_id {
            args.extend([OsString::from("-userID"), OsString::from(id.to_string())]);
        }
        match target {
            Target::MainMenu => {}
            Target::LoadBox(id) => args.extend([
                OsString::from("-loadBox"),
                OsString::from(id.get().to_string()),
            ]),
            Target::ProtocolBox(id) => {
                args.push(OsString::from(format!("gb:loadbox/{}", id.get())))
            }
        }
        Ok(Self {
            executable,
            directory,
            args,
            target,
        })
    }
    pub fn executable(&self) -> &Path {
        &self.executable
    }
    pub fn current_dir(&self) -> &Path {
        &self.directory
    }
    pub fn args(&self) -> impl ExactSizeIterator<Item = &OsStr> {
        self.args.iter().map(OsString::as_os_str)
    }
    pub fn target(&self) -> Target {
        self.target
    }
    /// Windows performs argument quoting through std::process::Command. This
    /// never constructs a shell command or sends custom named-pipe messages.
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.executable);
        command.current_dir(&self.directory).args(&self.args);
        command
    }
    /// Explicit execution only. A returned Child proves process creation, not
    /// successful city loading. An existing game may forward and exit this child
    /// using its own CommandLine pipe; no forwarding success is inferred here.
    pub fn spawn(&self) -> Result<Child, Error> {
        if !cfg!(windows) {
            return Err(Error::UnsupportedHost);
        }
        if !self.executable.is_file() {
            return Err(Error::MissingExecutable(self.executable.clone()));
        }
        let _guard = ea::prepare(&self.executable)?;
        Ok(self.command().spawn()?)
    }
}

/// Official client URI is explicit and separate from direct EXE startup. The
/// host invokes its OS URI handler; constructing this value does not launch it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfficialClientUri(String);
impl OfficialClientUri {
    pub fn new(content_id: &str) -> Result<Self, Error> {
        if content_id.is_empty()
            || content_id.len() > 256
            || !content_id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.:".contains(&c))
        {
            return Err(Error::InvalidContentId);
        }
        Ok(Self(format!("Origin://launchgame/{content_id}")))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

mod intent;
pub use intent::{Architecture, LaunchIntent, RuntimeEvidence, RuntimeFacts};
mod profile;
pub use profile::ProfileMismatch;
mod session;
#[cfg(feature = "native-profile")]
mod native;
#[cfg(feature = "native-profile")]
pub use native::*;
pub use session::{CapabilityOffer, Decision, LaunchedSession, Route, SessionPlan};
mod adapter;
mod cooperative;
pub use cooperative::{CooperativeRuntime, RuntimeReport, RuntimeFault};
pub use adapter::{
    AdapterReceipt, EntryKind, LaunchContext, LaunchState, RuntimeAdapter, SESSION_KEY, Usage,
};
mod read_ahead;
pub use read_ahead::{ReadAhead, WarmupReport, WarmupStop};

mod trace;
pub use trace::LoadTrace;
mod load;
pub use load::{LOAD_BURST, LoadBurst, LoadQueue, LoadState};
pub use load::{completion_budget_ms, CompletionSlices};

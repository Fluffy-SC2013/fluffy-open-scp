use crate::Error;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Command,
};

/// The host chooses the entry after its normal installation and identity checks.
#[derive(Clone, Debug)]
pub struct LaunchIntent {
    pub(crate) executable: PathBuf,
    directory: PathBuf,
    args: Vec<OsString>,
    pub(crate) environment: BTreeMap<OsString, OsString>,
}

impl LaunchIntent {
    pub fn new(
        executable: PathBuf,
        directory: PathBuf,
        args: Vec<OsString>,
    ) -> Result<Self, Error> {
        if !executable.is_absolute() || executable.file_name().is_none() || !directory.is_absolute()
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "absolute executable and working directory required",
            )
            .into());
        }
        Ok(Self {
            executable,
            directory,
            args,
            environment: BTreeMap::new(),
        })
    }

    pub fn with_environment(mut self, environment: BTreeMap<OsString, OsString>) -> Self {
        self.environment = environment;
        self
    }

    /// Select SDK traffic assistance for this child only. Apply after
    /// `with_environment`. The runtime's emergency bypass remains authoritative.
    /// Omitting this option preserves existing installations' traffic policy.
    pub fn with_traffic_optimizations(mut self, enabled: bool) -> Self {
        const KEY: &str = "OPENSCP_TRAFFIC_OPTIMIZATIONS";
        self.environment
            .retain(|key, _| !key.eq_ignore_ascii_case(KEY));
        self.environment
            .insert(KEY.into(), if enabled { "1" } else { "0" }.into());
        self
    }

    pub fn command(&self) -> Command {
        let mut cmd = Command::new(&self.executable);
        cmd.current_dir(&self.directory)
            .args(&self.args)
            .envs(&self.environment);
        cmd
    }

    pub(crate) fn image_stamp(&self) -> Option<(u64, std::time::SystemTime)> {
        let metadata = self.executable.metadata().ok()?;
        if !metadata.is_file() {
            return None;
        }
        Some((metadata.len(), metadata.modified().ok()?))
    }

    pub fn inspect(&self, evidence: RuntimeEvidence) -> RuntimeFacts {
        RuntimeFacts {
            entry: self.executable.clone(),
            directory: self.directory.clone(),
            stamp: self.image_stamp(),
            host_os: std::env::consts::OS,
            host_arch: std::env::consts::ARCH,
            image_arch: image_arch(&self.executable).ok().flatten(),
            evidence,
        }
    }
}

impl From<&crate::LaunchPlan> for LaunchIntent {
    fn from(plan: &crate::LaunchPlan) -> Self {
        Self {
            executable: plan.executable.clone(),
            directory: plan.directory.clone(),
            args: plan.args.clone(),
            environment: BTreeMap::new(),
        }
    }
}

#[test]
fn traffic_optimizations_are_per_launch_and_replace_case_aliases() {
    use std::ffi::OsStr;

    let root = std::env::current_dir().unwrap();
    let intent = LaunchIntent::new(root.join("SimCity.exe"), root, vec![]).unwrap();
    assert_eq!(intent.command().get_envs().count(), 0);
    let intent = intent.with_environment(BTreeMap::from([
        ("openscp_traffic_optimizations".into(), "0".into()),
        ("OPENSCP_TRAFFIC_BYPASS".into(), "1".into()),
    ]));
    for (enabled, expected) in [(true, "1"), (false, "0")] {
        let cmd = intent.clone().with_traffic_optimizations(enabled).command();
        let env: BTreeMap<_, _> = cmd.get_envs().collect();
        assert_eq!(env.len(), 2);
        assert_eq!(
            env[OsStr::new("OPENSCP_TRAFFIC_OPTIMIZATIONS")],
            Some(OsStr::new(expected))
        );
        assert_eq!(
            env[OsStr::new("OPENSCP_TRAFFIC_BYPASS")],
            Some(OsStr::new("1"))
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Architecture {
    X86,
    X64,
    Arm64,
}

/// Host observations from a trusted runtime descriptor or live adapter.
/// A launcher executable can differ from the final game process.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RuntimeEvidence {
    pub execution_os: Option<String>,
    pub process_arch: Option<Architecture>,
    pub build: Option<String>,
    pub graphics: Option<String>,
    pub libraries: BTreeMap<String, String>,
    pub interfaces: BTreeMap<String, u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeFacts {
    pub entry: PathBuf,
    pub directory: PathBuf,
    /// A cheap invalidation check, not a substitute for a verified build identifier.
    pub stamp: Option<(u64, std::time::SystemTime)>,
    pub host_os: &'static str,
    pub host_arch: &'static str,
    pub image_arch: Option<Architecture>,
    pub evidence: RuntimeEvidence,
}

// Read only fixed-size fields. Fat binaries need the loader's actual slice.
fn image_arch(path: &Path) -> std::io::Result<Option<Architecture>> {
    use Architecture::*;
    let mut file = std::fs::File::open(path)?;
    let mut header = [0u8; 20];
    file.read_exact(&mut header)?;
    if header.starts_with(b"MZ") {
        file.seek(SeekFrom::Start(60))?;
        let mut offset = [0; 4];
        file.read_exact(&mut offset)?;
        file.seek(SeekFrom::Start(u32::from_le_bytes(offset).into()))?;
        file.read_exact(&mut header)?;
        if !header.starts_with(b"PE\0\0") {
            return Ok(None);
        }
        return Ok(match u16::from_le_bytes([header[4], header[5]]) {
            0x14c => Some(X86),
            0x8664 => Some(X64),
            0xaa64 => Some(Arm64),
            _ => None,
        });
    }
    if header.starts_with(&[0xcf, 0xfa, 0xed, 0xfe]) {
        return Ok(match &header[4..8] {
            [7, 0, 0, 1] => Some(X64),
            [12, 0, 0, 1] => Some(Arm64),
            _ => None,
        });
    }
    if header.starts_with(b"\x7fELF") && header[5] == 1 {
        return Ok(match (header[4], header[18], header[19]) {
            (1, 3, 0) => Some(X86),
            (2, 62, 0) => Some(X64),
            (2, 183, 0) => Some(Arm64),
            _ => None,
        });
    }
    Ok(None)
}

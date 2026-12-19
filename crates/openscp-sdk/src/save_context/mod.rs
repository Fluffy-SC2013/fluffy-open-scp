//! Installation-bound local save access. Unresolved identities never scan or merge regions.
//!
//! Hosts supply verified identity evidence; this module does not guess the account-folder
//! encoding from executable names, city creators, or the numeric `-userID` option.
mod catalog;
mod content_lock;
pub use content_lock::{
    Activation, BindingError, BindingSource, ContentLock, ContentPlan, ResourceBinding,
};
mod edition;
mod install;
mod paths;
pub use catalog::{Catalog, CatalogIssue, City, Region, ScanLimits};
pub use edition::{EditionGroup, EditionResolution, LocalEdition, edition_for_creator};
pub use install::InstallPlan;
use paths::checked;
use sc_launch::Options;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid save identity group")]
    InvalidGroup,
    #[error("path is outside the selected save context or is a link")]
    OutsideContext,
    #[error("save context changed; resolve the selected instance again")]
    ContextChanged,
    #[error("save catalog limit exceeded: {0}")]
    Limit(&'static str),
    #[error("selected region or city changed")]
    SelectionChanged,
    #[error(
        "game save identity is not verified; an explicit browsing selection is insufficient for launch"
    )]
    IdentityUnverified,
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("save: {0}")]
    Save(#[from] sc_save::Error),
    #[error("launch: {0}")]
    Launch(#[from] sc_launch::Error),
    #[error("SCMOD: {0}")]
    Install(String),
}
impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidGroup => "save_context.invalid_group",
            Self::OutsideContext => "save_context.outside_context",
            Self::ContextChanged => "save_context.changed",
            Self::Limit(_) => "save_context.limit",
            Self::SelectionChanged => "save_context.selection_changed",
            Self::IdentityUnverified => "save_context.identity_unverified",
            Self::Io(_) => "save_context.io",
            Self::Save(e) => e.code(),
            Self::Launch(e) => e.code(),
            Self::Install(_) => "save_context.install",
        }
    }
}
pub type Result<T> = std::result::Result<T, Error>;

/// Opaque local Games directory key, not an account number or a city creator ID.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GroupId(String);
impl GroupId {
    pub fn parse(value: &str) -> Result<Self> {
        if value.len() != 16 || !value.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::InvalidGroup);
        }
        Ok(Self(value.to_ascii_lowercase()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// All directories are supplied from one selected instance; no global defaults.
#[derive(Clone, Debug)]
pub struct Instance {
    executable: PathBuf,
    game_data: PathBuf,
    games_root: PathBuf,
    options: Options,
}
impl Instance {
    pub fn new(
        executable: &Path,
        game_data: &Path,
        games_root: &Path,
        options: Options,
    ) -> Result<Self> {
        sc_launch::LaunchPlan::direct(executable, sc_launch::Target::MainMenu, options)?;
        let executable = checked(executable)?;
        let game_data = checked(game_data)?;
        let games_root = checked(games_root)?;
        if !executable.is_file() || !game_data.is_dir() || !games_root.is_dir() {
            return Err(Error::OutsideContext);
        }
        Ok(Self {
            executable,
            game_data,
            games_root,
            options,
        })
    }
    /// Persist only alongside the selected instance. Evidence from another executable,
    /// Games root or launch user ID is deliberately rejected during resolution.
    /// The host is responsible for verifying the claim against the named source.
    pub fn evidence(&self, group: GroupId, source: EvidenceSource) -> Evidence {
        Evidence {
            instance: self.clone(),
            group,
            source,
        }
    }
    fn same_identity(&self, other: &Self) -> bool {
        self.executable == other.executable
            && self.game_data == other.game_data
            && self.games_root == other.games_root
            && self.options.user_id == other.options.user_id
    }
    pub fn resolve(&self, evidence: &[Evidence]) -> Result<Resolution> {
        self.validate()?;
        let mut candidates = Vec::new();
        for (index, entry) in std::fs::read_dir(&self.games_root)?.enumerate() {
            if index >= 4096 {
                return Err(Error::Limit("identity candidates"));
            }
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Ok(group) = GroupId::parse(&name) else {
                continue;
            };
            let directory = checked(&entry.path())?;
            if directory.is_dir() {
                candidates.push(Candidate { group, directory });
            }
        }
        candidates.sort_by(|a, b| a.group.cmp(&b.group));
        if candidates.windows(2).any(|w| w[0].group == w[1].group) {
            return Ok(Resolution::Conflict {
                candidates,
                reason: "duplicate_group_spelling",
            });
        }
        if evidence.iter().any(|e| !self.same_identity(&e.instance)) {
            return Ok(Resolution::Conflict {
                candidates,
                reason: "evidence_instance_mismatch",
            });
        }
        let Some(first) = evidence.first() else {
            return Ok(if candidates.len() > 1 {
                Resolution::Ambiguous { candidates }
            } else {
                Resolution::Unknown {
                    candidates,
                    reason: "identity_evidence_required",
                }
            });
        };
        if evidence.iter().any(|e| e.group != first.group) {
            return Ok(Resolution::Conflict {
                candidates,
                reason: "identity_evidence_conflict",
            });
        }
        for claim in evidence {
            if !source_matches(&claim.source)? {
                return Ok(Resolution::Conflict {
                    candidates,
                    reason: "identity_source_changed",
                });
            }
        }
        let Some(selected) = candidates.iter().find(|c| c.group == first.group) else {
            return Ok(Resolution::Unknown {
                candidates,
                reason: "bound_group_missing",
            });
        };
        Ok(Resolution::Resolved(Context {
            instance: self.clone(),
            group: selected.group.clone(),
            directory: selected.directory.clone(),
            sources: evidence.iter().map(|e| e.source.clone()).collect(),
        }))
    }
    fn validate(&self) -> Result<()> {
        for path in [&self.executable, &self.game_data, &self.games_root] {
            if checked(path)? != *path {
                return Err(Error::ContextChanged);
            }
        }
        Ok(())
    }
}

/// These are host-verified claims, not automatic SDK game/account detection.
/// No generic native user-configuration format is assumed or silently parsed.
#[derive(Clone, Debug)]
pub enum EvidenceSource {
    ExplicitInstanceBinding,
    /// Digest of the exact bytes the host used to verify the identity mapping.
    VerifiedUserConfiguration {
        source: PathBuf,
        sha256: scmod::Sha256Digest,
    },
    ObservedGameAccess {
        observation: String,
    },
}
#[derive(Clone, Debug)]
pub struct Evidence {
    instance: Instance,
    group: GroupId,
    source: EvidenceSource,
}
#[derive(Clone, Debug)]
pub struct Candidate {
    pub group: GroupId,
    pub directory: PathBuf,
}
#[derive(Debug)]
pub enum Resolution {
    Resolved(Context),
    Unknown {
        candidates: Vec<Candidate>,
        reason: &'static str,
    },
    Ambiguous {
        candidates: Vec<Candidate>,
    },
    Conflict {
        candidates: Vec<Candidate>,
        reason: &'static str,
    },
}

/// Private scope fields prevent unresolved or cross-instance city handles from being used.
#[derive(Clone, Debug)]
pub struct Context {
    instance: Instance,
    group: GroupId,
    directory: PathBuf,
    sources: Vec<EvidenceSource>,
}
impl Context {
    pub fn group(&self) -> &GroupId {
        &self.group
    }
    pub fn effective_save_root(&self) -> &Path {
        &self.directory
    }
    pub fn sources(&self) -> &[EvidenceSource] {
        &self.sources
    }
    fn validate(&self) -> Result<()> {
        self.instance.validate()?;
        if checked(&self.directory)? != self.directory
            || self.directory.parent() != Some(&self.instance.games_root)
        {
            return Err(Error::ContextChanged);
        }
        for source in &self.sources {
            if !source_matches(source)? {
                return Err(Error::ContextChanged);
            }
        }
        Ok(())
    }
    fn same(&self, other: &Self) -> bool {
        self.instance.same_identity(&other.instance)
            && self.group == other.group
            && self.directory == other.directory
    }
}

fn source_matches(source: &EvidenceSource) -> Result<bool> {
    if let EvidenceSource::VerifiedUserConfiguration { source, sha256 } = source {
        return Ok(scmod::Sha256Digest::of(&paths::read(source, 1 << 20)?) == *sha256);
    }
    Ok(true)
}

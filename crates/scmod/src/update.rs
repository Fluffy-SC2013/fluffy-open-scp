//! Stable Mod identity and revision changes, independent of any launcher.
use crate::{Error, Limits, Manifest, Result, Sha256Digest};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModRevision {
    pub id: String,
    pub version: String,
    pub archive_sha256: Sha256Digest,
    /// Canonical manifest (including file hashes), excluding only version.
    /// None is reserved for receipts written by older installers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_sha256: Option<Sha256Digest>,
}

impl ModRevision {
    /// File hashes describe content; callers must first verify archive bytes.
    pub fn from_manifest(
        manifest: &Manifest,
        archive_sha256: Sha256Digest,
        limits: &Limits,
    ) -> Result<Self> {
        manifest.validate(limits)?;
        let mut content = manifest.clone();
        content.version = "0.0.0".into();
        Ok(Self {
            id: manifest.id.clone(),
            version: manifest.version.clone(),
            archive_sha256,
            content_sha256: Some(Sha256Digest::of(&content.canonical_bytes(limits)?)),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[non_exhaustive]
pub enum ModChange {
    Install,
    Unchanged,
    Update {
        version_changed: bool,
        /// Unknown for legacy receipts; archive changes are then conservative
        /// update candidates, not proof of semantic payload differences.
        content_changed: Option<bool>,
        archive_changed: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModInstallEvent {
    pub change: ModChange,
    pub previous: Option<ModRevision>,
    pub current: ModRevision,
}

/// Same ID is the same Mod, regardless of version direction. A changed version
/// or canonical content is an update; ZIP-only repacking is unchanged when both
/// canonical fingerprints are known. This does not impose downgrade policy.
pub fn classify_change(previous: Option<&ModRevision>, current: &ModRevision) -> Result<ModChange> {
    let validate = |revision: &ModRevision| {
        if !crate::manifest::validate_id(&revision.id)
            || semver::Version::parse(&revision.version).is_err()
        {
            return Err(Error::new(
                "invalid_mod_revision",
                "update",
                "invalid identity or version",
            ));
        }
        Ok(())
    };
    validate(current)?;
    let Some(previous) = previous else {
        return Ok(ModChange::Install);
    };
    validate(previous)?;
    if previous.id != current.id {
        return Err(Error::new(
            "mod_identity_mismatch",
            "update",
            "different IDs cannot form an update",
        ));
    }
    let version_changed = previous.version != current.version;
    let archive_changed = previous.archive_sha256 != current.archive_sha256;
    let content_changed = previous
        .content_sha256
        .as_ref()
        .zip(current.content_sha256.as_ref())
        .map(|(a, b)| a != b);
    if version_changed || content_changed.unwrap_or(archive_changed) {
        Ok(ModChange::Update {
            version_changed,
            content_changed,
            archive_changed,
        })
    } else {
        Ok(ModChange::Unchanged)
    }
}

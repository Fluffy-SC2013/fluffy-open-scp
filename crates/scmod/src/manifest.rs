use crate::{Error, Limits, Result, VersionRange, path::Paths};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Sha256Digest(String);
impl Sha256Digest {
    pub fn of(bytes: &[u8]) -> Self {
        Self::from_hasher(Sha256::new_with_prefix(bytes))
    }
    pub(crate) fn from_hasher(hasher: Sha256) -> Self {
        Self(format!("{:x}", hasher.finalize()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    pub fn package_name(&self) -> String {
        format!("OpenSCP_{}.package", self.0)
    }
    pub fn archive_name(&self) -> String {
        format!("OpenSCP_{}.scmod", self.0)
    }
}
impl TryFrom<String> for Sha256Digest {
    type Error = String;
    fn try_from(value: String) -> std::result::Result<Self, String> {
        if value.len() == 64
            && value
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            Ok(Self(value))
        } else {
            Err("expected 64 lowercase hexadecimal SHA-256 digits".into())
        }
    }
}
impl From<Sha256Digest> for String {
    fn from(v: Sha256Digest) -> Self {
        v.0
    }
}
impl fmt::Display for Sha256Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: String,
    pub format_version: u32,
    pub id: String,
    pub version: String,
    pub name: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub description: BTreeMap<String, String>,
    /// Archive-relative path to a declared, non-deployable image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    /// Presentation order is significant and retained by canonical serialization.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gallery: Vec<GalleryImage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<Author>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    pub content_kinds: Vec<ContentKind>,
    pub runtime: Runtime,
    pub files: Vec<FileEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub save_families: Vec<SaveFamily>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_index: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_features: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Author {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GalleryImage {
    pub path: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub caption: BTreeMap<String, String>,
}

pub use crate::content_kind::ContentKind;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runtime {
    pub game: Game,
    #[serde(default)]
    pub requires: Vec<Dependency>,
    #[serde(default)]
    pub optional: Vec<Dependency>,
    #[serde(default)]
    pub conflicts: Vec<Dependency>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    pub id: String,
    pub platforms: Vec<String>,
    pub build_ids: Vec<String>,
    pub required_products: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dependency {
    pub id: String,
    pub version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FileKind {
    DbpfPackage,
    Egb,
    SaveMetadata,
    SaveDelta,
    Image,
    Text,
    ResourceIndex,
    BundledScmod,
    Opaque,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Target {
    GameData,
    SaveFamily,
    None,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstallPolicy {
    ResourceDeploy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileEntry {
    pub path: String,
    pub sha256: Sha256Digest,
    pub size: u64,
    pub kind: FileKind,
    pub role: String,
    pub target: Target,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_policy: Option<InstallPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub naming_policy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveFamily {
    pub family_id: String,
    pub members: Vec<String>,
    pub install_policy: SavePolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_sha256: Option<Sha256Digest>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SavePolicy {
    NewSaveImport,
    SaveUpdate,
}

pub fn validate_id(id: &str) -> bool {
    (2..=128).contains(&id.len())
        && id.contains('.')
        && id.split('.').all(|s| {
            s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                && !s.ends_with('-')
                && !s.contains("--")
                && s.bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
}

impl Manifest {
    pub fn from_slice(bytes: &[u8], limits: &Limits) -> Result<Self> {
        Self::parse_for(bytes, limits, false)
    }
    pub(crate) fn parse_for(bytes: &[u8], limits: &Limits, allow_materials: bool) -> Result<Self> {
        limits.check_size("package.json", bytes.len() as u64)?;
        let value = crate::json::parse(bytes)?;
        value.validate_for(limits, allow_materials)?;
        Ok(value)
    }
    /// Canonical JSON used by the writer; input order does not affect file sets.
    pub fn canonical_bytes(&self, limits: &Limits) -> Result<Vec<u8>> {
        self.encode_for(limits, false)
    }
    pub(crate) fn encode_for(&self, limits: &Limits, allow_materials: bool) -> Result<Vec<u8>> {
        self.validate_for(limits, allow_materials)?;
        let mut value = self.clone();
        value.files.sort_by(|a, b| a.path.cmp(&b.path));
        value.content_kinds.sort();
        value.runtime.game.platforms.sort();
        value.runtime.game.build_ids.sort();
        value.runtime.game.required_products.sort();
        for deps in [
            &mut value.runtime.requires,
            &mut value.runtime.optional,
            &mut value.runtime.conflicts,
        ] {
            deps.sort_by(|a, b| a.id.cmp(&b.id));
        }
        value.required_features.sort();
        value
            .save_families
            .sort_by(|a, b| a.family_id.cmp(&b.family_id));
        for family in &mut value.save_families {
            family.members.sort();
        }
        let bytes = crate::json::canonical(&value)?;
        // Also enforces integer-only JSON within extension data.
        Self::parse_for(&bytes, limits, allow_materials)?;
        Ok(bytes)
    }
    pub fn validate(&self, limits: &Limits) -> Result<()> {
        self.validate_for(limits, false)
    }
    fn validate_for(&self, limits: &Limits, allow_materials: bool) -> Result<()> {
        let invalid = |detail| Error::new("invalid_manifest", "manifest", detail);
        if self.format != "openscp.distribution" || self.format_version != 1 {
            return Err(Error::new(
                "unsupported_format",
                "manifest",
                self.format_version,
            ));
        }
        let materials = self.required_features.len() == 1
            && self.required_features[0] == crate::MATERIALS_V1 && allow_materials;
        if !materials && !self.required_features.is_empty() {
            return Err(Error::new(
                "unsupported_feature",
                "manifest",
                self.required_features.join(","),
            ));
        }
        if !validate_id(&self.id) || semver::Version::parse(&self.version).is_err() {
            return Err(invalid("invalid identity/version"));
        }
        if self.name.is_empty()
            || self
                .name
                .iter()
                .any(|(k, v)| k.trim().is_empty() || v.trim().is_empty())
        {
            return Err(invalid("missing localized name"));
        }
        self.validate_presentation()?;
        let game = &self.runtime.game;
        if game.id != "simcity-2013"
            || game.platforms.is_empty()
            || game.build_ids.is_empty()
            || game.required_products.is_empty()
            || [&game.platforms, &game.build_ids, &game.required_products]
                .iter()
                .any(|list| {
                    list.iter().any(|v| v.trim().is_empty() || v == "*")
                        || list.iter().collect::<BTreeSet<_>>().len() != list.len()
                })
        {
            return Err(invalid(
                "explicit game/platform/build/product requirements are required",
            ));
        }
        if self.content_kinds.is_empty()
            || self.content_kinds.iter().map(ContentKind::as_str).collect::<BTreeSet<_>>().len() != self.content_kinds.len()
            || self.content_kinds.iter().any(|kind| ContentKind::try_from(kind.as_str().to_owned()).is_err())
        {
            return Err(invalid("empty or duplicate content kinds"));
        }
        let mut dep_ids = BTreeSet::new();
        for dep in self
            .runtime
            .requires
            .iter()
            .chain(&self.runtime.optional)
            .chain(&self.runtime.conflicts)
        {
            if !validate_id(&dep.id) || dep.id == self.id || !dep_ids.insert(&dep.id) {
                return Err(invalid("invalid, self or duplicate dependency"));
            }
            VersionRange::parse(&dep.version)?;
        }
        if self.extensions.keys().any(|k| !validate_id(k)) {
            return Err(invalid("extensions require namespaced keys"));
        }
        if materials != self.extensions.contains_key(crate::MATERIALS_V1) {
            return Err(invalid("materials require both a declaration and a mandatory feature"));
        }
        if (!materials && self.files.is_empty()) || self.files.len().saturating_add(1) > limits.max_files {
            return Err(invalid("empty payload or too many files"));
        }
        let mut paths = Paths::default();
        paths.insert("package.json")?;
        let mut total = 0u64;
        let mut deployable = false;
        for file in &self.files {
            paths.insert(&file.path)?;
            limits.check_size(&file.path, file.size)?;
            total = total
                .checked_add(file.size)
                .ok_or_else(|| invalid("total size overflow"))?;
            if file.kind == FileKind::ResourceIndex && file.size > limits.max_index_bytes {
                return Err(invalid("resource index size limit"));
            }
            if file.kind == FileKind::BundledScmod {
                return Err(Error::new(
                    "unsupported_feature",
                    "manifest",
                    "bundled dependencies are not yet supported",
                )
                .at(&file.path));
            }
            if file.role.trim().is_empty() {
                return Err(invalid("empty file role"));
            }
            match file.target {
                Target::GameData => {
                    deployable = true;
                    if file.size == 0
                        || file.kind != FileKind::DbpfPackage
                        || file.install_policy != Some(InstallPolicy::ResourceDeploy)
                        || file.naming_policy.as_deref().and_then(crate::PackageNaming::parse).is_none()
                        || file.family_id.is_some()
                        || file.path != format!("payload/packages/{}", file.sha256.package_name())
                    {
                        return Err(invalid("invalid package deployment contract").at(&file.path));
                    }
                }
                Target::SaveFamily => {
                    deployable = true;
                    if !matches!(
                        file.kind,
                        FileKind::Egb
                            | FileKind::SaveMetadata
                            | FileKind::SaveDelta
                            | FileKind::Opaque
                    ) || file.family_id.is_none()
                        || file.install_policy.is_some()
                        || file.naming_policy.is_some()
                    {
                        return Err(invalid("invalid save file contract").at(&file.path));
                    }
                }
                Target::None => {
                    if file.install_policy.is_some()
                        || file.naming_policy.is_some()
                        || file.family_id.is_some()
                        || matches!(
                            file.kind,
                            FileKind::DbpfPackage
                                | FileKind::Egb
                                | FileKind::SaveMetadata
                                | FileKind::SaveDelta
                        )
                    {
                        return Err(invalid(
                            "non-deployable metadata has deployment fields or native kind",
                        )
                        .at(&file.path));
                    }
                }
            }
        }
        if (!materials && !deployable) || total > limits.max_total_bytes {
            return Err(invalid("no native payload or total size limit exceeded"));
        }
        if let Some(index) = &self.resource_index
            && (index != "metadata/resources.json"
                || !self.files.iter().any(|f| {
                    &f.path == index
                        && f.kind == FileKind::ResourceIndex
                        && f.target == Target::None
                }))
        {
            return Err(invalid("invalid resource_index reference"));
        }
        let mut members = BTreeSet::new();
        let mut families = BTreeSet::new();
        for family in &self.save_families {
            if family.family_id.is_empty()
                || !families.insert(&family.family_id)
                || family.members.is_empty()
                || (family.install_policy == SavePolicy::SaveUpdate
                    && (family.baseline_sha256.is_none()
                        || family.region_id.is_none()
                        || family.city_id.is_none()))
            {
                return Err(invalid("invalid save family identity/baseline"));
            }
            for member in &family.members {
                if !members.insert(member)
                    || !self.files.iter().any(|f| {
                        &f.path == member
                            && f.family_id.as_ref() == Some(&family.family_id)
                            && f.target == Target::SaveFamily
                            && f.path
                                .starts_with(&format!("payload/saves/{}/", family.family_id))
                    })
                {
                    return Err(invalid("invalid save family member"));
                }
            }
        }
        if self
            .files
            .iter()
            .filter(|f| f.target == Target::SaveFamily)
            .any(|f| !members.contains(&f.path))
        {
            return Err(invalid("unregistered save family member"));
        }
        if materials {
            crate::MaterialSpec::from_manifest(self)?;
        }
        Ok(())
    }
}

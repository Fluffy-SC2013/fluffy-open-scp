//! Declarative materials use a mandatory feature so native-only hosts cannot
//! accidentally install just the prebuilt half of a mixed archive.
use crate::{
    ArtifactSource, Error, Limits, Manifest, OperationContext, Result, Sha256Digest,
    VerifiedArchive, VersionRange, WriteReport, archive,
    manifest::{FileKind, Target, validate_id},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Seek, Write},
};

/// Use the same name in required_features and extensions.
pub const MATERIALS_V1: &str = "org.openscp.materials-v1";

/// A resource identity in DBPF type, group, instance order.
type Tgi = [u32; 3];

/// A host-defined operation with one stable output. No script, command or DLL.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialRecipe {
    pub id: String,
    /// Exact semantic version of the host recipe.
    pub version: String,
    pub output: Tgi,
    /// Names of static files or base resources in the enclosing declaration.
    pub inputs: Vec<String>,
    /// Integer knobs interpreted by the selected recipe.
    #[serde(default)]
    pub parameters: BTreeMap<String, i64>,
}

/// A static asset references a manifest file with its existing digest and size.
/// Shared dependencies retain the standard runtime.requires version grammar.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialSpec {
    #[serde(default)]
    pub assets: BTreeMap<String, String>,
    #[serde(default)]
    pub base: BTreeMap<String, (Tgi, Sha256Digest)>,
    /// Required resolved capability majors.
    pub capabilities: BTreeMap<String, u32>,
    pub recipes: Vec<MaterialRecipe>,
}

/// Trusted facts supplied by the host, never by the mod. Populate capabilities
/// from an authorized scope plan. Base hashes cover decoded resource bytes.
#[derive(Default, Debug)]
pub struct MaterialCatalog {
    pub base: BTreeMap<Tgi, Sha256Digest>,
    pub dependencies: BTreeMap<String, String>,
    pub capabilities: BTreeMap<String, u32>,
    pub recipes: BTreeSet<(String, String)>,
}

fn invalid(detail: impl ToString) -> Error {
    Error::new("invalid_materials", "materials", detail)
}
fn missing(detail: &str) -> Error {
    Error::new("material_requirement", "materials", detail)
}

impl MaterialCatalog {
    /// Check dependencies and inputs before writing any archive bytes.
    /// Does not authorize activation or run the recipe.
    pub fn write<W: Read + Write + Seek>(
        &self,
        target: W,
        manifest: &Manifest,
        sources: &mut dyn ArtifactSource,
        limits: &Limits,
        context: &OperationContext<'_>,
    ) -> Result<(W, WriteReport)> {
        archive::write_for(Some(self), target, manifest, sources, limits, context)
    }

    /// Verify the full archive, including static file hashes. Also accepts native v1.
    pub fn verify<R: Read + Seek>(
        &self,
        source: R,
        limits: &Limits,
        context: &OperationContext<'_>,
    ) -> Result<VerifiedArchive<R>> {
        archive::verify_for(Some(self), source, limits, context)
    }

    /// Resolve a material declaration after envelope validation. Recheck the
    /// catalog at use time if the host's selected game or providers changed.
    pub fn preflight(&self, m: &Manifest) -> Result<MaterialSpec> {
        let spec = MaterialSpec::from_manifest(m)?;
        for dep in &m.runtime.requires {
            let ver = self
                .dependencies
                .get(&dep.id)
                .and_then(|v| semver::Version::parse(v).ok())
                .ok_or_else(|| missing(&dep.id))?;
            if !VersionRange::parse(&dep.version)?.matches(&ver) {
                return Err(missing(&dep.id));
            }
        }
        for dep in &m.runtime.conflicts {
            if let Some(v) = self.dependencies.get(&dep.id) {
                let ver = semver::Version::parse(v).map_err(invalid)?;
                if VersionRange::parse(&dep.version)?.matches(&ver) {
                    return Err(invalid(&dep.id));
                }
            }
        }
        for (id, major) in &spec.capabilities {
            if self.capabilities.get(id) != Some(major) {
                return Err(missing(id));
            }
        }
        for (name, (id, hash)) in &spec.base {
            if self.base.get(id) != Some(hash) {
                return Err(missing(name));
            }
        }
        for recipe in &spec.recipes {
            if !self
                .recipes
                .contains(&(recipe.id.clone(), recipe.version.clone()))
            {
                return Err(missing(&recipe.id));
            }
        }
        Ok(spec)
    }
}

impl MaterialSpec {
    /// Decode declarations for provider discovery, without trusting file contents.
    pub fn from_manifest(m: &Manifest) -> Result<Self> {
        let value = m
            .extensions
            .get(MATERIALS_V1)
            .ok_or_else(|| invalid("missing materials"))?;
        if m.required_features.len() != 1 || m.required_features[0] != MATERIALS_V1 {
            return Err(invalid("unsupported feature set"));
        }
        let spec: MaterialSpec = serde_json::from_value(value.clone()).map_err(invalid)?;
        if spec.recipes.is_empty() || spec.capabilities.is_empty() {
            return Err(invalid("missing recipes or required capabilities"));
        }
        for (id, major) in &spec.capabilities {
            if !validate_id(id) || *major == 0 {
                return Err(invalid(id));
            }
        }
        let files: BTreeMap<_, _> = m.files.iter().map(|f| (f.path.as_str(), f)).collect();
        for (name, path) in &spec.assets {
            if name.trim().is_empty()
                || spec.base.contains_key(name)
                || !files.get(path.as_str()).is_some_and(|f| {
                    f.target == Target::None
                        && f.size > 0
                        && matches!(f.kind, FileKind::Image | FileKind::Text | FileKind::Opaque)
                })
            {
                return Err(invalid(name));
            }
        }
        for (name, (id, _)) in &spec.base {
            if name.trim().is_empty() || id[0] == 0 {
                return Err(invalid(name));
            }
        }
        let mut outputs = BTreeSet::new();
        for recipe in &spec.recipes {
            if !validate_id(&recipe.id)
                || semver::Version::parse(&recipe.version).is_err()
                || recipe.output[0] == 0
                || !outputs.insert(recipe.output)
                || recipe
                    .inputs
                    .iter()
                    .any(|key| !spec.assets.contains_key(key) && !spec.base.contains_key(key))
            {
                return Err(invalid(&recipe.id));
            }
        }
        Ok(spec)
    }
}

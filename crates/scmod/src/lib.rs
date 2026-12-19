//! SCMOD distribution codec. No game installation, implicit paths, or host runtime.
#![doc = include_str!("../README.md")]
mod archive;
mod materials;
pub use materials::{MATERIALS_V1, MaterialCatalog, MaterialRecipe, MaterialSpec};
mod content_kind;
mod error;
mod json;
mod limits;
mod naming;
pub use naming::PackageNaming;
pub mod manifest;
mod path;
mod presentation;
mod version;
pub mod update;
mod zip_guard;

pub use archive::{
    ArtifactSource, ManifestPreview, VerifiedArchive, WRITER_PROFILE, WriteReport, read_manifest,
    read_material_manifest, verify, write,
};
pub use error::{Error, Result};
pub use limits::{Limits, OperationContext, Progress};
pub use manifest::{Manifest, Sha256Digest};
pub use path::validate_path;
pub use version::VersionRange;

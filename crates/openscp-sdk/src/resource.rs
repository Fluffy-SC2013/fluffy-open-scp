//! Checked conversion at the boundary between u64 manifests and u32 DBPF IDs.
use crate::{Error, ResourceId, Result};

/// Construct the existing DBPF identity without truncating a manifest instance.
/// Text parsing and manifest schemas remain owned by the caller.
pub fn checked_id(type_id: u32, group: u32, instance: u64) -> Result<ResourceId> {
    let instance = u32::try_from(instance).map_err(|_| Error::InstanceOutOfRange { instance })?;
    Ok(ResourceId {
        type_id,
        group,
        instance,
    })
}

#[cfg(feature = "properties")]
mod composition;
#[cfg(feature = "properties")]
pub use composition::{
    CompositionError, Edit, ResourceChange, ResourceView, ScalarEdit, compose_resource,
};

#[cfg(feature = "launch")]
mod queue;
#[cfg(feature = "launch")]
pub use queue::{LoadError, ResourceQueue};
#[cfg(feature = "launch")]
mod reuse;
#[cfg(feature = "launch")]
pub use reuse::DecodedCache;
#[cfg(feature = "save")]
pub mod city_preview;
pub mod clip;
mod source;
pub use source::PackageSource;
pub mod city;
pub mod curve;
pub mod draw;
pub mod instance_lod;
pub mod material;
pub mod native_load;
pub mod simulation;
#[cfg(feature = "ui-fast")]
pub(crate) mod ui_fast;
#[cfg(feature = "ui-fast")]
pub use ui_fast::{UiFastError, UiFastProfile, UI_FAST_BASE_SHA256};

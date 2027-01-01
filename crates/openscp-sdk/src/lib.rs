#![forbid(unsafe_code)]

//! Host-independent access to the existing OpenSCP format libraries.
//!
//! Modules re-export the original crates: types and codec behavior retain
//! their identity, allowing incremental adoption by existing consumers.
//! Format detection is always available; other modules are feature-gated.
//! With the optional `llm` feature, see `extension_host` for native vs model entry points.
//!
//! ```
//! use openscp_sdk::format::{probe, Format};
//! assert_eq!(probe(b"DBPF").unwrap(), Format::Dbpf);
//! ```

mod error;
mod infra;
#[cfg(feature = "map")]
pub mod map;
#[cfg(feature = "save-context")]
pub mod save_context;
#[cfg(feature = "extensions")]
pub use openscp_extension as extensions;
#[cfg(all(feature = "extension-host", not(feature = "llm")))]
pub use openscp_extension_host as extension_host;
#[cfg(all(feature = "package", feature = "properties"))]
pub mod building;
#[cfg(feature = "llm")]
#[doc = include_str!("../INTERFACES.md")]
#[path = "tools.rs"]
pub mod extension_host;
#[cfg(feature = "package")]
pub mod resource;
pub use error::{Error, Result};

#[cfg(feature = "package")]
pub use dbpf as package;
#[cfg(feature = "package")]
pub use dbpf::ResourceId;
#[cfg(feature = "rw4")]
pub use rw4;
pub use sc_format as format;
#[cfg(feature = "properties")]
pub use sc_properties as properties;
#[cfg(feature = "protocol")]
pub use sc_protocol as protocol;
#[cfg(feature = "save")]
pub use sc_save as save;
#[cfg(feature = "save-editor")]
pub mod save_editor;
#[cfg(feature = "launch")]
pub use sc_launch as launch;
#[cfg(feature = "distribution")]
pub mod distribution {
    pub use scmod::*;
    #[cfg(feature = "package")]
    pub mod catalog;
    #[cfg(feature = "package")]
    mod generate;
    #[cfg(feature = "package")]
    pub use generate::{GenerationError, StaticPackageCache};
    pub use scmod_install as install;
    #[cfg(feature = "ui-fast-installed")]
    mod ui_fast;
    #[cfg(feature = "ui-fast-installed")]
    pub use ui_fast::{UiFastInstallation, UiFastManaged, UiFastProvider, UiFastSourceError};

    /// Select only the interface majors authorized for this material owner.
    /// Use the result as MaterialCatalog.capabilities for the current scope.
    /// A failed required request invalidates the entire scope.
    #[cfg(feature = "extensions")]
    pub fn material_capabilities(
        owner: &str,
        plan: &crate::extensions::CapabilityPlan,
    ) -> std::collections::BTreeMap<String, u32> {
        if !plan.is_ready() {
            return Default::default();
        }
        plan.selected
            .iter()
            .filter(|(_, binding)| binding.owners.iter().any(|id| id == owner))
            .map(|(id, binding)| (id.clone(), binding.major))
            .collect()
    }
}

/// ArgScript source parsing and ER2 rule links (no binary compilation).
#[cfg(feature = "argscript")]
pub use sc_argscript as argscript;

#[cfg(feature = "hdpack")]
pub mod hdpack;
#[cfg(feature = "protocol")]
pub mod replay;
#[cfg(feature = "restoration")]
pub mod restoration;
#[cfg(feature = "save-visualization")]
pub mod save_visualization;
#[cfg(feature = "visual")]
pub mod visual;

#[cfg(feature = "native-render")]
pub mod native_render;

pub mod display;

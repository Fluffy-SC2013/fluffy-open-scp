#![forbid(unsafe_code)]

//! Host-independent access to the existing OpenSCP format libraries.
//!
//! Modules re-export the original crates: types and codec behavior retain
//! their identity, allowing incremental adoption by existing consumers.
//! Format detection is always available; other modules are feature-gated.
//!
//! ```
//! use openscp_sdk::format::{probe, Format};
//! assert_eq!(probe(b"DBPF").unwrap(), Format::Dbpf);
//! ```

mod error;
#[cfg(feature = "save-context")]
pub mod save_context;
#[cfg(feature = "extensions")]
pub use openscp_extension as extensions;
#[cfg(feature = "extension-host")]
pub use openscp_extension_host as extension_host;
#[cfg(all(feature = "package", feature = "properties"))]
pub mod building;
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
    pub use scmod_install as install;
}

/// ArgScript source parsing and ER2 rule links (no binary compilation).
#[cfg(feature = "argscript")]
pub use sc_argscript as argscript;

#[cfg(feature = "visual")]
pub mod visual;
#[cfg(feature = "restoration")]
pub mod restoration;
#[cfg(feature = "save-visualization")]
pub mod save_visualization;
#[cfg(feature = "protocol")]
pub mod replay;
#[cfg(feature = "hdpack")]
pub mod hdpack;

#[cfg(feature = "native-render")]
pub mod native_render;

pub mod display;

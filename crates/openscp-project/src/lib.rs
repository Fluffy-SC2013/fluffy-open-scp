//! Saved OpenSCP documents. A native host never needs a Tauri runtime.
//! Keep the existing compiler's module paths for its host-specific tests.
mod atomic_fs;
pub mod lot;
mod mod_flow;

pub use mod_flow::{FIELD_NAMES, FieldChange, LandformPreview, MapProject, MapTransport, Route, TransportInput, safe_path};

pub fn write_atomic(path: &std::path::Path, bytes: &[u8], replace: bool) -> std::io::Result<()> {
    atomic_fs::write_atomic(path, bytes, replace)
}

//! The desktop-specific parts of a service call. Native callers borrow
//! ordinary Rust state and own the returned bytes.
#[cfg(tauri_host)]
pub use tauri::{AppHandle, State, async_runtime::spawn_blocking, ipc::Response as Binary};

#[cfg(tauri_host)]
pub fn binary(bytes: Vec<u8>) -> Binary {
    Binary::new(bytes)
}

#[cfg(tauri_host)]
pub fn resource(app: &AppHandle, name: &str) -> Option<std::path::PathBuf> {
    use tauri::Manager;
    app.path()
        .resolve(name, tauri::path::BaseDirectory::Resource)
        .ok()
}

#[cfg(not(tauri_host))]
pub use crate::native_host::{AppHandle, resource};
#[cfg(not(tauri_host))]
pub use tokio::task::spawn_blocking;
#[cfg(not(tauri_host))]
pub type State<'a, T> = &'a T;
#[cfg(not(tauri_host))]
pub type Binary = Vec<u8>;
#[cfg(not(tauri_host))]
pub fn binary(bytes: Vec<u8>) -> Binary {
    bytes
}

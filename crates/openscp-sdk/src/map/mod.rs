//! Offline map formats. Add `properties` to read native region packages.
#[cfg(feature = "properties")]
pub mod native;
#[cfg(feature = "properties")]
pub use sc_properties::region_authoring::city_zoom;
pub mod transport;

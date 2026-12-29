mod host;
pub mod activity;
pub mod editor_packages;
pub mod actor_model_preview;
pub mod actor_visuals;
pub mod annotations;
pub(crate) mod asset_build_m0;
pub mod asset_build_m1;
pub(crate) mod asset_build_samples;
pub mod asset_dependencies;
#[path = "../../crates/openscp-project/src/atomic_fs.rs"]
mod atomic_fs;
pub mod audio_native;
pub mod building_animation_preview;
mod building_animation_states;
mod building_motion_timeline;
mod building_vertex_motion;
pub mod blend_native;
mod blender_service;
mod blend_scene;
mod blend_scene_ground;
pub mod build_queue;
pub mod distribution;
pub mod debug_tools;
pub mod effect_annotations;
mod effect_resources;
pub mod effect_service;
pub mod game_assets;
pub mod github_feedback;
pub mod game_launch;
mod game_paths;
mod internal_dirs;
pub mod locale_service;
mod lot_model_blend;
pub mod map_panel;
mod map_resources;
mod picture_filter;
mod numeric_mod;
pub mod media_tools;
mod mod_flow;
/// Headless maps use the same saved-project ticket and compiler as Actions.
pub fn prepare_project_build(root: &std::path::Path) -> Result<(), String> { distribution::cleanup::prepare(root) }

pub fn build_saved_map_project(root: &std::path::Path) -> Result<Option<asset_build_m1::M1BuildResult>, String> {
    let Some(ticket)=mod_flow::map_project::project_schema(root)? else {return Ok(None)};
    let (tx,_)=std::sync::mpsc::channel();
    mod_flow::map_project::build_saved(root,&ticket,tx).map(Some)
}
pub mod road_asset;
pub mod road_appearance_preview;
pub mod mod_project;
pub mod mod_project_repo;
#[cfg(tauri_host)]
pub mod overrides;
pub mod package_browser;
pub mod package_service;
pub mod pe_schema;
mod prop_models;
mod prop_models_section_dump;
pub mod raster_catalog;
pub mod decal_library;
mod decal_dependencies;
mod supported_prop_ids;
pub mod raster_edit;
pub mod render_telemetry;
pub mod runtime_observer;
#[cfg(tauri_host)]
mod devtool;
pub mod settings;
pub mod stats;
#[cfg(test)]
mod test_scratch;
pub mod city_camera;
pub mod workspace;
mod wwise;
mod wwise_sources;

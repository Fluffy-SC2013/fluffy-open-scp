//! OpenSCP — SimCity (2013) package explorer（fluffy-open-scp）。
//!
//! Tauri 应用壳：将 `dbpf` / `rw4` / `sc-properties` / `sc-exporter` 各解析库
//! 以 command 形式暴露给 Vue 前端。原 WPF GUI（`MainWindow.xaml` 及各 View）
//! 的功能由前端 + commands 迁移实现。
//!
//! 外部工具调度（对应原 `CliRunner`）：
//! - 音频导出：bundled vgmstream（`Tools\vgmstream\`）
//! - 视频导出：ffmpeg（`Tools\ffmpeg\` 或 PATH）

mod activity;
mod editor_packages;
mod actor_model_preview;
mod actor_visuals;
mod annotations;
pub(crate) mod asset_build_m0;
pub mod asset_build_m1;
pub(crate) mod asset_build_samples;
mod asset_dependencies;
#[path = "../../crates/openscp-project/src/atomic_fs.rs"]
mod atomic_fs;
mod audio_native;
mod building_animation_preview;
mod building_animation_states;
mod building_motion_timeline;
mod building_vertex_motion;
pub mod blend_native;
mod blender_service;
mod blend_scene;
mod blend_scene_ground;
mod build_queue;
mod distribution;
mod debug_tools;
mod effect_annotations;
mod effect_resources;
mod effect_service;
mod game_assets;
mod github_feedback;
mod game_launch;
mod game_paths;
mod internal_dirs;
mod locale_service;
mod lot_model_blend;
mod map_panel;
mod map_resources;
mod picture_filter;
mod numeric_mod;
mod media_tools;
mod mod_flow;
/// Headless maps use the same saved-project ticket and compiler as Actions.
pub fn prepare_project_build(root: &std::path::Path) -> Result<(), String> { distribution::cleanup::prepare(root) }

pub fn build_saved_map_project(root: &std::path::Path) -> Result<Option<asset_build_m1::M1BuildResult>, String> {
    let Some(ticket)=mod_flow::map_project::project_schema(root)? else {return Ok(None)};
    let (tx,_)=std::sync::mpsc::channel();
    mod_flow::map_project::build_saved(root,&ticket,tx).map(Some)
}
pub mod road_asset;
mod road_appearance_preview;
mod mod_project;
mod mod_project_repo;
mod overrides;
mod package_browser;
mod package_service;
mod pe_schema;
mod prop_models;
mod prop_models_section_dump;
mod raster_catalog;
mod decal_library;
mod decal_dependencies;
mod supported_prop_ids;
mod raster_edit;
mod render_telemetry;
mod runtime_observer;
mod devtool;
mod settings;
mod stats;
#[cfg(test)]
mod test_scratch;
mod city_camera;
mod workspace;
mod wwise;
mod wwise_sources;

use activity::{
    AppState, activity_clear, activity_list_events, activity_list_operations,
    activity_list_packages,
};
use annotations::{
    annotation_create, annotation_delete, annotation_topic_stats, annotation_update,
    annotations_for_tgi, annotations_list,
};
use effect_annotations::{
    effect_annotation_create, effect_annotation_delete, effect_annotation_tag_stats,
    effect_annotations_for_effect, effect_annotations_for_source, effect_annotations_list,
};
use locale_service::{locale_items, locale_tables, write_locale_overlay};
use media_tools::{MediaTools, application_dir, resolve_tools};
use mod_project::{
    mod_group_create, mod_group_delete, mod_group_list, mod_group_rename, mod_project_create,
    mod_project_delete, mod_project_list, mod_project_stats, mod_project_update, setup_status,
    studio_complete_onboarding, studio_legacy_status, studio_sync_legacy,
};
use mod_project_repo::mod_project_repo_summary;
use overrides::override_scan;
use package_browser::{list_game_tree, list_package_files};
use package_service::{
    close_package, export, export_lot_model_blend, export_status, list_model_catalog,
    list_path_entries, list_path_sources, list_prop_bin_catalog, list_resources, open_package,
    patch_property_overlay, read_decal_dictionary, read_decal_images, read_ecogame_preview,
    read_erz_preview, read_image_preview, read_lot_editor_session, read_lot_model_meshes,
    read_property_preview, read_raster_preview, read_resource_bytes, read_resource_data,
    read_resource_text, read_resource_text_range, read_rw4_material_textures, read_rw4_preview,
    read_rw4_section_detail, read_sim_parts, read_wwise_bank, release_prop_model_packages,
    resolve_name, resolve_names, resolve_prop_models, write_export_file,
};
use pe_schema::build_pe_schema;
use raster_edit::{
    create_lot_overlay, list_property_documents, read_image_rgba, read_lot_material,
    read_raster_rgba, register_decal_entry, save_raster_overlay,
};
use render_telemetry::{render_telemetry_clear, render_telemetry_record, render_telemetry_summary};
use settings::{game_directory_detect, settings_get, settings_set_game_directory};
use stats::package_statistics;
use tauri::{Manager, PhysicalPosition};
use workspace::{
    code_delete_file, code_manifest, code_open_in_explorer, code_package_entries,
    code_package_info, code_read_text, code_resource_preview, code_tree, code_write_text,
    workspace_create_folder, workspace_create_markdown, workspace_get, workspace_legacy_status,
    workspace_list, workspace_move, workspace_read_markdown, workspace_rename, workspace_set_root,
    workspace_sync_legacy, workspace_write_markdown,
};

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {name}! OpenSCP Tauri backend is running.")
}

#[tauri::command]
fn detect_media_tools() -> MediaTools {
    application_dir()
        .map(|directory| resolve_tools(&directory, std::env::var_os("PATH").as_deref()))
        .unwrap_or_else(|| resolve_tools(std::path::Path::new("."), None))
}

#[derive(Default)]
struct StartupWindow(std::sync::atomic::AtomicBool);

#[tauri::command]
fn reveal_startup(window: tauri::Window) {
    let shown = &window.state::<StartupWindow>().0;
    if window.label() == "main" && !shown.swap(true, std::sync::atomic::Ordering::AcqRel)
        && let Err(error) = window.show()
    {
        shown.store(false, std::sync::atomic::Ordering::Release);
        eprintln!("Failed to show the OpenSCP window: {error}");
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Keep the development WebView2 profile beside target/debug.  The
    // installed build has its own profile, so running the installed app and
    // `tauri dev` cannot contend for the same WebView2 lock/cache.
    #[cfg(debug_assertions)]
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(std::path::Path::to_path_buf))
    {
        let webview_data_dir = exe_dir.join(".webview2");
        let _ = std::fs::create_dir_all(&webview_data_dir);
        // `run` executes before Tauri starts its worker threads.
        unsafe { std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", webview_data_dir) };
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(StartupWindow::default())
        .on_page_load(|webview, payload| {
            // Recovery only. Normally the small HTML shell signals after its first paint.
            if webview.label() == "main"
                && payload.event() == tauri::webview::PageLoadEvent::Finished
                && payload.url().as_str() != "about:blank"
            {
                let window = webview.window();
                if !window.state::<StartupWindow>().0.load(std::sync::atomic::Ordering::Acquire) {
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(3));
                        reveal_startup(window);
                    });
                }
            }
        })
        .setup(|app| {
            app.manage(github_feedback::GithubFeedback::new());
            app.manage(devtool::bridge::DevtoolState::default());
            app.manage(devtool::runtime::CaptureState::default());
            let data_root = internal_dirs::persistent_root(app.handle())?;
            let database_path = data_root.join("openscp.db");
            migrate_legacy_database(app, &database_path)?;
            let store = sc_store::Store::open(database_path)?;
            // 目录治理（2026-10-29）：模组跟随数据库目录，
            // 未配置的工作区/模组根自动指向内部目录，无需手动指定。
            internal_dirs::ensure_internal_roots(app.handle(), &store)?;
            let build_queue = std::sync::Arc::new(build_queue::BuildQueueManager::new());
            build_queue.start(app.handle().clone());
            app.manage(build_queue);
            app.manage(AppState::new(app.handle().clone(), store));
            if let Some(window) = app.get_webview_window("main")
                && let Some(monitor) = window.primary_monitor()?
            {
                let area = monitor.work_area();
                let size = window.outer_size()?;
                let x = area.position.x + (area.size.width as i32 - size.width as i32) / 2;
                let y = area.position.y + (area.size.height as i32 - size.height as i32) / 2;
                window.set_position(PhysicalPosition::new(
                    x.max(area.position.x),
                    y.max(area.position.y),
                ))?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            reveal_startup,
            github_feedback::feedback_github_status,
            github_feedback::feedback_github_start,
            github_feedback::feedback_github_poll,
            github_feedback::feedback_github_cancel,
            github_feedback::feedback_github_disconnect,
            github_feedback::feedback_github_create_issue,
            github_feedback::feedback_github_open,
            asset_build_m1::commands::asset_build_m1_build,
            asset_build_m1::commands::asset_build_m1_check_behavior_bins,
            asset_dependencies::sync_asset_dependencies,
            asset_build_m1::panel::commands::panel_project_read,
            asset_build_m1::panel::commands::panel_project_save,
            asset_build_m1::panel::commands::panel_library,
            asset_build_m1::panel::commands::panel_export_shared_runtime,
            build_queue::build_queue_enqueue_project,
            distribution::distribution_status,
            distribution::distribution_library,
            distribution::distribution_inspect_file,
            distribution::distribution_scan_folder,
            distribution::distribution_install_file,
            distribution::distribution_save,
            distribution::distribution_install,
            distribution::convert::distribution_convert_inspect,
            distribution::convert::distribution_convert_scan,
            distribution::convert::distribution_convert_image,
            distribution::convert::distribution_convert_build,
            asset_build_m1::vanilla_variant::selection::vanilla_variant_lookup,
            asset_build_m1::vanilla_variant::workbench::vanilla_variant_register,
            asset_build_m1::vanilla_variant::workbench::vanilla_variant_utility_fields,
            asset_build_m1::vanilla_variant::workbench::vanilla_variant_power_fields,
            build_queue::build_queue_list,
            build_queue::build_queue_detail,
            map_panel::map_panel_list_regions,
            map_panel::map_panel_render_region,
            map_panel::map_panel_write_heightmap,
            map_panel::map_panel_apply_terrain,
            map_panel::map_panel_region_3d,
            debug_tools::debug_tools_write_overlay,
            annotation_create,
            annotation_update,
            annotation_delete,
            annotations_for_tgi,
            annotations_list,
            annotation_topic_stats,
            effect_annotation_create,
            effect_annotation_delete,
            effect_annotations_for_effect,
            effect_annotations_for_source,
            effect_annotations_list,
            effect_annotation_tag_stats,
            package_statistics,
            override_scan,
            locale_tables,
            locale_items,
            write_locale_overlay,
            activity_list_operations,
            activity_list_events,
            activity_list_packages,
            activity_clear,
            editor_packages::acquire_editor_packages,
            editor_packages::acquire_editor_file,
            editor_packages::release_editor_packages,
            render_telemetry_record,
            render_telemetry_summary,
            render_telemetry_clear,
            runtime_observer::observer_list_processes,
            runtime_observer::observer_start,
            runtime_observer::observer_stop,
            runtime_observer::observer_status,
            runtime_observer::observer_sync,
            runtime_observer::observer_frame,
            devtool::devtool_elements,
            devtool::runtime::devtool_import_capture,
            devtool::bridge::devtool_connect,
            devtool::bridge::devtool_control,
            devtool::bridge::devtool_disconnect,
            game_launch::game_processes,
            game_launch::deploy_game_mod,
            game_launch::deploy_ui_overlay,
            game_assets::game_asset,
            game_assets::game_property_copy,
            game_assets::game_property_read,
            game_assets::game_property_patch,
            game_assets::menu_groups::game_menu_groups_compile,
            game_assets::count_limits::game_count_limits_read,
            game_assets::count_limits::game_count_limits_patch,
            game_launch::launch_game,
            list_game_tree,
            list_package_files,
            open_package,
            close_package,
            list_resources,
            read_resource_bytes,
            read_resource_data,
            road_appearance_preview::read_road_appearance,
            road_appearance_preview::read_road_recipe_appearance,
            read_resource_text,
            read_resource_text_range,
            read_lot_editor_session,
            effect_service::read_effect_preview,
            effect_service::directory::read_effect_directory,
            effect_service::read_effect_detail,
            build_pe_schema,
            list_model_catalog,
            list_path_entries,
            list_path_sources,
            list_prop_bin_catalog,
            read_lot_model_meshes,
            building_animation_preview::list_building_animations,
            building_animation_preview::read_building_animation,
            export_lot_model_blend,
            read_sim_parts,
            release_prop_model_packages,
            resolve_prop_models,
            actor_model_preview::resolve_actor_models,
            actor_visuals::read_actor_visuals,
            read_raster_preview,
            read_image_preview,
            write_export_file,
            patch_property_overlay,
            read_property_preview,
            read_image_rgba,
            read_raster_rgba,
            save_raster_overlay,
            list_property_documents,
            decal_library::list_decal_library,
            decal_library::resolve_workbench_decal,
            raster_catalog::list_raster_catalog,
            raster_catalog::read_raster_source,
            raster_catalog::read_lot_preview_atlases,
            read_lot_material,
            register_decal_entry,
            create_lot_overlay,
            read_decal_dictionary,
            read_decal_images,
            read_erz_preview,
            read_ecogame_preview,
            read_rw4_preview,
            read_rw4_material_textures,
            read_rw4_section_detail,
            read_wwise_bank,
            audio_native::conversion::audio_import,
            audio_native::authoring::audio_author_bank,
            audio_native::discovery::audio_read_bank,
            audio_native::discovery::audio_extract_media,
            audio_native::discovery::audio_discover,
            audio_native::writeback::audio_write_package,
            resolve_name,
            resolve_names,
            export,
            export_status,
            detect_media_tools,
            settings_get,
            settings_set_game_directory,
            game_directory_detect,
            workspace_get,
            workspace_set_root,
            workspace_list,
            workspace_legacy_status,
            workspace_sync_legacy,
            workspace_create_folder,
            workspace_read_markdown,
            workspace_write_markdown,
            code_tree,
            code_read_text,
            code_write_text,
            code_open_in_explorer,
            code_delete_file,
            code_package_info,
            code_package_entries,
            workspace::code_package_observable_units,
            code_resource_preview,
            code_manifest,
            workspace::code_flow,
            city_camera::read_city_camera,
            city_camera::city_camera_preview_packages,
            city_camera::export_city_camera,
            workspace_create_markdown,
            workspace_rename,
            workspace_move,
            setup_status,
            studio_complete_onboarding,
            studio_legacy_status,
            studio_sync_legacy,
            mod_project_list,
            mod_project_create,
            mod_project_update,
            mod_project_delete,
            mod_project_repo_summary,
            mod_group_list,
            mod_group_create,
            mod_group_rename,
            mod_group_delete,
            mod_project_stats,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

fn migrate_legacy_database<R: tauri::Runtime>(
    app: &tauri::App<R>,
    target: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    if target.exists() {
        return Ok(());
    }
    let legacy = app.path().app_data_dir()?.join("openscp.db");
    if !legacy.is_file() {
        return Ok(());
    }
    std::fs::copy(&legacy, target)?;
    for suffix in ["-wal", "-shm"] {
        let source = legacy.with_file_name(format!("openscp.db{suffix}"));
        let destination = target.with_file_name(format!("openscp.db{suffix}"));
        if source.is_file() {
            let _ = std::fs::copy(source, destination);
        }
    }
    Ok(())
}

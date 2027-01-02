"""Exercise GPUI preview entry points on DX12 without packaging or starting SimCity."""
import argparse
from datetime import date
import os
from pathlib import Path
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
CASES = (
    "preview_layers_standalone_mesh_keeps_grid_out_of_empty_scene_layers",
    "preview_job_deadline_and_recovery",
    "preview_job_worker_failure_does_not_abort_next_frame",
    "studio_feedback_translates_recorded_errors_when_language_changes",
    "package_road_appearance_first_frame_back_and_reopen",
    "real_road_supports_resolve_six_slots_and_reach_pixels",
    "station_actor_entry_and_animation",
    "actor_visual_native_body_and_head_loop",
    "vehicle_card_ep1_property_preview",
    "vehicle_card_load_switch_close_and_recover",
    "package_model_dx12_layout_rotation_and_materials",
    "rw4_sheet_escape_and_close_keep_the_underlying_section_table",
    "package_real_property_card_opens_asset_and_returns",
    "asset_layers_reach_preview_pixels",
    "package_selected_effect_atlas_and_annotations",
    "package_asset_particle_playback_and_white_marker_restore",
    "source_lot_first_load_and_reopen_use_graphics_parents_and_state_placement",
    "studio_building_day_night_preview",
    "studio_white_orbit_preview",
    "studio_overlay_reuse_detects_package_model_ground_and_prop_changes",
    "studio_camera_and_road_gpu_readback",
    "studio_lot_preview_gpu_refresh_orbit_and_close",
    "map_read_cancellation_reselection_and_retry",
    "superseded_work_does_not_accumulate_or_commit",
    "studio_map_edge_real_region_views",
    "studio_map_resource_paint_and_undo_redraw_live_3d",
)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data-dir", type=Path, required=True, help="Original SimCityData directory")
    parser.add_argument("--model", type=Path, required=True, help="Building .lotm for day/night and orbit")
    parser.add_argument("--config", action="append", default=[], help="Cargo configuration override")
    args = parser.parse_args()
    data = args.data_dir.resolve(strict=True)
    model = args.model.resolve(strict=True)
    for name in ("SimCity_App", "SimCity_Game", "SimCity_Graphics", "SimCityDataEP1", "SimCity_RegionTerrain0"):
        if not (data / f"{name}.package").is_file():
            parser.error(f"Missing {name}.package in {data}")
    if not model.is_file() or model.suffix.lower() != ".lotm":
        parser.error(f"Expected a building .lotm file at {model}")

    work = ROOT / "tmp" / f"native-previews-{date.today():%Y%m%d}"
    frames = work / "frames"
    frames.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, TEMP=str(work), TMP=str(work), TMPDIR=str(work),
               OPENSCP_GAME_DATA=str(data), OPENSCP_STUDIO_MODEL=str(model),
               OPENSCP_DESKTOP_GRAPHICS=str(data / "SimCity_Graphics.package"),
               OPENSCP_TERRAIN_PACKAGE=str(data / "SimCity_RegionTerrain0.package"),
               OPENSCP_EDGE_SHOTS=str(frames), OPENSCP_VIEWER_TEST=str(frames),
               OPENSCP_PREVIEW_TEST_DIR=str(work / "scenes"))
    # Reuse GPUI's test dependencies across dates, independently of the release cache.
    env.setdefault("CARGO_TARGET_DIR", str(ROOT / "tmp" / "rust-refactor-20261229" / "target"))
    cargo = ["cargo"]
    for config in args.config:
        cargo.extend(["--config", config])
    cmd = [*cargo, "test", "--locked", "-p", "openscp-desktop", "--bin", "openscp-desktop",
           "--features", "shell-smoke,overview-tests", "--", "--include-ignored",
           "--test-threads=1", "--format", "pretty", "--color", "never", *CASES]
    result = subprocess.run(cmd, cwd=ROOT, env=env, stdout=subprocess.PIPE,
                            encoding="utf-8", errors="replace")
    (work / "tests.log").write_text(result.stdout, encoding="utf-8")
    print(result.stdout)
    if result.returncode:
        return result.returncode
    # Cargo accepts unmatched filters. Feature changes or renamed tests must
    # never silently remove a preview from this check.
    missing = [name for name in CASES if f"::{name} ... ok" not in result.stdout]
    if missing:
        print("Missing preview checks:", ", ".join(missing), file=sys.stderr)
        return 1
    print(f"{len(CASES)} preview checks passed. Frames in {frames}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

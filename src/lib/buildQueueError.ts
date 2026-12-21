export function buildQueueErrorKey(error: string): string | undefined {
  const filterCode = error.match(/\bfilter_[a-z_]+\b/)?.[0];
  if (filterCode) return `filterStudio.errors.${filterCode}`;
  if (/camera_project_save_required/.test(error))
    return "studio.camera.saveRequired";
  if (/camera_source_changed|camera_project_snapshot_changed/.test(error))
    return "studio.camera.sourceChanged";
  if (/\broad_mesh_raster_invalid\b/.test(error)) {
    return "roadAsset.project.meshRasterInvalid";
  }
  if (/\broad_piece_variant_missing\b/.test(error)) {
    return "roadAsset.project.pieceVariantMissing";
  }
  const known: [RegExp, string][] = [
    [/camera_project_changed/, "studio.camera.projectChanged"],
    [
      /camera_(project_readback_failed|project_output_changed)/,
      "buildStages.cameraVerify",
    ],
    [
      /camera_(source_invalid|project_type_invalid)/,
      "studio.camera.openFailed",
    ],
    [/camera_curve_order/, "studio.camera.invalidCurveOrder"],
    [/camera_(focus_table|edit_invalid)/, "studio.camera.invalidDraft"],
    [
      /camera_(project_game_folder|export_game_folder)/,
      "studio.camera.exportGameFolder",
    ],
    [/camera_export_permission/, "studio.camera.exportPermission"],
    [/camera_export_failed/, "studio.camera.exportFailed"],
    [/camera_project_/, "studio.camera.projectReadFailed"],
    [/Map source changed on disk/, "mapResources.sourceChanged"],
    [
      /Save a resource edit|No resource cells changed/,
      "buildStages.resourcesEmpty",
    ],
    [
      /WindDirection verification failed|Resource package verification failed/,
      "buildStages.resourcesVerify",
    ],
    [/Invalid city wind arrow/, "buildStages.windInvalid"],
    [
      /Invalid resource, brush|Resource brush cell limit|too many strokes/,
      "buildStages.brushInvalid",
    ],
    [
      /Save region differs|City slot table does not match|Missing city slot table|Region has no local template|Missing region save|Missing city bootstrap|Unknown city UID|Unrecognized city UID|Edit references absent state map/,
      "buildStages.regionMismatch",
    ],
    [
      /Saved map project changed|Map input changed after enqueue|map resource schema changed/,
      "buildStages.mapChanged",
    ],
    [/native_hash_mismatch/, "buildStages.hashMismatch"],
    [/artifact_size_limit/, "buildStages.sizeLimit"],
    [/invalid_distribution_version/, "buildStages.badVersion"],
    [
      /invalid_mod_gallery|Invalid mod image|Mod image (must|exceeds)/,
      "buildStages.badArt",
    ],
    [/road_readback_mismatch/, "buildStages.roadVerify"],
    [/road_menu_/, "buildStages.roadMenu"],
    [/road_appearance_|road_recipe_appearance/, "buildStages.roadAppearance"],
    [/road_bridge_/, "buildStages.roadBridge"],
    [/road_streetlight/, "buildStages.roadLights"],
    [
      /road_(sources_|assets_|donor_text_|empty_component_|component_|lane_|graphics_|simulation_|game_package_|tree_|tram_|draft_(?:lane|junction|component|ribbon))/,
      "buildStages.roadSources",
    ],
    [
      /road_(schema_|series_|manifest_|identity_|density_|composition_|draft_width)/,
      "buildStages.roadConfig",
    ],
    [
      /numeric_project_invalid|map_resources_schema_invalid|vanilla_variant_schema_invalid|Schema revision content differs/,
      "buildStages.schemaChanged",
    ],
    [/BUILD_QUEUE_TIMEOUT/, "studio.assetWorkbench.buildQueueTimeout"],
    [/BUILD_QUEUE_INTERRUPTED/, "studio.assetWorkbench.buildQueueInterrupted"],
  ];
  return known.find(([pattern]) => pattern.test(error))?.[1];
}

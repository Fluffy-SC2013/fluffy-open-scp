export function buildQueueErrorKey(error: string): string | undefined {
  const filterCode = error.match(/\bfilter_[a-z_]+\b/)?.[0];
  if (filterCode) return `filterStudio.errors.${filterCode}`;
  if (/\bcamera_project_save_required\b/.test(error))
    return "studio.camera.saveRequired";
  if (/\b(?:camera_source_changed|camera_project_snapshot_changed)\b/.test(error))
    return "studio.camera.sourceChanged";
  if (/\broad_mesh_raster_invalid\b/.test(error)) {
    return "roadAsset.project.meshRasterInvalid";
  }
  if (/\broad_piece_variant_missing\b/.test(error)) {
    return "roadAsset.project.pieceVariantMissing";
  }
  const known: [RegExp, string][] = [
    [/\bcamera_project_changed\b/, "studio.camera.projectChanged"],
    [
      /\bcamera_project_readback_failed\b/,
      "buildStages.cameraVerify",
    ],
    [/\bcamera_curve_order\b/, "studio.camera.invalidCurveOrder"],
    [/\bcamera_(?:focus_table|edit_invalid)\b/, "studio.camera.invalidDraft"],
    [
      /\bcamera_(?:project_game_folder|export_game_folder)\b/,
      "studio.camera.exportGameFolder",
    ],
    [/\bcamera_export_permission\b/, "studio.camera.exportPermission"],
    [/\bcamera_export_failed\b/, "studio.camera.exportFailed"],
    [/Map source changed on disk/, "mapResources.sourceChanged"],
    [
      /Save a resource edit|No resource cells changed/,
      "buildStages.resourcesEmpty",
    ],
    [
      /Resource package verification failed/,
      "buildStages.resourcesVerify",
    ],
    [/WindDirection verification failed/, "buildStages.windVerify"],
    [/Missing city bootstrap/, "buildStages.cityBootstrapMissing"],
    [/Missing city slot table/, "buildStages.slotsMissing"],
    [/Region has no local template/, "buildStages.localTemplateMissing"],
    [/Missing region save/, "buildStages.saveMissing"],
    [/Unknown city UID|Unrecognized city UID/, "buildStages.cityIdUnknown"],
    [/Edit references absent state map/, "buildStages.stateMapMissing"],
    [/Unsupported map resources schema or too many strokes/, "buildStages.resourceSchema"],
    [/Invalid city wind arrow/, "buildStages.windInvalid"],
    [
      /Invalid resource, brush|Resource brush cell limit/,
      "buildStages.brushInvalid",
    ],
    [
      /Save region differs|City slot table does not match/,
      "buildStages.regionMismatch",
    ],
    [
      /Saved map project changed|Map input changed after enqueue|map resource schema changed/,
      "buildStages.mapChanged",
    ],
    [/\bnative_hash_mismatch\b/, "buildStages.hashMismatch"],
    [/\bartifact_size_limit\b/, "buildStages.sizeLimit"],
    [/\binvalid_distribution_version\b/, "buildStages.badVersion"],
    [
      /invalid_mod_gallery|Invalid mod image|Mod image (must|exceeds)/,
      "buildStages.badArt",
    ],
    [/\broad_readback_mismatch\b/, "buildStages.roadVerify"],
    [
      /\b(?:numeric_project_invalid|map_resources_schema_invalid|vanilla_variant_schema_invalid)\b|Schema revision content differs/,
      "buildStages.schemaChanged",
    ],
    [/\bBUILD_QUEUE_TIMEOUT\b/, "studio.assetWorkbench.buildQueueTimeout"],
    [/\bBUILD_QUEUE_INTERRUPTED\b/, "studio.assetWorkbench.buildQueueInterrupted"],
  ];
  return known.find(([pattern]) => pattern.test(error))?.[1];
}
